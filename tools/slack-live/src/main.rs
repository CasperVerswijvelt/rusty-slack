//! slack-live: redacted reads and self-DM writes on the stored Slack session. Output is JSON on
//! stdout. See docs/live-testing.md. Reading the session may show a Keychain prompt; requests
//! the policy refuses never read the Keychain.

use serde_json::{Value, json};
use slack_api::{Client, Session};
use slack_auth::{KeychainStore, SAFARI_USER_AGENT, SessionStore};
use slack_live::gateway::{self, Recording};
use slack_live::policy::{READS, Refusal, SELF_METHODS, check_method};
use slack_live::redact::Redactor;
use slack_live::runner::{Failure, Runner, Step, api_failure};
use std::io::Read;
use std::process::ExitCode;
use std::time::Duration;
use url::Url;

const USAGE: &str = "usage: slack-live [--team N] [--shape] [--items N] <command>
  call <method> [params|-]        read method from the allowlist, redacted reply
  self <method> [params|-]        write or read in your self-DM (\"channel\": \"self\")
  run [steps|-]                   steps [{\"call\"|\"self\": method, \"params\": {...}}, ...]
  gateway --seconds N [--self-only]  record realtime event shapes, sends only pings
  methods                         print the allowlists (no Keychain)
params and steps are JSON, from the argument or stdin (\"-\"). \"self\" and \"me\" stand for
the self-DM and your user id; \"$N/json/pointer\" takes a value from step N's raw reply.";
/// Longest gateway recording.
const MAX_SECONDS: u64 = 600;
/// Default array length in redacted output.
const DEFAULT_ITEMS: usize = 20;

struct Args {
    team: usize,
    shape: bool,
    items: usize,
    seconds: Option<u64>,
    self_only: bool,
    rest: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        team: 0,
        shape: false,
        items: DEFAULT_ITEMS,
        seconds: None,
        self_only: false,
        rest: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut number = |name: &str| {
            it.next()
                .and_then(|v| v.parse::<u64>().ok())
                .ok_or(format!("{name} needs a number"))
        };
        match arg.as_str() {
            "--team" => a.team = number("--team")? as usize,
            "--items" => a.items = number("--items")? as usize,
            "--seconds" => a.seconds = Some(number("--seconds")?),
            "--shape" => a.shape = true,
            "--self-only" => a.self_only = true,
            "-h" | "--help" => a.rest.push("help".into()),
            _ => a.rest.push(arg),
        }
    }
    Ok(a)
}

fn print(v: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".into())
    );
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

/// JSON from `arg`, or from stdin when it is `-` (or missing and `stdin_default`).
fn json_input(arg: Option<&String>, stdin_default: bool) -> Result<Value, String> {
    let raw = match arg.map(String::as_str) {
        Some("-") => None,
        Some(s) => Some(s.to_owned()),
        None if stdin_default => None,
        None => return Ok(json!({})),
    };
    let raw = match raw {
        Some(s) => s,
        None => {
            let mut s = String::new();
            std::io::stdin()
                .read_to_string(&mut s)
                .map_err(|_| "could not read stdin")?;
            s
        }
    };
    serde_json::from_str(&raw).map_err(|e| format!("input is not JSON: {e}"))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => return refuse(e),
    };
    let cmd = args.rest.first().map(String::as_str).unwrap_or("help");
    // Everything up to the session read is checked first: a refused request never prompts.
    let steps: Vec<Value> = match cmd {
        "help" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        "methods" => {
            print(&json!({"call": READS, "self": SELF_METHODS}));
            return ExitCode::SUCCESS;
        }
        "call" | "self" => {
            let Some(method) = args.rest.get(1) else {
                return refuse(format!("{cmd} needs a method"));
            };
            let params = match json_input(args.rest.get(2), false) {
                Ok(p) => p,
                Err(e) => return refuse(e),
            };
            vec![json!({(cmd): method, "params": params})]
        }
        "run" => match json_input(args.rest.get(1), true) {
            Ok(Value::Array(steps)) => steps,
            Ok(_) => return refuse("steps must be a JSON array"),
            Err(e) => return refuse(e),
        },
        "gateway" => Vec::new(),
        other => return refuse(format!("unknown command {other}; see slack-live help")),
    };
    for s in &steps {
        if let Err(Refusal(r)) = Step::parse(s).and_then(|st| check_method(st.mode, &st.method)) {
            return refuse(r);
        }
    }
    let seconds = match (cmd, args.seconds) {
        ("gateway", None) => return refuse("gateway needs --seconds N"),
        ("gateway", Some(s)) if s == 0 || s > MAX_SECONDS => {
            return refuse(format!("--seconds must be 1 to {MAX_SECONDS}"));
        }
        (_, s) => s.unwrap_or(0),
    };

    let store = match KeychainStore::new() {
        Ok(s) => s,
        Err(_) => return refuse("no data directory"),
    };
    let Some(team_id) = store
        .team_ids()
        .ok()
        .and_then(|ids| ids.get(args.team).cloned())
    else {
        return refuse("no stored session at that --team index: sign in with the app first");
    };
    let salt = match salt(store.data_dir()) {
        Some(s) => s,
        None => return refuse("could not read or create the hash salt"),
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
        Client::new(session.clone(), api, SAFARI_USER_AGENT)
    };

    // Later calls go to the team url `auth.test` gives, if it is Slack's (never printed).
    let first = client(&stored.team_url);
    let auth = match first.raw("auth.test", &[]).await {
        Ok(a) => a,
        Err(e) => return fail(&api_failure(e)),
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
    let redactor = Redactor::new(&salt).max_items(args.items);
    let mut runner = Runner::new(client(&base), redactor.clone())
        .with_shape(args.shape)
        .with_auth(auth);

    if cmd == "gateway" {
        let only_channel = if args.self_only {
            match runner.self_dm().await {
                Ok(id) => Some(id),
                Err(f) => return fail(&f),
            }
        } else {
            None
        };
        let rec = Recording {
            base: Url::parse("wss://wss-primary.slack.com/").expect("gateway URL"),
            team_id,
            duration: Duration::from_secs(seconds),
            ping_every: Duration::from_secs(10),
            only_channel,
            user_agent: SAFARI_USER_AGENT.into(),
        };
        let out = gateway::record(&session, &rec, &redactor).await;
        let ok = out["ok"] == true;
        print(&out);
        return if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    if cmd == "run" {
        let (out, ok) = runner.run(&steps).await;
        print(&json!({"ok": ok, "steps": out}));
        return if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let step = match Step::parse(&steps[0]) {
        Ok(s) => s,
        Err(Refusal(r)) => return refuse(r),
    };
    match runner.step(&step).await {
        Ok(reply) => {
            print(&reply);
            ExitCode::SUCCESS
        }
        Err(f) => fail(&f),
    }
}

/// The per-install salt for id hashes (`<data dir>/slack-live/salt`), created on first use.
/// Not a secret of the session: it only keeps hashed ids from being guessed.
fn salt(data_dir: &std::path::Path) -> Option<Vec<u8>> {
    let dir = data_dir.join("slack-live");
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
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(bytes.to_vec())
}
