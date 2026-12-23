//! The dialogs of an invented app that books rooms (#103), one per state to look at. Opening one
//! of [`IDS`] as a conversation (`RUSTY_SLACK_DEMO_OPEN=<id>`) opens it, through the same call,
//! token and events as a press.

use super::*;
use crate::dialogs::view_data::Phase;
use crate::sync::dialogs::{send, submit};
use serde_json::{Value, json};
use slack_api::{
    AppRef, BlockAction, Bot, Container, ElementValue, Error, SubmitReply, View, ViewOpened,
    ViewSubmit,
};

const FORM: &str = "dialog-form";
const ERRORS: &str = "dialog-errors";
const SUBMITTING: &str = "dialog-submitting";
const LOADING: &str = "dialog-loading";
const FAILED: &str = "dialog-failed";
const IDS: [&str; 5] = [FORM, ERRORS, SUBMITTING, LOADING, FAILED];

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

fn field(block: &str, label: &str, optional: bool, mut element: Value) -> Value {
    element["action_id"] = json!(block);
    json!({"type": "input", "block_id": block, "label": plain(label), "optional": optional,
        "element": element})
}

/// The form of dialog `id`, filled in to be sent at once. [`FORM`] has a free room.
fn view(id: &str) -> Option<View> {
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
    View::from_value(&json!({
        "id": id, "type": "modal", "app_id": "ADEMO17", "bot_id": BOOKER,
        "title": plain("Book a room"), "submit": plain("Book"), "close": plain("Cancel"),
        "blocks": [
            field("title", "Title", false, title),
            notes,
            field("room", "Room", false, room),
            field("day", "Day", false,
                json!({"type": "datepicker", "initial_date": "2026-12-18"})),
            field("extras", "Extras", true, json!({"type": "checkboxes", "options": extras,
                    "initial_options": [opt("Projector"), opt("Coffee")]})),
        ],
    }))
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
        if a.app.bot_id != BOOKER || !IDS.contains(&id) {
            return None;
        }
        let view = view(id)?;
        Some(Event::ViewOpened(Box::new(ViewOpened {
            view_id: id.into(),
            root_id: None,
            previous_id: None,
            client_token: Some(a.client_token.clone()),
            timeout: None,
            view_type: Some("modal".into()),
            title: view.title.clone(),
            submit: view.submit.clone(),
            close: view.close.clone(),
            app_id: view.app_id.clone(),
            app_team_id: None,
            channel: None,
            view: (id != LOADING).then_some(view),
        })))
    }

    pub(super) async fn dialog_submitted(&self, s: &ViewSubmit) -> slack_api::Result<SubmitReply> {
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
        Ok(SubmitReply::Close)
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
        let client_token = ctx.model.lock().unwrap().uses.token();
        let call = BlockAction {
            app: AppRef {
                bot_id: BOOKER.into(),
                app_id: None,
                team_id: MAIN.team_id.into(),
                function_execution_id: None,
            },
            container: Container::Message {
                channel: super::apps::APPS.into(),
                ts: "1.0".into(),
                ephemeral: false,
            },
            action: ElementValue(json!({"type": "button", "value": id}).to_string()),
            state: ElementValue(r#"{"values":{}}"#.into()),
            client_token,
        };
        if send(&ctx, &call).await.is_err() {
            return;
        }
        let shown = |busy: bool| {
            let m = ctx.model.lock().unwrap();
            let d = m.dialog_view.as_ref()?;
            (busy || d.phase != Phase::Submitting).then_some(d.key)
        };
        let Some(key) = until(|| shown(true)).await else {
            return;
        };
        if [ERRORS, SUBMITTING, FAILED].contains(&id.as_str()) {
            submit(&ctx, key);
        }
        if id != SUBMITTING {
            until(|| shown(false)).await;
        }
    });
    true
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
