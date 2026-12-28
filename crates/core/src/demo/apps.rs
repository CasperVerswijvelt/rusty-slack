//! #app-controls (#103): one message per family of app controls, and the demo app behind them.
//! A use edits the message to say what was chosen, a moment later, as a real app does. Added
//! after `demo::build`, so the pinned main demo stays as it is.

use super::links::BOT;
use super::*;
use crate::interact::time;
use chrono::{NaiveDate, NaiveTime};
use serde_json::{Value, json};
use slack_api::{
    AttachmentAction, AttachmentSuggestions, BlockAction, BlockSuggestions, Container, Element,
    Error, OptionGroup,
};
use slack_store::{BlockRecord, BlockTextRecord, ElementRecord, ElementValue};

pub(crate) const APPS: &str = "CDEMOAPP";
/// The bot that posts in [`APPS`].
pub(super) const APPS_BOT: &str = "BDEMO16";
/// How long the app takes to edit its message, or to answer a search.
const THINKS: Duration = Duration::from_millis(600);
/// Slack gives an app this long.
const GIVES_UP: Duration = Duration::from_secs(3);

const PROJECTS: [&str; 8] = [
    "Apollo",
    "Borealis",
    "Cassini",
    "Discovery",
    "Endeavour",
    "Galileo",
    "Horizon",
    "Juno",
];
const PLACES: [&str; 6] = [
    "Antwerp",
    "Berlin",
    "Copenhagen",
    "Dublin",
    "Lisbon",
    "Oslo",
];

fn plain(t: &str) -> Value {
    json!({"type": "plain_text", "text": t, "emoji": true})
}

fn mrkdwn(t: &str) -> Value {
    json!({"type": "mrkdwn", "text": t})
}

fn opt(t: &str) -> Value {
    json!({"text": plain(t), "value": t.to_lowercase()})
}

fn opts(list: &[&str]) -> Value {
    list.iter().map(|t| opt(t)).collect()
}

fn described(t: &str, description: &str) -> Value {
    json!({"text": plain(t), "value": t.to_lowercase(), "description": plain(description)})
}

/// A control: `more` is added to its type and action id, which is also its placeholder.
fn control(kind: &str, action: &str, more: Value) -> Value {
    let mut v = json!({"type": kind, "action_id": action});
    if kind.contains("select") || kind.contains("picker") && kind != "datetimepicker" {
        v["placeholder"] = plain(action);
    }
    if let (Some(v), Value::Object(more)) = (v.as_object_mut(), more) {
        v.extend(more);
    }
    v
}

fn button(label: &str, more: Value) -> Value {
    let mut v = control("button", label, more);
    v["text"] = plain(label);
    v
}

