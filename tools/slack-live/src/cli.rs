//! Command line parsing and the full check of a request, run before the session is read: a
//! request [`plan`] refuses never reads the Keychain and never calls Slack.

use crate::pictures::Letter;
use crate::policy::{Ctx, Refusal, Step, check_recording_steps, prepare};
use crate::press::Target;
use crate::redact::is_ts;
use crate::runner::MAX_STEPS;
use crate::strict;
use serde_json::{Value, json};
use std::time::Duration;

/// Longest gateway recording: an agent's command must end within about three minutes.
pub const MAX_SECONDS: u64 = 150;
/// Whatever happens, the process ends after this (a watchdog thread): an agent's command must
/// end within about three minutes.
pub const BACKSTOP: Duration = Duration::from_secs(170);
/// Time kept free before the backstop when a gateway recording is shortened to fit.
pub const GATEWAY_MARGIN: Duration = Duration::from_secs(5);

/// How long a gateway recording may last when `elapsed` has passed since start: the requested
/// time, shortened so it ends [`GATEWAY_MARGIN`] before the backstop.
pub fn gateway_duration(requested: Duration, elapsed: Duration) -> Duration {
    requested.min(BACKSTOP.saturating_sub(elapsed + GATEWAY_MARGIN))
}

/// Default array length in redacted output.
pub const DEFAULT_ITEMS: usize = 20;

