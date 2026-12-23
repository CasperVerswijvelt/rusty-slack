//! slack-live: redacted reads and self-DM writes on the stored Slack session. Output is JSON on
//! stdout. See docs/live-testing.md. Reading the session may show a Keychain prompt; a request
//! the policy refuses, or one the shared rate limits refuse, never reads the Keychain. Every
//! run ends within the backstop: a watchdog thread stops the process at 170 s.

use serde_json::{Value, json};
use slack_api::{Client, Session};
use slack_auth::{KeychainStore, SAFARI_USER_AGENT, SessionStore};
use slack_live::cli::{BACKSTOP, Command, USAGE, gateway_duration, plan};
use slack_live::gateway::{self, Recording};
use slack_live::pace::Pacer;
use slack_live::policy::{READS, Refusal, SELF_METHODS};
use slack_live::press::{self, DeviceOwner};
use slack_live::redact::Redactor;
use slack_live::runner::{Failure, RUN_DEADLINE, Runner};
use std::io::Read;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use url::Url;

/// Set once the final output is printed; the watchdog prints nothing after that.
static PRINTED: Mutex<bool> = Mutex::new(false);
/// Finished `run` steps, for the watchdog to print on a hard stop.
static FINISHED: OnceLock<Arc<Mutex<Vec<Value>>>> = OnceLock::new();

/// Prints the one final output.
fn print(v: &Value) {
    let mut printed = PRINTED.lock().unwrap_or_else(|e| e.into_inner());
    *printed = true;
    println!(
        "{}",
        serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".into())
    );
}

/// The hard stop: after [`BACKSTOP`] a plain thread prints the backstop error with any finished
/// steps and exits, whatever the async code is doing.
fn start_watchdog() {
    std::thread::spawn(|| {
        std::thread::sleep(BACKSTOP);
        let printed = PRINTED.lock().unwrap_or_else(|e| e.into_inner());
        if *printed {
            return;
        }
        let steps = FINISHED
            .get()
            .map(|f| f.lock().unwrap_or_else(|e| e.into_inner()).clone())
            .unwrap_or_default();
        let out = json!({"ok": false, "error": "backstop_timeout", "steps": steps});
        println!(
            "{}",
            serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".into())
        );
        std::process::exit(1);
    });
}

fn refuse(reason: impl Into<String>) -> ExitCode {
    print(&json!({"ok": false, "refused": reason.into()}));
    ExitCode::from(2)
}

fn fail(f: &Failure) -> ExitCode {
    print(&f.to_json());
    match f {
        Failure::Refused(_) => ExitCode::from(2),
        Failure::Api { .. } => ExitCode::FAILURE,
    }
}

fn read_stdin() -> Result<String, Refusal> {
    let mut s = String::new();
    std::io::stdin()
        .read_to_string(&mut s)
        .map_err(|_| Refusal::new("could not read stdin"))?;
    Ok(s)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    start_watchdog();
    run().await
}