/// What each message says, and its controls or, for the last, its attachment.
fn families() -> Vec<(&'static str, Vec<Value>, Option<Value>)> {
    let sizes = opts(&["Small", "Medium", "Large"]);
    let groups = json!([
        {"label": plain("Backend"), "options": opts(&["Gateway", "Worker", "Scheduler"])},
        {"label": plain("Frontend"), "options": opts(&["Website", "Desktop app"])},
    ]);
    vec![
        (
            "*Expense report* for the team offsite, 412 euro",
            vec![
                button("Approve", json!({"style": "primary", "value": "yes"})),
                button(
                    "Reject",
                    json!({"style": "danger", "value": "no", "confirm": {
                        "title": plain("Reject this report?"),
                        "text": mrkdwn("The sender gets *a message* about it."),
                        "confirm": plain("Reject"), "deny": plain("Keep"), "style": "danger"}}),
                ),
                button("Ask later", json!({"value": "later"})),
                button(
                    "Open report",
                    json!({"url": "https://expenses.example.com/reports/412"}),
                ),
            ],
            None,
        ),
        (
            "*Pick one*: own options, options in groups, and options the app searches",
            vec![
                control("static_select", "Size", json!({"options": sizes})),
                control("static_select", "Service", json!({"option_groups": groups})),
                control("external_select", "Project", json!({"min_query_length": 0})),
                control("external_select", "City", json!({"min_query_length": 2})),
            ],
            None,
        ),
        (
            "*Pick someone or somewhere*",
            vec![
                control("users_select", "Assignee", json!({})),
                control("channels_select", "Channel", json!({})),
                control("conversations_select", "Conversation", json!({})),
            ],
            None,
        ),
        (
            "*Pick several*: toppings take two at most",
            vec![
                control(
                    "multi_static_select",
                    "Toppings",
                    json!({"options": opts(&["Basil", "Olives", "Mushrooms", "Capers"]),
                        "max_selected_items": 2}),
                ),
                control(
                    "multi_external_select",
                    "Projects",
                    json!({"min_query_length": 1}),
                ),
                control(
                    "multi_users_select",
                    "Reviewers",
                    json!({"initial_users": ["UDEMO1"]}),
                ),
                control("multi_channels_select", "Channels", json!({})),
                control(
                    "multi_conversations_select",
                    "People to tell",
                    json!({"filter": {"include": ["im", "mpim"], "exclude_bot_users": true},
                        "confirm": {"title": plain("Tell them?"),
                            "text": mrkdwn("They get *a message* about the release."),
                            "confirm": plain("Tell"), "deny": plain("Cancel")}}),
                ),
            ],
            None,
        ),
        (
            "*Nightly build* 2.4.1 is ready",
            vec![control(
                "overflow",
                "More",
                json!({"options": [opt("Build again"), opt("Mark as bad"),
                    {"text": plain("Open the log"), "value": "log",
                        "url": "https://ci.example.com/builds/241"}]}),
            )],
            None,
        ),
        (
            "*Plan the release*",
            vec![
                control("datepicker", "Date", json!({"initial_date": "2026-12-18"})),
                control("timepicker", "Time", json!({})),
                control("datetimepicker", "Announce at", json!({})),
            ],
            None,
        ),
        (
            "*Release checklist*",
            vec![
                control(
                    "checkboxes",
                    "Checklist",
                    json!({"options": [
                            described("Changelog", "Every user facing change has a line"),
                            described("Screenshots", "Light and dark"),
                            opt("Announcement")],
                        "initial_options": [described("Changelog", "Every user facing change has a line")]}),
                ),
                control(
                    "radio_buttons",
                    "Channel of the release",
                    json!({"options": [opt("Stable"), opt("Beta"), opt("Nightly")],
                        "initial_option": opt("Beta")}),
                ),
            ],
            None,
        ),
        (
            "A reminder in the older format",
            Vec::new(),
            Some(
                json!({"id": 1, "callback_id": "reminder", "color": "2da44e",
                "fallback": "Stand-up notes are due", "text": "Stand-up notes are due",
                "actions": [
                    {"id": "1", "name": "done", "type": "button", "text": "Done", "value": "done",
                        "style": "primary"},
                    {"id": "2", "name": "drop", "type": "button", "text": "Drop", "value": "drop",
                        "style": "danger", "confirm": {"title": "Drop the reminder?",
                            "text": "It does not come back.", "ok_text": "Drop",
                            "dismiss_text": "Keep"}},
                    {"id": "3", "name": "snooze", "type": "select", "text": "Snooze",
                        "options": [{"text": "1 hour", "value": "1"},
                            {"text": "Tomorrow", "value": "24"}]},
                    {"id": "4", "name": "project", "type": "select", "text": "Project",
                        "data_source": "external", "min_query_length": 0},
                ]}),
            ),
        ),
        (
            "*Broken app*: every use of it fails",
            vec![
                button("Try it", json!({"value": "fail"})),
                control(
                    "static_select",
                    "Level",
                    json!({"options": opts(&["Low", "High"])}),
                ),
                control("external_select", "Search", json!({"min_query_length": 0})),
            ],
            None,
        ),
        (
            "*Silent app*: Slack gets no answer, or a yes and nothing more",
            vec![
                button("No answer", json!({"value": "none"})),
                button("No edit", json!({"value": "quiet"})),
            ],
            None,
        ),
        // Last, so the block ids above stay.
        (
            "*Meeting rooms*",
            vec![button(
                "Book a room",
                json!({"value": super::dialogs::FORM}),
            )],
            None,
        ),
    ]
}

