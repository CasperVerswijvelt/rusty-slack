//! One button press (`blocks.actions`). A press can change something in another system, so it
//! is not a step: it has its own command, one per process, on the message and button given, and
//! it needs [`Confirmed`], which only the phrase typed at the terminal gives.
//! The form is unconfirmed: see docs/reference/drafts-and-actions.md.

use crate::policy::Refusal;
use crate::redact::{is_id, is_ts};
use serde_json::{Map, Value, json};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

/// The one method a press calls. It is on no `call` or `self` allowlist.
pub const METHOD: &str = "blocks.actions";
/// What a press takes: all three, nothing else, plain values only.
pub const PARAMS: [&str; 3] = ["channel", "ts", "button"];
/// The element fields sent back to the app; a field outside this list is dropped.
const ELEMENT_FIELDS: [&str; 5] = ["type", "action_id", "text", "value", "style"];
/// Longest line read from the terminal.
const MAX_TYPED: u64 = 200;

/// The message and button to press, as given on the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub channel: String,
    pub ts: String,
    /// The button's place among the message's buttons, from 1.
    pub button: usize,
}

impl Target {
    /// Checks the parameters before the session is read. References, placeholders and nested
    /// values fail the format checks.
    pub fn parse(v: &Value) -> Result<Self, Refusal> {
        let Value::Object(m) = v else {
            return Err(Refusal::new("params must be a JSON object"));
        };
        if let Some(k) = m.keys().find(|k| !PARAMS.contains(&k.as_str())) {
            return Err(Refusal::new(format!(
                "parameter {k} is not allowed for a press"
            )));
        }
        let channel = m
            .get("channel")
            .and_then(Value::as_str)
            .filter(|c| is_id(c) && c.starts_with(['C', 'D', 'G']))
            .ok_or_else(|| Refusal::new("channel must be a conversation id"))?;
        let ts = m
            .get("ts")
            .and_then(Value::as_str)
            .filter(|t| is_ts(t))
            .ok_or_else(|| Refusal::new("ts must be a message timestamp"))?;
        let button = m
            .get("button")
            .and_then(Value::as_u64)
            .filter(|b| (1..=100).contains(b))
            .ok_or_else(|| Refusal::new("button must be a number from 1"))?;
        Ok(Self {
            channel: channel.to_owned(),
            ts: ts.to_owned(),
            button: button as usize,
        })
    }
}

/// A button found in the fetched message. Its label and value never leave this type, except in
/// the form [`Button::form`] builds for Slack.
pub struct Button {
    target: Target,
    total: usize,
    element: Map<String, Value>,
    block_id: String,
    service_id: String,
    app_id: String,
    team_id: String,
}

impl Button {
    /// The target's button in `message`: top-level blocks only, from an app, without a link.
    /// `own_team` is the signed-in team, used when the message does not name the app's team.
    pub fn find(message: &Value, target: &Target, own_team: &str) -> Result<Self, Refusal> {
        let all = buttons(message);
        let total = all.len();
        let Some((block_id, element)) = all.into_iter().nth(target.button - 1) else {
            return Err(Refusal::new(format!(
                "that message has {total} buttons in its own blocks: no button {}",
                target.button
            )));
        };
        if element.get("url").is_some_and(|u| !u.is_null()) {
            return Err(Refusal::new("that button only opens a link"));
        }
        if !element.get("action_id").is_some_and(Value::is_string) {
            return Err(Refusal::new("that button has no action_id"));
        }
        let id = |v: &Value| v.as_str().filter(|s| is_id(s)).map(String::from);
        let profile = &message["bot_profile"];
        let (Some(service_id), Some(app_id)) = (
            id(&message["bot_id"]),
            id(&message["app_id"]).or_else(|| id(&profile["app_id"])),
        ) else {
            return Err(Refusal::new(
                "that message has no bot_id and app_id: not an app message",
            ));
        };
        Ok(Self {
            target: target.clone(),
            total,
            block_id: block_id
                .ok_or_else(|| Refusal::new("that button's block has no block_id"))?
                .to_owned(),
            service_id,
            app_id,
            team_id: id(&profile["team_id"]).unwrap_or_else(|| own_team.to_owned()),
            element: element.clone(),
        })
    }

    /// What Casper must type. It names the button, so it cannot be typed ahead of the prompt.
    pub fn phrase(&self) -> String {
        format!("press button {} of {}", self.target.button, self.total)
    }

    /// What the terminal shows: the parameters given, and sizes and kinds from the message.
    /// Never the label, the value or a name.
    pub fn describe(&self) -> String {
        let style = match self.element.get("style").and_then(Value::as_str) {
            Some("primary") => "primary",
            Some("danger") => "danger",
            _ => "default",
        };
        let label = self
            .element
            .get("text")
            .map_or(0, |t| t["text"].as_str().map_or(0, |s| s.chars().count()));
        let asks = if self.element.contains_key("confirm") {
            "yes (Slack would show it, this tool does not)"
        } else {
            "no"
        };
        format!(
            "slack-live is about to press ONE button in Slack as you.\n\
             This can change something in another system and cannot be undone here.\n\
             \x20 conversation: {}\n\
             \x20 message ts:   {}\n\
             \x20 button:       {} of {}, counted from the top\n\
             \x20 label:        {label} characters, {style} style\n\
             \x20 app asks for its own confirmation: {asks}\n\
             Check it in Slack first. Anything else than the phrase cancels.\n\
             Type \"{}\": ",
            self.target.channel,
            self.target.ts,
            self.target.button,
            self.total,
            self.phrase()
        )
    }

