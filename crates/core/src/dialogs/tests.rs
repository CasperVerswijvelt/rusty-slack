//! Dialogs from their events to what they send and draw.

mod form;
mod opening;

use super::stack::{Change, Dialogs, Refused, Submission};
use super::tokens::Tokens;
use super::view_data::{DialogRow, DialogView, InputField, InputRow, Phase};
use crate::interact::{Choice, ControlId, ControlKey, OptionKey, Place};
use crate::mrkdwn::{NameLookup, Span};
use chrono_tz::Tz;
use serde_json::{Value, json};
use slack_api::{
    BlockText, ClientToken, DispatchOn, Element, InputBlock, InputElement, Message, SubmitReply,
    TextInput, TextInputKind, View, ViewBlock, ViewOpened, ViewUpdated,
};

struct Nobody;
impl NameLookup for Nobody {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

fn token(t: &str) -> ClientToken {
    ClientToken(t.into())
}

fn plain(t: &str) -> Value {
    json!({"type": "plain_text", "text": t})
}

fn options(values: &[&str]) -> Value {
    let one = |v: &&str| json!({"text": plain(&v.to_uppercase()), "value": v});
    values.iter().map(one).collect()
}

fn content(block: Value) -> ViewBlock {
    let m: Message = serde_json::from_value(json!({"ts": "1.1", "blocks": [block]})).unwrap();
    ViewBlock::Block(m.blocks.unwrap().remove(0))
}

/// A required field in block `block`; its action is `a`.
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

fn typed(block: &str, kind: TextInputKind, initial: Option<&str>) -> InputBlock {
    let input = TextInput {
        action_id: "a".into(),
        kind,
        placeholder: None,
        initial: initial.map(|t| slack_api::ElementValue(t.into())),
        dispatch_on: DispatchOn {
            enter: true,
            character: false,
        },
    };
    field(block, InputElement::Text(input))
}

const LINE: TextInputKind = TextInputKind::Plain {
    multiline: false,
    min_length: None,
    max_length: None,
};

fn chosen(block: &str, kind: &str, extra: Value) -> InputBlock {
    let mut v = json!({"type": kind, "action_id": "a"});
    v.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let e = Element::from_value(&v, Some(block.into()));
    assert!(!matches!(e, Element::Unsupported { .. }), "{v}");
    field(block, InputElement::Control(e))
}

fn optional(mut i: InputBlock) -> InputBlock {
    i.optional = true;
    i
}

fn view(id: &str, inputs: Vec<InputBlock>) -> View {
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
        notify_on_close: false,
        submit_disabled: false,
        blocks: inputs.into_iter().map(ViewBlock::Input).collect(),
    }
}

fn opened(token_: &str, previous: Option<&str>, view: View) -> ViewOpened {
    ViewOpened {
        view_id: view.id.clone(),
        root_id: None,
        previous_id: previous.map(Into::into),
        client_token: Some(token(token_)),
        timeout: None,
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

fn updated(view: View) -> ViewUpdated {
    ViewUpdated {
        view_id: view.id.clone(),
        app_id: None,
        app_team_id: None,
        view: Some(view),
    }
}

/// Opens `view` with a token of its own.
fn open(d: &mut Dialogs, previous: Option<&str>, view: View) -> Change {
    let mut tokens = Tokens::default();
    tokens.record(token("t"), 0);
    d.opened(&opened("t", previous, view), &mut tokens, 0)
}

fn with(view: View) -> Dialogs {
    let mut d = Dialogs::default();
    assert_eq!(open(&mut d, None, view), Change::Shown);
    d
}

fn id(view: &str, block: &str) -> ControlId {
    ControlId {
        place: Place::View(view.into()),
        attachment: None,
        key: ControlKey::Block {
            block: block.into(),
            action: "a".into(),
        },
    }
}

fn text(t: &str) -> Choice {
    Choice::Text(t.into())
}

fn own(keys: &[usize]) -> Choice {
    Choice::Options(keys.iter().map(|i| OptionKey::Own(*i)).collect())
}

fn drawn(d: &Dialogs) -> DialogView {
    d.view(&Nobody, Tz::Europe__Brussels).unwrap()
}

fn input(d: &Dialogs, at: usize) -> InputRow {
    match &drawn(d).rows[at] {
        DialogRow::Input(i) => (**i).clone(),
        r => panic!("{r:?}"),
    }
}

/// What the text field at `at` holds.
fn value(d: &Dialogs, at: usize) -> String {
    match input(d, at).field {
        InputField::Text(t) => t.value,
        f => panic!("{f:?}"),
    }
}

/// What the control at `at` shows as chosen.
fn picked(d: &Dialogs, at: usize) -> Vec<String> {
    match input(d, at).field {
        InputField::Control(c) => c.selected.map(|s| s.texts).unwrap_or_default(),
        f => panic!("{f:?}"),
    }
}

fn send(d: &mut Dialogs) -> Submission {
    d.submit(token("s")).unwrap()
}

fn values(s: &Submission) -> Value {
    let state: Value = serde_json::from_str(&s.call.state.0).unwrap();
    state["values"].clone()
}
