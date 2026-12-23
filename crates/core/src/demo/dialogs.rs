//! The dialogs of an invented app that books rooms (#103), one per state to look at. Opening one
//! of [`IDS`] as a conversation (`RUSTY_SLACK_DEMO_OPEN=<id>`) opens it, through the same call,
//! token and events as a press. "Book a room" in #app-controls opens `dialog-form`.
//!
//! - `dialog-form`: filled in, its submit succeeds.
//! - `dialog-errors`: the app refused the room.
//! - `dialog-submitting`: the app never answers the submit.
//! - `dialog-loading`: its content never comes.
//! - `dialog-failed`: the submit failed.
//! - `dialog-long`: scrolls, with long labels and option texts.
//! - `dialog-message`: a message only, nothing to submit.
//! - `dialog-controls`: every family of controls. Its "Add a guest" opens `dialog-second`.
//! - `dialog-second`: on top of another dialog.
//! - `dialog-no-load`: its content could not be fetched.

use super::apps::{APPS, APPS_BOT};
use super::*;
use crate::dialogs::view_data::Phase;
use crate::interact::time;
use crate::sync::dialogs::{send, submit};
use chrono::NaiveDate;
use serde_json::{Value, json};
use slack_api::{
    AppRef, BlockAction, Bot, Container, ElementValue, Error, SubmitReply, View, ViewOpened,
    ViewSubmit,
};

pub(super) const FORM: &str = "dialog-form";
const ERRORS: &str = "dialog-errors";
const SUBMITTING: &str = "dialog-submitting";
const LOADING: &str = "dialog-loading";
const FAILED: &str = "dialog-failed";
const LONG: &str = "dialog-long";
const MESSAGE: &str = "dialog-message";
const CONTROLS: &str = "dialog-controls";
const SECOND: &str = "dialog-second";
const NO_LOAD: &str = "dialog-no-load";
const IDS: [&str; 10] = [
    FORM, ERRORS, SUBMITTING, LOADING, FAILED, LONG, MESSAGE, CONTROLS, SECOND, NO_LOAD,
];

const BOOKER: &str = "BDEMO17";
/// How long the app takes to answer a submit.
const THINKS: Duration = Duration::from_millis(600);
/// The app says this room is taken.
const TAKEN: &str = "Harbour";
const ROOMS: [&str; 3] = [TAKEN, "Lighthouse", "Orchard"];

fn plain(t: &str) -> Value {
    json!({"type": "plain_text", "text": t, "emoji": true})
}

fn opt(t: &str) -> Value {
    json!({"text": plain(t), "value": t.to_lowercase()})
}

/// The view of every submit that reached the demo.
#[cfg(feature = "test-support")]
static SUBMITS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// How many submits of dialog `view` reached the demo.
#[cfg(feature = "test-support")]
pub fn submits(view: &str) -> usize {
    SUBMITS
        .lock()
        .unwrap()
        .iter()
        .filter(|v| *v == view)
        .count()
}

/// What the demo keeps of its dialogs.
#[derive(Default)]
pub(super) struct DemoDialogs {
    /// The view a button of a message opened, and that message.
    pressed: Mutex<Option<(String, String, String)>>,
}

fn section(block: &str, text: &str) -> Value {
    json!({"type": "section", "block_id": block, "text": {"type": "mrkdwn", "text": text}})
}

fn button(action: &str, label: &str) -> Value {
    json!({"type": "button", "action_id": action, "text": plain(label), "value": action})
}

fn field(block: &str, label: &str, optional: bool, mut element: Value) -> Value {
    element["action_id"] = json!(block);
    json!({"type": "input", "block_id": block, "label": plain(label), "optional": optional,
        "element": element})
}

/// The view of dialog `id`. [`NO_LOAD`] and [`LOADING`] never get theirs.
fn view(id: &str) -> Option<View> {
    let (title, submit, blocks) = match id {
        LONG => ("Plan the offsite", Some("Send"), long()),
        MESSAGE => ("Room rules", None, rules()),
        CONTROLS => ("Room settings", Some("Save"), families()),
        SECOND => ("Add a guest", Some("Add"), guest()),
        _ => ("Book a room", Some("Book"), booking(id)),
    };
    let mut view = json!({
        "id": id, "type": "modal", "app_id": "ADEMO17", "bot_id": BOOKER,
        "title": plain(title), "blocks": blocks,
    });
    if let Some(submit) = submit {
        view["submit"] = plain(submit);
        view["close"] = plain("Cancel");
    }
    View::from_value(&view)
}