    /// The `blocks.actions` form. Exists only for a confirmed press.
    pub fn form(&self, _confirmed: &Confirmed, now_ms: u128) -> Vec<(String, String)> {
        let mut action: Map<String, Value> = self
            .element
            .iter()
            .filter(|(k, _)| ELEMENT_FIELDS.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        action.insert("block_id".into(), json!(self.block_id));
        let container = json!({"type": "message", "message_ts": self.target.ts,
            "channel_id": self.target.channel, "is_ephemeral": false});
        [
            ("service_id", self.service_id.clone()),
            ("app_id", self.app_id.clone()),
            ("service_team_id", self.team_id.clone()),
            ("actions", json!([action]).to_string()),
            ("container", container.to_string()),
            ("client_token", format!("web-{now_ms}")),
            ("state", json!({"values": {}}).to_string()),
        ]
        .map(|(k, v)| (k.to_owned(), v))
        .to_vec()
    }
}

/// The buttons of a message's own blocks in reading order, with their block's id.
fn buttons(message: &Value) -> Vec<(Option<&str>, &Map<String, Value>)> {
    let mut out = Vec::new();
    for block in message["blocks"].as_array().into_iter().flatten() {
        let elements: Vec<&Value> = match block["type"].as_str() {
            Some("actions") => block["elements"].as_array().into_iter().flatten().collect(),
            Some("section") => vec![&block["accessory"]],
            _ => continue,
        };
        for e in elements {
            if let Value::Object(m) = e
                && e["type"] == "button"
            {
                out.push((block["block_id"].as_str(), m));
            }
        }
    }
    out
}

/// Proof that the phrase was typed. Only [`confirm`] makes one.
#[derive(Debug)]
pub struct Confirmed(());

/// Where the phrase is typed: [`Tty`], or a stand-in in tests.
pub trait Ask {
    /// Shows `prompt` and returns the line typed.
    fn ask(&mut self, prompt: &str) -> Result<String, Refusal>;
}

/// Shows the target and refuses unless its exact phrase is typed.
pub fn confirm(button: &Button, ask: &mut dyn Ask) -> Result<Confirmed, Refusal> {
    if ask.ask(&button.describe())?.trim_end_matches(['\r', '\n']) == button.phrase() {
        Ok(Confirmed(()))
    } else {
        Err(Refusal::new(
            "the press was not confirmed: nothing was sent",
        ))
    }
}

/// The controlling terminal. Never stdin, a flag or an environment variable.
pub struct Tty(File);

impl Tty {
    /// Refused without a controlling terminal, and in an agent's shell (`CLAUDECODE`).
    pub fn open() -> Result<Self, Refusal> {
        Self::open_at(
            Path::new("/dev/tty"),
            std::env::var_os("CLAUDECODE").is_some(),
        )
    }