pub const USAGE: &str = "usage: slack-live [--team N] [--shape] [--items N] <command>
  call <method> [params|-]        read method from the allowlist, redacted reply
  self <method> [params|-]        write or read in your self-DM (\"channel\": \"self\")
  run [steps|-]                   up to 50 steps [{\"call\"|\"self\": method, \"params\": {...}}]
  gateway --seconds N [--self-only]  record realtime event shapes (N up to 150), sends only pings
          [--steps steps|-]       and run these self steps (no drafts) during the recording
  press <target>                  press ONE button, {\"channel\", \"ts\", \"button\": 1..}; asks
                                  Casper for Touch ID or his password, never retried
  media <ts>                      the files of one self-DM message: types, container, codecs,
                                  and whether the cookie alone fetches them; no content
  edge-pictures <letter>          counts of picture fields in the composer's people search
  methods                         print the allowlists (no Keychain)
params and steps are JSON, from the argument or stdin (\"-\"). \"self\" and \"me\" stand for
the self-DM and your user id; \"$N/json/pointer\" takes a value from step N's raw reply.";

#[derive(Debug)]
pub enum Command {
    Help,
    Methods,
    /// One `call` or `self` step (`single`), or the steps of `run`.
    Steps {
        steps: Vec<Step>,
        single: bool,
    },
    Gateway {
        seconds: u64,
        self_only: bool,
        /// `self` steps to run while recording.
        steps: Vec<Step>,
    },
    /// One `blocks.actions` press, confirmed in the macOS dialog.
    Press(Target),
    /// Counts of picture fields in one edge people search.
    EdgePictures(Letter),
    /// What the files of the self-DM message at this ts are.
    Media(String),
}

#[derive(Debug)]
pub struct Plan {
    pub team: usize,
    pub shape: bool,
    pub items: usize,
    pub command: Command,
}

/// Parses `args` (without the program name) and checks every step with placeholder ids.
/// `stdin` is read only for a `-` input (or `run` without an argument).
pub fn plan(
    args: &[String],
    stdin: impl FnOnce() -> Result<String, Refusal>,
) -> Result<Plan, Refusal> {
    let mut team = 0;
    let mut shape = false;
    let mut items = DEFAULT_ITEMS;
    let mut seconds = None;
    let mut self_only = false;
    let mut during = None;
    let mut rest = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut number = |name: &str| {
            it.next()
                .and_then(|v| v.parse::<u64>().ok())
                .ok_or_else(|| Refusal::new(format!("{name} needs a number")))
        };
        match arg.as_str() {
            "--team" => team = number("--team")? as usize,
            "--items" => items = number("--items")? as usize,
            "--seconds" => seconds = Some(number("--seconds")?),
            "--shape" => shape = true,
            "--self-only" => self_only = true,
            "--steps" => {
                let steps = it.next().cloned();
                during = Some(steps.ok_or_else(|| Refusal::new("--steps needs steps"))?);
            }
            "-h" | "--help" => rest.push("help".to_owned()),
            _ => rest.push(arg.clone()),
        }
    }
    let cmd = rest.first().map(String::as_str).unwrap_or("help");
    if during.is_some() && cmd != "gateway" {
        return Err(Refusal::new("--steps goes with gateway"));
    }
    let command = match cmd {
        "help" => Command::Help,
        "methods" => Command::Methods,
        "call" | "self" => {
            let method = rest
                .get(1)
                .ok_or_else(|| Refusal::new(format!("{cmd} needs a method")))?;
            let params = json_input(rest.get(2), false, stdin)?;
            let step = Step::parse(&json!({(cmd): method, "params": params}))?;
            Command::Steps {
                steps: vec![step],
                single: true,
            }
        }
        "run" => {
            let steps = parse_steps(json_input(rest.get(1), true, stdin)?)?;
            Command::Steps {
                steps,
                single: false,
            }
        }
        "press" => match rest.as_slice() {
            [_, target] => Command::Press(Target::parse(&strict::parse(target)?)?),
            _ => return Err(Refusal::new("press needs one target")),
        },
        "media" => match rest.as_slice() {
            [_, ts] if is_ts(ts) => Command::Media(ts.clone()),
            _ => return Err(Refusal::new("media needs one message ts of your self-DM")),
        },
        "edge-pictures" => match rest.as_slice() {
            [_, letter] => Command::EdgePictures(Letter::parse(letter)?),
            _ => return Err(Refusal::new("edge-pictures needs one letter")),
        },
        "gateway" => match seconds {
            Some(s) if (1..=MAX_SECONDS).contains(&s) => {
                let steps = match &during {
                    Some(_) => parse_steps(json_input(during.as_ref(), false, stdin)?)?,
                    None => Vec::new(),
                };
                check_recording_steps(&steps)?;
                Command::Gateway {
                    seconds: s,
                    self_only,
                    steps,
                }
            }
            _ => {
                return Err(Refusal::new(format!(
                    "gateway needs --seconds 1 to {MAX_SECONDS}"
                )));
            }
        },
        other => {
            return Err(Refusal::new(format!(
                "unknown command {other}; see slack-live help"
            )));
        }
    };
    if let Command::Steps { steps, .. } | Command::Gateway { steps, .. } = &command {
        let modes: Vec<_> = steps.iter().map(|s| s.mode).collect();
        for (i, step) in steps.iter().enumerate() {
            prepare(step, &Ctx::placeholder(&modes[..i]))
                .map_err(|r| Refusal::new(format!("step {i}: {}", r.0)))?;
        }
    }
    Ok(Plan {
        team,
        shape,
        items,
        command,
    })
}

fn parse_steps(v: Value) -> Result<Vec<Step>, Refusal> {
    let Value::Array(raw) = v else {
        return Err(Refusal::new("steps must be a JSON array"));
    };
    if raw.len() > MAX_STEPS {
        return Err(Refusal::new(format!("run takes at most {MAX_STEPS} steps")));
    }
    raw.iter().map(Step::parse).collect()
}

/// JSON from `arg`, or from stdin when it is `-` (or missing and `stdin_default`).
fn json_input(
    arg: Option<&String>,
    stdin_default: bool,
    stdin: impl FnOnce() -> Result<String, Refusal>,
) -> Result<Value, Refusal> {
    let raw = match arg.map(String::as_str) {
        Some("-") => stdin()?,
        Some(s) => s.to_owned(),
        None if stdin_default => stdin()?,
        None => return Ok(json!({})),
    };
    strict::parse(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn no_stdin() -> Result<String, Refusal> {
        panic!("stdin read")
    }

    /// Everything the policy refuses is refused here, before the session is read.
    #[test]
    fn plan_refuses_before_the_session_is_read() {
        let refused = [
            args(&["call", "chat.postMessage"]),
            args(&["call", "users.list"]),
            args(&["call", "conversations.history", "[1]"]),
            args(&[
                "self",
                "chat.postMessage",
                r#"{"channel": "C0OTHER123", "text": "x"}"#,
            ]),
            args(&["self", "chat.postMessage", r#"{"text": "no channel"}"#]),
            args(&[
                "self",
                "reactions.remove",
                r#"{"channel": "self", "name": "eyes", "file": "F0ABC1234"}"#,
            ]),
            args(&[
                "self",
                "chat.postMessage",
                r#"{"channel": "self", "blocks": "x"}"#,
            ]),
            args(&[
                "self",
                "chat.postMessage",
                r#"{"channel": "self", "text": "<#C0OTHER123>"}"#,
            ]),
            args(&["gateway"]),
            args(&["gateway", "--seconds", "151"]),
            args(&["self"]),
            args(&["bogus"]),
        ];
        for a in refused {
            assert!(plan(&a, no_stdin).is_err(), "{a:?}");
        }
        // A self step may not copy text from an earlier step, nor refer forward.
        let steps = r#"[{"call": "conversations.history", "params": {"channel": "C0X1234567"}},
            {"self": "chat.postMessage", "params": {"channel": "self", "text": "$0/messages/0/text"}}]"#;
        assert!(plan(&args(&["run", steps]), no_stdin).is_err());
        let steps = r#"[{"call": "conversations.history", "params": {"channel": "C0X1234567"}},
            {"self": "chat.delete", "params": {"channel": "self", "ts": "$0/messages/0/ts"}}]"#;
        assert!(plan(&args(&["run", steps]), no_stdin).is_err());
        let steps = r#"[{"self": "chat.delete", "params": {"channel": "self", "ts": "$0/ts"}}]"#;
        assert!(plan(&args(&["run", steps]), no_stdin).is_err());
        let many = json!(vec![json!({"call": "auth.test"}); MAX_STEPS + 1]).to_string();
        assert!(plan(&args(&["run", &many]), no_stdin).is_err());
    }

    #[test]
    fn plan_accepts_valid_requests() {
        for a in [
            args(&["call", "auth.test"]),
            args(&["--shape", "call", "client.userBoot"]),
            args(&[
                "self",
                "chat.postMessage",
                r#"{"channel": "self", "text": "hi"}"#,
            ]),
            args(&["gateway", "--seconds", "150", "--self-only"]),
            args(&["methods"]),
        ] {
            assert!(plan(&a, no_stdin).is_ok(), "{a:?}");
        }
        let steps = r#"[{"self": "chat.postMessage", "params": {"channel": "self", "text": "a"}},
            {"self": "chat.delete", "params": {"channel": "self", "ts": "$0/ts"}}]"#;
        let p = plan(&args(&["run", "-"]), || Ok(steps.to_owned())).unwrap();
        assert!(
            matches!(p.command, Command::Steps { ref steps, single: false } if steps.len() == 2)
        );
    }

    #[test]
    fn recording_steps_get_the_same_checks_as_run() {
        let with = |steps: &str| args(&["gateway", "--seconds", "60", "--steps", steps]);
        let post = r#"{"self": "chat.postMessage", "params": {"channel": "self", "text": "a"}}"#;
        let react = r#"{"self": "reactions.add", "params": {"channel": "self", "name": "eyes", "timestamp": "$0/ts"}}"#;
        let p = plan(&with(&format!("[{post}, {react}]")), no_stdin).unwrap();
        assert!(matches!(p.command, Command::Gateway { ref steps, .. } if steps.len() == 2));
        for steps in [
            r#"{}"#.to_owned(),
            react.to_owned(),
            format!("[{react}]"),
            r#"[{"call": "auth.test"}]"#.to_owned(),
            r#"[{"self": "drafts.list"}]"#.to_owned(),
            r#"[{"self": "blocks.actions"}]"#.to_owned(),
            r#"[{"self": "chat.postMessage", "params": {"channel": "C0OTHER123", "text": "x"}}]"#
                .to_owned(),
            r#"[{"self": "chat.postMessage", "params": {"channel": "C0OTHER123", "channel": "self"}}]"#
                .to_owned(),
            json!(vec![json!({"self": "pins.list", "params": {"channel": "self"}}); MAX_STEPS + 1])
                .to_string(),
        ] {
            assert!(plan(&with(&steps), no_stdin).is_err(), "{steps}");
        }
        assert!(plan(&args(&["run", "[]", "--steps", "[]"]), no_stdin).is_err());
        assert!(plan(&args(&["gateway", "--seconds", "60", "--steps"]), no_stdin).is_err());
    }

    #[test]
    fn a_press_is_its_own_command_without_a_way_to_confirm() {
        let target = r#"{"channel": "C0PUBLIC12", "ts": "1700000001.000100", "button": 1}"#;
        let p = plan(&args(&["press", target]), no_stdin).unwrap();
        assert!(matches!(p.command, Command::Press(ref t) if t.button == 1));
        for a in [
            args(&["press"]),
            // `no_stdin` panics if a press ever reads stdin.
            args(&["press", "-"]),
            args(&["press", target, "yes"]),
            args(&["press", target, "--yes"]),
            args(&["press", target, target]),
            args(&[
                "press",
                r#"{"channel": "C0OTHER123", "channel": "C0PUBLIC12", "ts": "1700000001.000100", "button": 1}"#,
            ]),
            args(&["call", "blocks.actions", target]),
            args(&["self", "blocks.actions", target]),
            args(&["run", r#"[{"press": {"button": 1}}]"#]),
        ] {
            assert!(plan(&a, no_stdin).is_err(), "{a:?}");
        }
    }

    #[test]
    fn media_takes_exactly_one_ts() {
        let p = plan(&args(&["media", "1700000001.000100"]), no_stdin).unwrap();
        assert!(matches!(p.command, Command::Media(ref t) if t == "1700000001.000100"));
        for a in [
            args(&["media"]),
            args(&["media", "-"]),
            args(&["media", "https://files.slack.com/x"]),
            args(&["media", "1700000001.000100", "C0OTHER123"]),
        ] {
            assert!(plan(&a, no_stdin).is_err(), "{a:?}");
        }
    }

    #[test]
    fn edge_pictures_takes_exactly_one_letter() {
        for ok in ["a", "Z"] {
            let p = plan(&args(&["edge-pictures", ok]), no_stdin).unwrap();
            assert!(matches!(p.command, Command::EdgePictures(ref l) if l.as_str() == ok));
        }
        for bad in [
            "",
            "ab",
            "1",
            "-",
            " ",
            "a ",
            "\u{e9}",
            "*",
            "$0/x",
            r#"{"query":"a"}"#,
        ] {
            let r = plan(&args(&["edge-pictures", bad]), no_stdin).unwrap_err();
            assert_eq!(r.0, "edge-pictures needs exactly one letter a-z", "{bad}");
        }
        for a in [
            args(&["edge-pictures"]),
            args(&["edge-pictures", "a", "b"]),
            // No other way to the edge API.
            args(&["call", "users/search", r#"{"query": "a"}"#]),
            args(&["call", "users/list"]),
            args(&["self", "users/search"]),
            args(&["run", r#"[{"edge-pictures": "a"}]"#]),
        ] {
            assert!(plan(&a, no_stdin).is_err(), "{a:?}");
        }
    }

    #[test]
    fn gateway_recordings_shrink_to_end_before_the_backstop() {
        let s = Duration::from_secs;
        assert_eq!(gateway_duration(s(150), s(2)), s(150));
        assert_eq!(gateway_duration(s(150), s(20)), s(145));
        assert_eq!(gateway_duration(s(60), s(100)), s(60));
        assert_eq!(gateway_duration(s(150), s(169)), Duration::ZERO);
    }
}