/// The blocks whose uses fail, and are never answered.
const BROKEN: &str = "controls-8";
const SILENT: &str = "controls-9";

/// The messages, oldest first, from Slack's own JSON.
fn app_messages(end: i64) -> Vec<MessageRecord> {
    let families = families();
    let count = families.len() as i64;
    let sent = families.into_iter().enumerate().map(|(i, (text, controls, attachment))| {
        let mut m = json!({
            "ts": format!("{}.000100", end - (count - i as i64) * 420),
            "user": BOT, "text": text, "bot_id": APPS_BOT, "app_id": "ADEMO16",
        });
        match attachment {
            Some(a) => m["attachments"] = json!([a]),
            None => {
                m["blocks"] = json!([
                    {"type": "section", "block_id": "text", "text": mrkdwn(text)},
                    {"type": "actions", "block_id": format!("controls-{i}"), "elements": controls},
                ]);
            }
        }
        serde_json::from_value(m).expect("a demo app message reads as a message")
    });
    let mut out = crate::sync::records(APPS, sent.collect());
    for m in &mut out {
        m.author_name = None;
    }
    out
}

/// Adds #app-controls to the main demo.
pub(crate) fn extend(data: &mut Data) {
    let end = Utc
        .with_ymd_and_hms(2026, 12, 14, 16, 30, 0)
        .unwrap()
        .timestamp()
        - 1200 * 60;
    let mut c = conv(APPS, "app-controls", ConversationKind::Channel);
    c.is_private = false;
    // The cards with pictures are older than the controls, which stay at the end.
    let count = families().len() as i64;
    let cards = end - (count + 1) * 420;
    // The tables are older than the five cards.
    let mut top = super::tables::messages(cards - 5 * 420);
    top.extend(super::cards::messages(cards));
    top.extend(app_messages(end));
    place(&mut c, &top, &[], 0, MAIN.self_id());
    data.messages.extend(top);
    data.convs.push(c);
}

fn refused(code: &str) -> Error {
    Error::Slack { code: code.into() }
}

fn read(v: &str) -> Value {
    serde_json::from_str(v).unwrap_or_default()
}

/// The options of `names` that hold `query`.
fn suggest(names: &[&str], query: &str) -> Vec<OptionGroup> {
    let q = query.trim().to_lowercase();
    let hits: Vec<Value> = names
        .iter()
        .filter(|n| n.to_lowercase().contains(&q))
        .map(|n| opt(n))
        .collect();
    let menu = control("static_select", "found", json!({"options": hits}));
    match Element::from_value(&menu, None) {
        Element::Select(s) if !hits.is_empty() => s.groups,
        _ => Vec::new(),
    }
}

/// Puts the choices of `state` (`state.values`) into the elements of `blocks`, as an app that
/// draws its message again does.
fn keep_choices(blocks: &mut [BlockRecord], state: &Value) {
    let elements = blocks.iter_mut().flat_map(|b| match b {
        BlockRecord::Actions { elements } => elements.as_mut_slice(),
        BlockRecord::Section { accessory, .. } => accessory.as_mut_slice(),
        _ => &mut [],
    });
    for e in elements {
        let info = match e {
            ElementRecord::Select(s) => &mut s.info,
            ElementRecord::Picker(p) => &mut p.info,
            ElementRecord::Choices(c) => &mut c.info,
            _ => continue,
        };
        let (Some(block), Some(action), Some(raw)) =
            (&info.block_id, &info.action_id, &mut info.raw)
        else {
            continue;
        };
        let Some(now) = state["values"][block][action].as_object() else {
            continue;
        };
        let mut element = read(&raw.0);
        let Some(fields) = element.as_object_mut() else {
            continue;
        };
        for (key, value) in now.iter().filter(|(k, _)| k.starts_with("selected")) {
            let key = key.replacen("selected", "initial", 1);
            if value.is_null() || value.as_array().is_some_and(Vec::is_empty) {
                fields.remove(&key);
            } else {
                fields.insert(key, value.clone());
            }
        }
        raw.0 = element.to_string();
    }
}

