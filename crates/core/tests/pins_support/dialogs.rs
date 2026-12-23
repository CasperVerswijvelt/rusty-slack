//! The fake's `views.*` calls, and dialogs to open.

use super::*;
use serde_json::{Value, json};
use slack_api::{
    BlockText, ClientToken, DispatchOn, Element, ElementValue, InputBlock, InputElement, TextInput,
    TextInputKind, ViewBlock, ViewOpened, ViewUpdated,
};
use slack_core::interact::{ControlId, ControlKey, Place};
use std::collections::VecDeque;
use tokio::sync::oneshot;

/// A `views.get` or `views.submit` waits for each answer in turn; without one it fails.
type Answers<T> = Mutex<VecDeque<oneshot::Receiver<slack_api::Result<T>>>>;

#[derive(Default)]
pub struct Views {
    pub fetched: Mutex<Vec<String>>,
    pub submitted: Mutex<Vec<ViewSubmit>>,
    pub closed: Mutex<Vec<ViewClose>>,
    gets: Answers<View>,
    submits: Answers<SubmitReply>,
}

async fn next<T>(answers: &Answers<T>) -> slack_api::Result<T> {
    let answer = answers.lock().unwrap().pop_front();
    match answer {
        Some(a) => a.await.unwrap(),
        None => Err(refused()),
    }
}

fn coming<T>(answers: &Answers<T>) -> oneshot::Sender<slack_api::Result<T>> {
    let (tx, rx) = oneshot::channel();
    answers.lock().unwrap().push_back(rx);
    tx
}

impl Views {
    pub fn coming_get(&self) -> oneshot::Sender<slack_api::Result<View>> {
        coming(&self.gets)
    }

    pub fn coming_submit(&self) -> oneshot::Sender<slack_api::Result<SubmitReply>> {
        coming(&self.submits)
    }

    pub(super) async fn get(&self, id: &str) -> slack_api::Result<View> {
        self.fetched.lock().unwrap().push(id.into());
        next(&self.gets).await
    }

    pub(super) async fn submit(&self, s: &ViewSubmit) -> slack_api::Result<SubmitReply> {
        self.submitted.lock().unwrap().push(s.clone());
        next(&self.submits).await
    }
}

/// A required line of text in block `block`, its action is `a`; `on` when it goes to the app.
pub fn line(block: &str, on: Option<DispatchOn>) -> InputBlock {
    let element = InputElement::Text(TextInput {
        action_id: "a".into(),
        kind: TextInputKind::Plain {
            multiline: false,
            min_length: None,
            max_length: None,
        },
        placeholder: None,
        initial: None,
        dispatch_on: on.unwrap_or(DispatchOn {
            enter: true,
            character: false,
        }),
    });
    InputBlock {
        dispatch_action: on.is_some(),
        ..field(block, element)
    }
}

fn field(block: &str, element: InputElement) -> InputBlock {
    InputBlock {
        block_id: block.into(),
        label: block.into(),
        hint: None,
        optional: false,
        dispatch_action: false,
        element,
    }
}

fn element(kind: &str) -> Value {
    let text = json!({"type": "plain_text", "text": kind});
    json!({"type": kind, "action_id": "a", "text": text, "min_query_length": 1})
}

/// A required control of `kind` in block `block`, its action is `a`.
pub fn control(block: &str, kind: &str) -> InputBlock {
    let e = Element::from_value(&element(kind), Some(block.into()));
    field(block, InputElement::Control(e))
}

/// A lone control of `kind` in block `block`, outside a field.
pub fn lone(block: &str, kind: &str) -> ViewBlock {
    let block = json!({"type": "actions", "block_id": block, "elements": [element(kind)]});
    let m: Message = serde_json::from_value(json!({"ts": "1.1", "blocks": [block]})).unwrap();
    ViewBlock::Block(m.blocks.unwrap().remove(0))
}

pub fn dialog(id: &str, blocks: Vec<ViewBlock>) -> View {
    View {
        id: id.into(),
        root_id: None,
        previous_id: None,
        app_id: Some("A1".into()),
        bot_id: Some("B1".into()),
        app_team_id: None,
        title: Some(BlockText::from("Order lunch")),
        submit: None,
        close: None,
        clear_on_close: false,
        notify_on_close: true,
        submit_disabled: false,
        blocks,
    }
}

/// `view_opened` for the call that carried `token`.
pub fn opened(token: &ClientToken, view: View) -> ViewOpened {
    ViewOpened {
        view_id: view.id.clone(),
        root_id: None,
        previous_id: view.previous_id.clone(),
        client_token: Some(token.clone()),
        timeout: Some(Duration::from_secs(10)),
        view_type: Some("modal".into()),
        title: view.title.clone(),
        submit: None,
        close: None,
        app_id: None,
        app_team_id: None,
        channel: None,
        view: Some(view),
    }
}

pub fn updated(view: View) -> Event {
    Event::ViewUpdated(Box::new(ViewUpdated {
        view_id: view.id.clone(),
        app_id: None,
        app_team_id: None,
        view: Some(view),
    }))
}

/// The control or text field of block `block` in dialog `view`.
pub fn in_dialog(view: &str, block: &str) -> ControlId {
    ControlId {
        place: Place::View(view.into()),
        attachment: None,
        key: ControlKey::Block {
            block: block.into(),
            action: "a".into(),
        },
    }
}

/// `values` of a sent state, in block `block`.
pub fn state_of(state: &ElementValue, block: &str) -> Value {
    let v: Value = serde_json::from_str(&state.0).unwrap();
    v["values"][block]["a"].clone()
}