/// The booking form, filled in to be sent at once. [`FORM`] has a free room.
fn booking(id: &str) -> Vec<Value> {
    let title = json!({"type": "plain_text_input", "max_length": 80,
        "initial_value": "Quarterly planning", "placeholder": plain("What is it for?")});
    let taken = if id == FORM { ROOMS[1] } else { TAKEN };
    let room = json!({"type": "static_select", "placeholder": plain("Choose a room"),
        "initial_option": opt(taken), "options": ROOMS.map(opt)});
    let mut notes = field(
        "notes",
        "Notes",
        true,
        json!({"type": "plain_text_input", "multiline": true, "initial_value":
            "Bring last quarter's numbers.\nWe start with the roadmap, then staffing."}),
    );
    notes["hint"] = plain("Everyone invited can read these.");
    let extras = ["Projector", "Whiteboard", "Coffee"].map(opt);
    vec![
        field("title", "Title", false, title),
        notes,
        field("room", "Room", false, room),
        field(
            "day",
            "Day",
            false,
            json!({"type": "datepicker", "initial_date": "2026-12-18"}),
        ),
        field(
            "extras",
            "Extras",
            true,
            json!({"type": "checkboxes", "options": extras,
                "initial_options": [opt("Projector"), opt("Coffee")]}),
        ),
    ]
}

/// More than fits a window, with labels and options too long for a line.
fn long() -> Vec<Value> {
    let lunch = [
        "Sandwiches and soup from the place around the corner, delivered to the room at noon",
        "A walk to the market hall, where everyone picks their own and pays at one counter",
        "Nothing, we are done before lunch",
    ]
    .map(opt);
    let mut blocks = vec![section(
        "about",
        "Tell us what the day needs. *Everything* can still be changed until a week before.",
    )];
    blocks.push(field(
        "lunch",
        "What should happen about lunch for the people who stay for the afternoon session?",
        false,
        json!({"type": "static_select", "options": lunch, "initial_option": lunch[0]}),
    ));
    blocks.push(field(
        "travel",
        "How do you get there?",
        true,
        json!({"type": "radio_buttons", "options": lunch}),
    ));
    let questions = [
        "Goal of the day",
        "Topics for the morning",
        "Topics for the afternoon",
        "What went well last time",
        "What should be different",
        "Anything else",
    ];
    blocks.extend(questions.iter().enumerate().map(|(i, q)| {
        let input = json!({"type": "plain_text_input", "multiline": true});
        field(&format!("question-{i}"), q, true, input)
    }));
    blocks
}

fn rules() -> Vec<Value> {
    vec![
        section(
            "rules",
            "*Leave the room as you found it.*\nChairs back, board wiped, cups out.",
        ),
        section(
            "late",
            "A room nobody enters within 15 minutes is free again.",
        ),
    ]
}

