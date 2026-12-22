//! One button press (`blocks.actions`). A press can change something in another system, so it
//! is not a step: it has its own command, one per process, on the message and button given, and
//! it needs [`Confirmed`], which only the macOS owner authentication dialog gives.
//! The form is unconfirmed: see docs/reference/drafts-and-actions.md.

use crate::policy::Refusal;
use crate::redact::{is_id, is_ts};
use serde_json::{Map, Value, json};
#[cfg(any(target_os = "macos", test))]
use std::sync::mpsc::Receiver;
use std::time::Duration;

/// The one method a press calls. It is on no `call` or `self` allowlist.
pub const METHOD: &str = "blocks.actions";
/// What a press takes: all three, nothing else, plain values only.
pub const PARAMS: [&str; 3] = ["channel", "ts", "button"];
/// The element fields sent back to the app; a field outside this list is dropped.
const ELEMENT_FIELDS: [&str; 5] = ["type", "action_id", "text", "value", "style"];
/// How long the dialog stays up, within the run's deadline.
pub const CONFIRM_WAIT: Duration = Duration::from_secs(60);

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

    /// What the dialog shows. macOS puts "slack-live is trying to" in front. Never the label,
    /// the value or a name.
    pub fn reason(&self) -> String {
        let style = match self.element.get("style").and_then(Value::as_str) {
            Some("primary") => "primary",
            Some("danger") => "danger",
            _ => "default",
        };
        format!(
            "press a button in a Slack message as you: button {} of {}, {style} style",
            self.target.button, self.total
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

/// Proof that the owner of this Mac approved the press. Only [`confirm`] makes one.
#[derive(Debug)]
pub struct Confirmed(());

/// Who approves a press: [`DeviceOwner`], or a stand-in in tests.
pub trait Approve {
    /// Asks with `reason` for at most `wait`. Anything but an approval is a refusal.
    fn approve(&mut self, reason: &str, wait: Duration) -> Result<(), Refusal>;
}

/// Asks to approve this one button.
pub fn confirm(
    button: &Button,
    approve: &mut dyn Approve,
    wait: Duration,
) -> Result<Confirmed, Refusal> {
    approve.approve(&button.reason(), wait).map(Confirmed)
}

/// The macOS dialog for Touch ID, Apple Watch or the login password. The system draws and
/// answers it, so no input of this process (stdin, a terminal, a flag, a variable) can.
pub struct DeviceOwner;

impl DeviceOwner {
    /// Refused where the dialog cannot be shown. Shows nothing.
    pub fn available() -> Result<(), Refusal> {
        system::available()
    }
}

impl Approve for DeviceOwner {
    fn approve(&mut self, reason: &str, wait: Duration) -> Result<(), Refusal> {
        system::ask(reason, wait)
    }
}

/// The dialog's answer: `Err` holds the LocalAuthentication error code. No answer within
/// `wait` is a refusal.
#[cfg(any(target_os = "macos", test))]
fn answer(reply: &Receiver<Result<(), isize>>, wait: Duration) -> Result<(), Refusal> {
    match reply.recv_timeout(wait) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(code)) => Err(Refusal::new(format!(
            "the press was not confirmed (LocalAuthentication {code}): nothing was sent"
        ))),
        Err(_) => Err(Refusal::new(
            "the press was not confirmed in time: nothing was sent",
        )),
    }
}