impl DemoSource {
    /// `blocks.actions` of a message in the demo's store, or of a dialog.
    pub(super) async fn app_used(&self, a: &BlockAction) -> slack_api::Result<()> {
        let (channel, ts) = match &a.container {
            Container::Message { channel, ts, .. } | Container::Attachment { channel, ts, .. } => {
                (channel, ts)
            }
            // A dialog's control: the app has heard it, and leaves the dialog as it is.
            Container::View { .. } => return Ok(()),
        };
        let action = read(&a.action.0);
        match (action["block_id"].as_str(), action["value"].as_str()) {
            (Some(BROKEN), _) => return Err(refused("post_error")),
            (Some(SILENT), Some("quiet")) => return Ok(()),
            (Some(SILENT), _) => {
                tokio::time::sleep(GIVES_UP).await;
                return Err(Error::Stalled);
            }
            _ => {}
        }
        let said = self.said(&action);
        let state = read(&a.state.0);
        self.app_says(channel, ts, said, &state)
    }

    /// Edits the message to keep the choices of `state` and to say `said` under it.
    pub(super) fn app_says(
        &self,
        channel: &str,
        ts: &str,
        said: String,
        state: &Value,
    ) -> slack_api::Result<()> {
        self.app_edits(channel, ts, |m| {
            keep_choices(&mut m.blocks, state);
            // The line of the use before goes.
            m.blocks
                .pop_if(|b| matches!(b, BlockRecord::Context { .. }));
            m.blocks.push(BlockRecord::Context {
                elements: vec![slack_store::ContextElementRecord::Text(BlockTextRecord {
                    text: said,
                    mrkdwn: true,
                    emoji: true,
                })],
            });
        })
    }

    /// `chat.attachmentAction`.
    pub(super) async fn legacy_app_used(&self, a: &AttachmentAction) -> slack_api::Result<()> {
        let payload = read(&a.payload.0);
        let (Some(channel), Some(ts)) = (
            payload["channel_id"].as_str(),
            payload["message_ts"].as_str(),
        ) else {
            return Err(refused("invalid_arguments"));
        };
        let action = &payload["actions"][0];
        let chosen = action["selected_options"][0]["value"].as_str();
        self.app_edits(channel, ts, |m| {
            let Some(at) = m.attachments.first_mut() else {
                return;
            };
            let label = chosen.map(|v| legacy_label(&at.blocks, v));
            at.footer = Some(match label {
                Some(label) => format!("You chose {label}"),
                None => format!("You pressed {}", action["text"].as_str().unwrap_or("it")),
            });
        })
    }

    /// Edits the app's message in the store, and tells the client a moment later.
    fn app_edits(
        &self,
        channel: &str,
        ts: &str,
        f: impl FnOnce(&mut MessageRecord),
    ) -> slack_api::Result<()> {
        let mut edited = None;
        self.change(channel, ts, |m| {
            f(m);
            // Read again as Slack would send it, so a changed element shows its new choice.
            let message = api_message(m.clone());
            if let Some(new) = crate::sync::records(channel, vec![message.clone()]).pop() {
                m.blocks = new.blocks;
            }
            edited = Some(message);
        })?;
        let tx = self.sim.lock().unwrap().tx.clone();
        if let (Some(message), Some(tx)) = (edited, tx) {
            let channel = channel.to_string();
            tokio::spawn(async move {
                tokio::time::sleep(THINKS).await;
                let _ = tx.send(GatewayEvent::Event(Event::MessageChanged {
                    channel,
                    message,
                }));
            });
        }
        Ok(())
    }