/// One control of every family, in fields and outside them.
fn families() -> Vec<Value> {
    let rooms = || ROOMS.map(opt);
    let pick = |kind: &str| json!({"type": kind, "placeholder": plain("Choose")});
    let own =
        |kind: &str| json!({"type": kind, "placeholder": plain("Choose"), "options": rooms()});
    let searched = |kind: &str| json!({"type": kind, "min_query_length": 0});
    let radios =
        || json!({"type": "radio_buttons", "options": rooms(), "initial_option": opt(ROOMS[0])});
    let mut backup = own("static_select");
    backup["initial_option"] = opt(ROOMS[2]);
    let grouped = json!({"type": "static_select", "option_groups": [
        {"label": plain("Ground floor"), "options": [opt(ROOMS[0])]},
        {"label": plain("Upstairs"), "options": [opt(ROOMS[1]), opt(ROOMS[2])]},
    ]});
    let mut told = field("told", "Told at once", false, radios());
    told["dispatch_action"] = json!(true);
    let mut accessory = section("more", "Other things to do with this room");
    accessory["accessory"] = json!({"type": "overflow", "action_id": "overflow",
        "options": [opt("Report a problem"), opt("Hide the room")]});
    let mut check = button("check", "Check the room");
    check["confirm"] = json!({"title": plain("Check it now?"),
        "text": {"type": "mrkdwn", "text": "The caretaker gets *a message*."},
        "confirm": plain("Check"), "deny": plain("Cancel")});
    let mut plan = button("plan", "Floor plan");
    plan["url"] = json!("https://rooms.example.com/plan");
    let mut blocks = vec![
        accessory,
        json!({"type": "actions", "block_id": "buttons", "elements": [
            check, plan, button(SECOND, "Add a guest")]}),
        told,
        field("kept", "Told on submit", false, radios()),
        field("backup", "Backup room", true, backup),
        field(
            "remind",
            "Reminder day",
            true,
            json!({"type": "datepicker", "initial_date": "2026-12-17"}),
        ),
    ];
    let rest = [
        ("Floor", grouped),
        ("Project", searched("external_select")),
        ("Host", pick("users_select")),
        ("Channel", pick("channels_select")),
        ("Conversation", pick("conversations_select")),
        ("Equipment", own("multi_static_select")),
        ("Projects", searched("multi_external_select")),
        ("Attendees", pick("multi_users_select")),
        ("Announce in", pick("multi_channels_select")),
        ("Tell", pick("multi_conversations_select")),
        ("Starts", json!({"type": "timepicker"})),
        ("Doors open", json!({"type": "datetimepicker"})),
        (
            "Needs",
            json!({"type": "checkboxes", "options": [opt("Projector"), opt("Coffee")]}),
        ),
        (
            "Seats",
            json!({"type": "number_input", "is_decimal_allowed": false}),
        ),
        ("Contact", json!({"type": "email_text_input"})),
        ("Agenda link", json!({"type": "url_text_input"})),
    ];
    blocks.extend(rest.into_iter().map(|(label, element)| {
        field(
            &label.to_lowercase().replace(' ', "-"),
            label,
            true,
            element,
        )
    }));
    blocks
}

fn guest() -> Vec<Value> {
    let name = json!({"type": "plain_text_input", "placeholder": plain("Full name")});
    vec![field("guest", "Name", false, name)]
}

/// `views.get`: only the dialogs without a view ask.
pub(super) async fn view_get(id: &str) -> slack_api::Result<View> {
    if id == NO_LOAD {
        return Err(Error::Slack {
            code: "not_found".into(),
        });
    }
    std::future::pending().await
}

pub(super) fn booker(bot: &str) -> Option<Bot> {
    (bot == BOOKER).then(|| Bot {
        name: Some("Room Booker".into()),
        app_id: Some("ADEMO17".into()),
        image: Some("demo:avatar-12".into()),
    })
}

impl DemoSource {
    /// The `view_opened` for the call that asks for a dialog. `None` for another call.
    pub(super) fn dialog_asked(&self, a: &BlockAction) -> Option<Event> {
        let action: Value = serde_json::from_str(&a.action.0).ok()?;
        let id = action["value"].as_str()?;
        if ![BOOKER, APPS_BOT].contains(&a.app.bot_id.as_str()) || !IDS.contains(&id) {
            return None;
        }
        let previous_id = match &a.container {
            Container::View { view_id } => Some(view_id.clone()),
            Container::Message { channel, ts, .. } if a.app.bot_id == APPS_BOT => {
                let pressed = (id.into(), channel.clone(), ts.clone());
                *self.dialogs.pressed.lock().unwrap() = Some(pressed);
                None
            }
            _ => None,
        };
        // What the event alone says of a view still to be fetched.
        let announced = view(match id {
            LOADING | NO_LOAD => FORM,
            id => id,
        })?;
        Some(Event::ViewOpened(Box::new(ViewOpened {
            view_id: id.into(),
            root_id: None,
            previous_id,
            client_token: Some(a.client_token.clone()),
            timeout: None,
            view_type: Some("modal".into()),
            title: announced.title.clone(),
            submit: announced.submit.clone(),
            close: announced.close.clone(),
            app_id: announced.app_id.clone(),
            app_team_id: None,
            channel: None,
            view: (![LOADING, NO_LOAD].contains(&id)).then_some(announced),
        })))
    }