    fn open_at(path: &Path, agent: bool) -> Result<Self, Refusal> {
        if agent {
            return Err(Refusal::new(
                "a press runs only in Casper's own terminal, not in an agent's shell",
            ));
        }
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map(Self)
            .map_err(|_| Refusal::new("a press needs a terminal to confirm at: there is none"))
    }
}

impl Ask for Tty {
    fn ask(&mut self, prompt: &str) -> Result<String, Refusal> {
        let failed = |_| Refusal::new("could not ask at the terminal: nothing was sent");
        self.0.write_all(prompt.as_bytes()).map_err(failed)?;
        self.0.flush().map_err(failed)?;
        let mut line = String::new();
        BufReader::new((&self.0).take(MAX_TYPED))
            .read_line(&mut line)
            .map_err(failed)?;
        Ok(line)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Types a fixed line and keeps what was shown.
    pub(crate) struct Types(pub &'static str, pub String);

    impl Ask for Types {
        fn ask(&mut self, prompt: &str) -> Result<String, Refusal> {
            self.1 = prompt.to_owned();
            Ok(self.0.to_owned())
        }
    }

    pub(crate) const TS: &str = "1700000001.000100";

    pub(crate) fn app_message() -> Value {
        json!({"type": "message", "ts": TS, "bot_id": "B0BOT12345", "app_id": "A0APP12345",
            "bot_profile": {"team_id": "T0APPTEAM1"}, "text": "Deploy secret-service?",
            "blocks": [
                {"type": "section", "block_id": "s1", "accessory":
                    {"type": "button", "action_id": "open", "url": "https://x.example/",
                     "text": {"type": "plain_text", "text": "Open"}}},
                {"type": "actions", "block_id": "a1", "elements": [
                    {"type": "static_select", "action_id": "pick"},
                    {"type": "button", "action_id": "approve", "style": "danger",
                     "value": "secret-value", "confirm": {"title": "x"}, "extra": "dropped",
                     "text": {"type": "plain_text", "text": "Approve secret"}}]}]})
    }

    pub(crate) fn target(button: usize) -> Target {
        Target {
            channel: "C0PUBLIC12".into(),
            ts: TS.into(),
            button,
        }
    }

    #[test]
    fn a_press_takes_exactly_a_message_and_a_button() {
        let ok = json!({"channel": "C0PUBLIC12", "ts": TS, "button": 2});
        assert_eq!(Target::parse(&ok).unwrap(), target(2));
        let with = |k: &str, v: Value| {
            let mut p = ok.clone();
            p[k] = v;
            p
        };
        for p in [
            json!([]),
            json!({"channel": "C0PUBLIC12", "ts": TS}),
            // Extra parameters, a confirmation among them.
            with("confirm", json!("press button 2 of 2")),
            with("value", json!("x")),
            with("actions", json!([{"action_id": "x"}])),
            with("container", json!({"channel_id": "C0OTHER123"})),
            // References and placeholders.
            with("channel", json!("$0/channels/0/id")),
            with("channel", json!("self")),
            with("ts", json!("$0/messages/0/ts")),
            with("button", json!("$0/x")),
            // Nested values.
            with("channel", json!({"channel_id": "C0PUBLIC12"})),
            with("channel", json!(["C0PUBLIC12", "C0OTHER123"])),
            with("ts", json!([TS])),
            // Not a conversation, a timestamp or a button.
            with("channel", json!("U0PERSON12")),
            with("ts", json!("now")),
            with("button", json!(0)),
            with("button", json!(1.5)),
        ] {
            assert!(Target::parse(&p).is_err(), "{p}");
        }
    }

    #[test]
    fn only_an_app_button_without_a_link_can_be_pressed() {
        let find = |m: &Value, n| Button::find(m, &target(n), "T0OWNTEAM1").map(|_| ());
        let m = app_message();
        assert!(find(&m, 2).is_ok());
        assert!(find(&m, 1).unwrap_err().0.contains("link"));
        assert!(find(&m, 3).unwrap_err().0.contains("2 buttons"));
        let mut person = m.clone();
        person.as_object_mut().unwrap().remove("bot_id");
        assert!(find(&person, 2).unwrap_err().0.contains("app message"));
        assert!(find(&json!({"attachments": [{"blocks": m["blocks"]}]}), 1).is_err());
    }

    #[test]
    fn only_the_exact_phrase_confirms_and_the_prompt_shows_no_content() {
        let b = Button::find(&app_message(), &target(2), "T0OWNTEAM1").unwrap();
        for typed in [
            "",
            "\n",
            "y\n",
            "yes\n",
            "press button 1 of 2\n",
            "PRESS BUTTON 2 OF 2\n",
        ] {
            assert!(
                confirm(&b, &mut Types(typed, String::new())).is_err(),
                "{typed:?}"
            );
        }
        let mut right = Types("press button 2 of 2\n", String::new());
        assert!(confirm(&b, &mut right).is_ok());
        assert!(right.1.contains("14 characters, danger"), "{}", right.1);
        for leak in ["secret", "Approve", "approve", "Deploy"] {
            assert!(!right.1.contains(leak), "{leak} in {}", right.1);
        }
    }

    #[test]
    fn the_form_presses_the_named_button_only() {
        let b = Button::find(&app_message(), &target(2), "T0OWNTEAM1").unwrap();
        let ok = confirm(&b, &mut Types("press button 2 of 2", String::new())).unwrap();
        let form: std::collections::BTreeMap<_, _> =
            b.form(&ok, 1700000000123).into_iter().collect();
        let json_of = |k: &str| serde_json::from_str::<Value>(&form[k]).unwrap();
        assert_eq!(
            json_of("actions"),
            json!([{"type": "button", "action_id": "approve", "block_id": "a1", "style": "danger",
                "value": "secret-value", "text": {"type": "plain_text", "text": "Approve secret"}}])
        );
        assert_eq!(
            json_of("container"),
            json!({"type": "message", "message_ts": TS, "channel_id": "C0PUBLIC12",
                "is_ephemeral": false})
        );
        assert_eq!(form["service_id"], "B0BOT12345");
        assert_eq!(form["app_id"], "A0APP12345");
        assert_eq!(form["service_team_id"], "T0APPTEAM1");
        assert_eq!(form["client_token"], "web-1700000000123");
        assert_eq!(form.len(), 7);
    }

    #[test]
    fn without_a_terminal_or_in_an_agents_shell_there_is_no_press() {
        let missing = std::env::temp_dir().join("slack-live-no-such-tty");
        assert!(Tty::open_at(&missing, false).is_err());
        // Refused before the terminal is opened, even where one exists.
        assert!(Tty::open_at(Path::new("/dev/null"), true).is_err());
    }
}