async fn run() -> ExitCode {
    let started = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The whole request is checked first: a refused one never reads the Keychain.
    let plan = match plan(&args, read_stdin) {
        Ok(p) => p,
        Err(Refusal(r)) => return refuse(r),
    };
    match plan.command {
        Command::Help => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Command::Methods => {
            let selfs: Vec<Value> = SELF_METHODS
                .iter()
                .map(|(m, p)| json!({"method": m, "params": p}))
                .collect();
            print(
                &json!({"call": READS, "self": selfs, "media": {"params": ["ts"]},
                "press": {"method": press::METHOD, "params": press::PARAMS}}),
            );
            return ExitCode::SUCCESS;
        }
        _ => {}
    }

    // A press that could not be confirmed is refused before the Keychain is read.
    if matches!(plan.command, Command::Press(_))
        && let Err(Refusal(r)) = DeviceOwner::available()
    {
        return refuse(r);
    }

    let store = match KeychainStore::new() {
        Ok(s) => s,
        Err(_) => return refuse("no data directory"),
    };
    let tool_dir = store.data_dir().join("slack-live");
    let pacer = Pacer::new(&tool_dir);
    if let Err(f) = pacer.check() {
        return fail(&f);
    }
    let Some(team_id) = store
        .team_ids()
        .ok()
        .and_then(|ids| ids.get(plan.team).cloned())
    else {
        return refuse("no stored session at that --team index: sign in with the app first");
    };
    let Some(salt) = salt(&tool_dir) else {
        return refuse("could not read or create the hash salt");
    };
    let stored = match store.load(&team_id) {
        Ok(Some(s)) => s,
        Ok(None) => return refuse("the stored session has no Keychain item"),
        Err(_) => {
            print(&json!({"ok": false, "error": "keychain_read_failed"}));
            return ExitCode::FAILURE;
        }
    };
    let session = Session {
        token: stored.token,
        d_cookie: stored.d_cookie,
    };
    let client = |base: &Url| {
        let mut api = base.clone();
        api.set_path("/api/");
        // The client never retries: the runner does the one retry, paced and counted.
        Client::new(session.clone(), api, SAFARI_USER_AGENT).with_max_retry_wait(Duration::ZERO)
    };
    let redactor = Redactor::new(&salt).max_items(plan.items);
    let mut runner = Runner::new(client(&stored.team_url), redactor.clone(), pacer.clone())
        .with_shape(plan.shape);

    // Later calls go to the team url `auth.test` gives, if it is Slack's (never printed).
    let auth = match runner.api("auth.test", &[]).await {
        Ok(a) => a,
        Err(f) => return fail(&f),
    };
    let base = auth["url"]
        .as_str()
        .and_then(|u| Url::parse(u).ok())
        .filter(|u| {
            u.scheme() == "https"
                && u.host_str()
                    .is_some_and(|h| h == "slack.com" || h.ends_with(".slack.com"))
        })
        .unwrap_or(stored.team_url.clone());
    runner.set_client(client(&base));
    let mut runner = runner.with_auth(auth);
    let _ = FINISHED.set(runner.finished_steps());

    let (steps, single) = match plan.command {
        Command::Gateway {
            seconds,
            self_only,
            steps,
        } => {
            let only_channel = if self_only {
                match runner.self_dm().await {
                    Ok(id) => Some(id),
                    Err(f) => return fail(&f),
                }
            } else {
                None
            };
            // The guard holds the pace lock until the handshake returns.
            let admitted = match pacer.admit(started + RUN_DEADLINE).await {
                Ok(a) => a,
                Err(f) => return fail(&f),
            };
            let rec = Recording {
                base: Url::parse("wss://wss-primary.slack.com/").expect("gateway URL"),
                team_id,
                duration: gateway_duration(Duration::from_secs(seconds), started.elapsed()),
                ping_every: Duration::from_secs(10),
                only_channel,
                user_agent: SAFARI_USER_AGENT.into(),
            };
            let admitted = Some(admitted);
            let out = if steps.is_empty() {
                gateway::record(&session, &rec, &redactor, admitted).await
            } else {
                gateway::record_with_steps(&session, &rec, &redactor, admitted, &mut runner, &steps)
                    .await
            };
            let ok = out["ok"] == true;
            print(&out);
            return if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
        Command::Press(target) => {
            return match runner.press(&target).await {
                Ok(reply) => {
                    print(&reply);
                    ExitCode::SUCCESS
                }
                Err(f) => fail(&f),
            };
        }
        Command::EdgePictures(letter) => {
            return match runner.edge_pictures(&letter).await {
                Ok(counts) => {
                    print(&counts);
                    ExitCode::SUCCESS
                }
                Err(f) => fail(&f),
            };
        }
        Command::Media(ts) => {
            return match runner.media(&ts).await {
                Ok(out) => {
                    print(&out);
                    ExitCode::SUCCESS
                }
                Err(f) => fail(&f),
            };
        }
        Command::Steps { steps, single } => (steps, single),
        Command::Help | Command::Methods => return ExitCode::SUCCESS,
    };
    if single {
        return match runner.step(&steps[0]).await {
            Ok(reply) => {
                print(&reply);
                ExitCode::SUCCESS
            }
            Err(f) => fail(&f),
        };
    }
    let (out, ok) = runner.run(&steps).await;
    print(&json!({"ok": ok, "steps": out}));
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The per-install salt for id hashes (`<data dir>/slack-live/salt`), created on first use.
/// Not a secret of the session: it only keeps hashed ids from being guessed.
fn salt(dir: &std::path::Path) -> Option<Vec<u8>> {
    let path = dir.join("salt");
    if let Ok(s) = std::fs::read(&path)
        && s.len() >= 16
    {
        return Some(s);
    }
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .ok()?
        .read_exact(&mut bytes)
        .ok()?;
    std::fs::create_dir_all(dir).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(bytes.to_vec())
}