    pub(super) async fn dialog_submitted(&self, s: &ViewSubmit) -> slack_api::Result<SubmitReply> {
        #[cfg(feature = "test-support")]
        SUBMITS.lock().unwrap().push(s.view_id.clone());
        if s.view_id == SUBMITTING {
            std::future::pending::<()>().await;
        }
        tokio::time::sleep(THINKS).await;
        if s.view_id == FAILED {
            return Err(Error::Slack {
                code: "post_error".into(),
            });
        }
        let state: Value = serde_json::from_str(&s.state.0).unwrap_or_default();
        let room = &state["values"]["room"]["room"]["selected_option"]["value"];
        if *room == TAKEN.to_lowercase() {
            let text = format!("{TAKEN} is taken that day. Try another room.");
            return Ok(SubmitReply::Errors([("room".into(), text)].into()));
        }
        self.says_what_was_sent(&s.view_id, &state);
        Ok(SubmitReply::Close)
    }

    /// The message whose button opened `view_id` says what was sent.
    fn says_what_was_sent(&self, view_id: &str, state: &Value) {
        let pressed = self.dialogs.pressed.lock().unwrap();
        let Some((_, channel, ts)) = pressed.as_ref().filter(|(view, ..)| view == view_id) else {
            return;
        };
        let values = &state["values"];
        let room = values["room"]["room"]["selected_option"]["text"]["text"].as_str();
        let day = values["day"]["day"]["selected_date"]
            .as_str()
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let title = values["title"]["title"]["value"].as_str();
        let (Some(room), Some(day), Some(title)) = (room, day, title) else {
            return;
        };
        let day = time::date_text(day, self.tz);
        let said = format!("Booked *{room}* on *{day}*: {title}");
        // A message that is gone has nothing to say it on.
        let _ = self.app_says(channel, ts, said, &Value::Null);
    }
}

/// Opens demo dialog `id` in the state its name says; false for any other id or source.
pub(crate) fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) -> bool {
    if !ctx.source.demo_dialogs() || !IDS.contains(&id) {
        return false;
    }
    let (c, id) = (ctx.clone(), id.to_string());
    ctx.spawn_pending(async move {
        let ctx = c;
        let message = Container::Message {
            channel: APPS.into(),
            ts: "1.0".into(),
            ephemeral: false,
        };
        // The second dialog is opened from the form.
        let first = if id == SECOND { FORM } else { &id };
        if !press(&ctx, message, first).await {
            return;
        }
        let shown = |busy: bool| {
            let m = ctx.model.lock().unwrap();
            let d = m.dialog_view.as_ref()?;
            let waits =
                d.phase == Phase::Submitting || (id == NO_LOAD && d.phase == Phase::Loading);
            (busy || !waits).then_some(d.key)
        };
        let Some(key) = until(|| shown(true)).await else {
            return;
        };
        if id == SECOND {
            let form = Container::View {
                view_id: FORM.into(),
            };
            if press(&ctx, form, SECOND).await {
                until(|| shown(true).filter(|top| *top != key)).await;
            }
            return;
        }
        if [ERRORS, SUBMITTING, FAILED].contains(&id.as_str()) {
            submit(&ctx, key);
        }
        if id != SUBMITTING {
            until(|| shown(false)).await;
        }
    });
    true
}

/// Presses the button that asks for dialog `id`, in `container`.
async fn press<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    container: Container,
    id: &str,
) -> bool {
    let client_token = ctx.model.lock().unwrap().uses.token();
    let call = BlockAction {
        app: AppRef {
            bot_id: BOOKER.into(),
            app_id: None,
            team_id: MAIN.team_id.into(),
            function_execution_id: None,
        },
        container,
        action: ElementValue(json!({"type": "button", "value": id}).to_string()),
        state: ElementValue(r#"{"values":{}}"#.into()),
        client_token,
    };
    send(ctx, &call).await.is_ok()
}

/// What `f` gives, tried for a few seconds.
async fn until<T>(f: impl Fn() -> Option<T>) -> Option<T> {
    for _ in 0..200 {
        if let Some(t) = f() {
            return Some(t);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    None
}