    /// What was chosen, in words.
    fn said(&self, action: &Value) -> String {
        let label = |o: &Value| Some(format!("*{}*", o["text"]["text"].as_str()?));
        if action["type"] == "button" {
            return format!("You pressed {}", label(action).unwrap_or_default());
        }
        let name = |id: &Value| -> Option<String> {
            let id = id.as_str()?;
            if id.starts_with('U') {
                return Some(format!("<@{id}>"));
            }
            let c = self.convs().ok()?.into_iter().find(|c| c.id == id);
            Some(match c {
                Some(c) if c.kind == ConversationKind::Im => format!("<@{}>", c.dm_peer?),
                Some(c) if c.kind == ConversationKind::Mpim => {
                    let people = c.mpim_members.iter().map(|u| format!("<@{u}>"));
                    people.collect::<Vec<_>>().join(" ")
                }
                Some(c) => format!("*#{}*", c.name),
                None => "*a channel you are not in*".into(),
            })
        };
        let word = |v: &Value| -> Option<String> {
            let text = v.as_str();
            let date = text.and_then(|t| NaiveDate::parse_from_str(t, "%Y-%m-%d").ok());
            let at = text.and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok());
            label(v)
                .or_else(|| Some(format!("*{}*", time::date_text(date?, self.tz))))
                .or_else(|| Some(format!("*{}*", time::time_text(at?, Default::default()))))
                .or_else(|| {
                    Some(format!(
                        "*{}*",
                        time::date_time_text(v.as_i64()?, self.tz, Default::default())
                    ))
                })
                .or_else(|| name(v))
        };
        let chosen = action.as_object().into_iter().flatten();
        let chosen: Vec<String> = chosen
            .filter(|(k, _)| k.starts_with("selected"))
            .flat_map(|(_, v)| match v {
                Value::Array(list) => list.iter().filter_map(word).collect::<Vec<_>>(),
                v => word(v).into_iter().collect(),
            })
            .collect();
        if chosen.is_empty() {
            "You took your choice away".into()
        } else {
            format!("You chose {}", chosen.join(", "))
        }
    }

    pub(super) async fn app_suggests(
        &self,
        s: &BlockSuggestions,
    ) -> slack_api::Result<Vec<OptionGroup>> {
        tokio::time::sleep(THINKS).await;
        match s.action_id.as_str() {
            _ if s.block_id == BROKEN => Err(refused("post_error")),
            "City" => Ok(suggest(&PLACES, &s.query.0)),
            _ => Ok(suggest(&PROJECTS, &s.query.0)),
        }
    }

    pub(super) async fn legacy_app_suggests(
        &self,
        s: &AttachmentSuggestions,
    ) -> slack_api::Result<Vec<OptionGroup>> {
        tokio::time::sleep(THINKS).await;
        let payload = read(&s.payload.0);
        let query = payload["value"].as_str().unwrap_or_default();
        Ok(suggest(&PROJECTS, query))
    }
}

/// What the option with `value` in one of the menus is called.
fn legacy_label(blocks: &[BlockRecord], value: &str) -> String {
    let wanted = Some(ElementValue(value.into()));
    let own = blocks
        .iter()
        .flat_map(|b| match b {
            BlockRecord::Actions { elements } => elements.as_slice(),
            _ => &[],
        })
        .filter_map(|e| match e {
            ElementRecord::Select(s) => Some(&s.groups),
            _ => None,
        })
        .flatten()
        .flat_map(|g| &g.options)
        .find(|o| o.value == wanted)
        .map(|o| o.text.text.clone());
    let project = || PROJECTS.iter().find(|p| p.to_lowercase() == value);
    own.or_else(|| project().map(|p| p.to_string()))
        .unwrap_or_else(|| value.to_string())
}