#[cfg(all(target_os = "macos", not(test)))]
mod system {
    use super::{Refusal, answer};
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSString};
    use objc2_local_authentication::{LAContext, LAPolicy};
    use std::sync::mpsc;
    use std::time::Duration;

    const POLICY: LAPolicy = LAPolicy::DeviceOwnerAuthentication;

    pub fn available() -> Result<(), Refusal> {
        // SAFETY: plain calls on a context this function owns.
        unsafe { LAContext::new().canEvaluatePolicy_error(POLICY) }.map_err(|e| {
            Refusal::new(format!(
                "a press needs Touch ID or the login password (LocalAuthentication {})",
                e.code()
            ))
        })
    }

    pub fn ask(reason: &str, wait: Duration) -> Result<(), Refusal> {
        let (tx, rx) = mpsc::channel();
        let reply = RcBlock::new(move |ok: Bool, error: *mut NSError| {
            // SAFETY: the system passes null or an error that lives through this call.
            let code = unsafe { error.as_ref() }.map_or(0, NSError::code);
            let _ = tx.send(if ok.as_bool() { Ok(()) } else { Err(code) });
        });
        // SAFETY: the block owns what it captures, and the system may call it on any thread:
        // the sender is `Send`.
        let context = unsafe {
            // A new context per press, so no earlier authentication counts.
            let context = LAContext::new();
            context.setTouchIDAuthenticationAllowableReuseDuration(0.0);
            context.evaluatePolicy_localizedReason_reply(
                POLICY,
                &NSString::from_str(reason),
                &reply,
            );
            context
        };
        let out = answer(&rx, wait);
        // Closes a dialog that is still up. An answer after this goes nowhere.
        // SAFETY: a plain call on the context above.
        unsafe { context.invalidate() };
        out
    }
}

#[cfg(all(not(target_os = "macos"), not(test)))]
mod system {
    use super::Refusal;
    use std::time::Duration;

    pub fn available() -> Result<(), Refusal> {
        Err(Refusal::new("a press works on macOS only"))
    }

    pub fn ask(_: &str, _: Duration) -> Result<(), Refusal> {
        available()
    }
}

/// Unit tests never raise the real dialog: this stand-in refuses and names what it was asked.
#[cfg(test)]
mod system {
    use super::Refusal;
    use std::time::Duration;

    pub fn available() -> Result<(), Refusal> {
        Ok(())
    }

    pub fn ask(reason: &str, wait: Duration) -> Result<(), Refusal> {
        Err(Refusal::new(format!("system dialog, {wait:?}: {reason}")))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Answers as told and keeps what it was asked.
    pub(crate) struct Says {
        pub yes: bool,
        pub asked: Vec<(String, Duration)>,
    }

    pub(crate) fn says(yes: bool) -> Says {
        Says {
            yes,
            asked: Vec::new(),
        }
    }

    impl Approve for Says {
        fn approve(&mut self, reason: &str, wait: Duration) -> Result<(), Refusal> {
            self.asked.push((reason.to_owned(), wait));
            self.yes.then_some(()).ok_or_else(|| Refusal::new("no"))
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
            with("confirm", json!(true)),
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
    fn the_dialog_names_the_button_and_shows_no_content() {
        let b = Button::find(&app_message(), &target(2), "T0OWNTEAM1").unwrap();
        assert!(confirm(&b, &mut says(false), CONFIRM_WAIT).is_err());
        let mut yes = says(true);
        assert!(confirm(&b, &mut yes, CONFIRM_WAIT).is_ok());
        assert_eq!(
            yes.asked[0].0,
            "press a button in a Slack message as you: button 2 of 2, danger style"
        );
    }

    #[test]
    fn only_an_approval_in_time_counts() {
        let ask = |sent: Option<Result<(), isize>>| {
            let (tx, rx) = std::sync::mpsc::channel();
            if let Some(r) = sent {
                tx.send(r).unwrap();
            }
            // `tx` lives on: without an answer this is a timeout.
            let out = answer(&rx, Duration::from_millis(20));
            drop(tx);
            out
        };
        assert!(ask(Some(Ok(()))).is_ok());
        // -2 is LAErrorUserCancel.
        assert!(ask(Some(Err(-2))).unwrap_err().0.contains("-2"));
        assert!(ask(None).unwrap_err().0.contains("in time"));
        // The system dropped the block without calling it.
        let (_, rx) = std::sync::mpsc::channel();
        assert!(answer(&rx, CONFIRM_WAIT).is_err());
    }

    #[test]
    fn the_form_presses_the_named_button_only() {
        let b = Button::find(&app_message(), &target(2), "T0OWNTEAM1").unwrap();
        let ok = confirm(&b, &mut says(true), CONFIRM_WAIT).unwrap();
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
}
