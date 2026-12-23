//! The JSON a choice is sent as (`docs/reference/slack-web-api.md`, "App actions and dialogs").
//! Only the listed fields go along; options are echoed as received. Every builder gives `None`
//! when the choice cannot be sent.

use super::{Choice, ControlId, Field, Found, Held, HeldChoices, message_controls, option, time};
use serde_json::{Map, Value, json};
use slack_api::ElementValue;
use slack_store::{
    ElementRecord, LegacyIdsRecord, MessageRecord, PickerKindRecord, SelectSourceRecord,
};

/// The fields an element's action copies when the element has them.
fn copied(kind: &str) -> &'static [&'static str] {
    match kind {
        "button" => &["text", "value", "style", "third_party_auth"],
        "static_select" | "external_select" => &["initial_option", "placeholder"],
        "users_select" => &["initial_user"],
        "conversations_select" => &["initial_conversation", "response_url_enabled"],
        "channels_select" => &["initial_channel", "response_url_enabled"],
        "multi_static_select" | "multi_external_select" => &["initial_options", "placeholder"],
        "multi_users_select" => &["initial_users"],
        "multi_conversations_select" => &["initial_conversations"],
        "multi_channels_select" => &["initial_channels"],
        "datepicker" => &["initial_date"],
        "timepicker" => &["initial_time", "timezone"],
        "datetimepicker" => &["initial_date_time"],
        "radio_buttons" => &["initial_option"],
        _ => &[],
    }
}

/// Slack's `type`, `block_id` and `action_id` of a field. `None` for a legacy action.
fn names(field: Field<'_>) -> Option<(&str, &str, &str)> {
    let e = match field {
        Field::Text(t) => return Some((t.wire_type, &t.block_id, &t.action_id)),
        Field::Element(e) => e,
    };
    let info = e.info().filter(|i| i.legacy.is_none())?;
    let kind = match e {
        ElementRecord::Button(_) => "button",
        ElementRecord::Select(s) => s.wire_type(),
        ElementRecord::Overflow(_) => "overflow",
        ElementRecord::Picker(p) => p.kind.wire_type(),
        ElementRecord::Choices(c) => c.wire_type(),
        ElementRecord::Unsupported { .. } => return None,
    };
    Some((kind, info.block_id.as_deref()?, info.action_id.as_deref()?))
}

/// The field a choice is sent in, and whether it is a list. `None` for a button.
fn selection_key(field: Field<'_>) -> Option<(&'static str, bool)> {
    use SelectSourceRecord as S;
    let e = match field {
        Field::Text(_) => return Some(("value", false)),
        Field::Element(e) => e,
    };
    Some(match e {
        ElementRecord::Select(s) => match (&s.source, s.multi) {
            (S::Static | S::External { .. }, false) => ("selected_option", false),
            (S::Static | S::External { .. }, true) => ("selected_options", true),
            (S::Users, false) => ("selected_user", false),
            (S::Users, true) => ("selected_users", true),
            (S::Conversations { .. }, false) => ("selected_conversation", false),
            (S::Conversations { .. }, true) => ("selected_conversations", true),
            (S::Channels, false) => ("selected_channel", false),
            (S::Channels, true) => ("selected_channels", true),
        },
        ElementRecord::Overflow(_) => ("selected_option", false),
        ElementRecord::Picker(p) => match p.kind {
            PickerKindRecord::Date => ("selected_date", false),
            PickerKindRecord::Time => ("selected_time", false),
            PickerKindRecord::DateTime => ("selected_date_time", false),
        },
        ElementRecord::Choices(c) if c.radio => ("selected_option", false),
        ElementRecord::Choices(_) => ("selected_options", true),
        ElementRecord::Button(_) | ElementRecord::Unsupported { .. } => return None,
    })
}

/// The choice as the values it stands for. `None` when the field does not take it, or an option
/// is gone.
fn values(field: Field<'_>, choice: &Choice, found: &Found) -> Option<Vec<Value>> {
    use SelectSourceRecord as S;
    let ids = |ids: &[String]| Some(ids.iter().map(|id| json!(id)).collect());
    let e = match (field, choice) {
        (_, Choice::Cleared) => return Some(Vec::new()),
        (Field::Element(e), _) => e,
        (Field::Text(_), Choice::Text(t)) => {
            return Some(match t.trim() {
                "" => vec![Value::Null],
                t => vec![json!(t)],
            });
        }
        (Field::Text(_), _) => return None,
    };
    let options = |keys: &[super::OptionKey]| -> Option<Vec<Value>> {
        keys.iter()
            .map(|k| parsed(&option(e, *k, found)?.raw))
            .collect()
    };
    match (e, choice) {
        (ElementRecord::Select(s), Choice::Options(keys))
            if matches!(s.source, S::Static | S::External { .. }) =>
        {
            options(keys)
        }
        (ElementRecord::Select(s), Choice::Users(list)) if s.source == S::Users => ids(list),
        (ElementRecord::Select(s), Choice::Conversations(list))
            if matches!(s.source, S::Conversations { .. }) =>
        {
            ids(list)
        }
        (ElementRecord::Select(s), Choice::Channels(list)) if s.source == S::Channels => ids(list),
        (ElementRecord::Choices(_), Choice::Options(keys)) => {
            // In the app's order, whatever the order they were ticked in.
            let mut keys = keys.clone();
            keys.sort();
            keys.dedup();
            options(&keys)
        }
        (ElementRecord::Overflow(_), Choice::Options(keys)) => keys
            .iter()
            .map(|k| {
                // An item with a link only opens it.
                let o = option(e, *k, found).filter(|o| o.url.is_none())?;
                let raw = parsed(&o.raw)?;
                Some(json!({"text": raw.get("text")?, "value": raw.get("value")?}))
            })
            .collect(),
        (ElementRecord::Picker(p), choice) => Some(vec![match (p.kind, choice) {
            (PickerKindRecord::Date, Choice::Date(d)) => json!(time::wire_date(*d)),
            (PickerKindRecord::Time, Choice::Time(t)) => json!(time::wire_time(*t)),
            (PickerKindRecord::DateTime, Choice::DateTime(t)) => json!(t),
            _ => return None,
        }]),
        _ => None,
    }
}

/// The selection field with the choice in it: cleared or without a choice, `null` or `[]`.
fn selection(
    field: Field<'_>,
    choice: Option<&Choice>,
    found: &Found,
) -> Option<(&'static str, Value)> {
    let (key, many) = selection_key(field)?;
    let choice = choice.unwrap_or(&Choice::Cleared);
    let mut values = values(field, choice, found)?;
    let value = match (many, values.len()) {
        (true, _) => Value::Array(values),
        (false, 1) => values.remove(0),
        (false, 0) if *choice == Choice::Cleared => Value::Null,
        (false, _) => return None,
    };
    Some((key, value))
}

fn parsed(raw: &slack_store::ElementValue) -> Option<Value> {
    serde_json::from_str(&raw.0).ok()
}

/// The element's `keys` as received, those it has.
fn picked(e: &ElementRecord, keys: &[&str]) -> Option<Map<String, Value>> {
    let Value::Object(raw) = parsed(e.info()?.raw.as_ref()?)? else {
        return None;
    };
    Some(
        raw.into_iter()
            .filter(|(k, _)| keys.contains(&k.as_str()))
            .collect(),
    )
}

/// The one action of `blocks.actions` for `choice` in `field`.
pub(crate) fn action_json(
    field: Field<'_>,
    choice: &Choice,
    found: &Found,
) -> Option<ElementValue> {
    let (kind, block, action) = names(field)?;
    let mut out = match field {
        Field::Element(e) => picked(e, copied(kind))?,
        Field::Text(t) => t
            .initial
            .iter()
            .map(|v| ("initial_value".to_string(), json!(v.0)))
            .collect(),
    };
    match (field, choice) {
        (Field::Element(ElementRecord::Button(_)), Choice::Press) => {}
        (_, Choice::Cleared) if matches!(kind, "overflow" | "radio_buttons") => return None,
        _ => {
            let (key, value) = selection(field, Some(choice), found)?;
            if let Field::Element(ElementRecord::Select(s)) = field
                && let (Some(max), Some(list)) = (s.max_selected, value.as_array())
                && list.len() > max as usize
            {
                return None;
            }
            out.insert(key.into(), value);
        }
    }
    for (key, value) in [("type", kind), ("block_id", block), ("action_id", action)] {
        out.insert(key.into(), value.into());
    }
    Some(ElementValue(Value::Object(out).to_string()))
}

/// `{"values":{...}}`: each of `fields` with its held choice, else its initial one. Buttons,
/// overflow menus and legacy actions have no entry. Of two fields with the same block and
/// action, the later one counts.
pub(crate) fn state_values<'a>(
    fields: impl IntoIterator<Item = (Field<'a>, Option<&'a Held>)>,
) -> Option<ElementValue> {
    let none = Held::default();
    let mut state = json!({"values": {}});
    for (field, held) in fields {
        let Some((kind, block, action)) = names(field) else {
            continue;
        };
        if matches!(kind, "button" | "overflow") {
            continue;
        }
        let held = held.unwrap_or(&none);
        let choice = held.choice.clone().or_else(|| field.initial());
        let (key, value) = selection(field, choice.as_ref(), &held.found)?;
        state["values"][block][action] = json!({"type": kind, key: value});
    }
    Some(ElementValue(state.to_string()))
}

/// The state that goes with a use of `used`: every stateful control of the message, its own
/// new choice from `held`.
pub(crate) fn message_state(
    m: &MessageRecord,
    used: &ControlId,
    held: &HeldChoices,
) -> Option<ElementValue> {
    let mut controls = message_controls(m);
    // Two attachments can repeat a block id: the entry next to the used control counts.
    controls.sort_by_key(|(id, _)| id.attachment == used.attachment);
    state_values(
        controls
            .iter()
            .map(|(id, e)| (Field::Element(e), held.get(id))),
    )
}

/// The `payload` of `chat.attachmentAction` for a legacy action of `m`.
pub(crate) fn legacy_payload(
    m: &MessageRecord,
    e: &ElementRecord,
    choice: &Choice,
    found: &Found,
) -> Option<ElementValue> {
    let legacy = e.info()?.legacy.as_ref()?;
    let action = match (e, choice) {
        (ElementRecord::Button(_), Choice::Press) => {
            picked(e, &["id", "name", "text", "type", "value", "style"])?
        }
        (ElementRecord::Select(_), choice) => {
            let keys = [
                "id",
                "name",
                "text",
                "type",
                "style",
                "data_source",
                "min_query_length",
            ];
            let mut action = picked(e, &keys)?;
            let value = match values(Field::Element(e), choice, found)?.as_slice() {
                [Value::String(id)] => json!(id),
                [option] => option.get("value")?.clone(),
                _ => return None,
            };
            action.insert("selected_options".into(), json!([{"value": value}]));
            action
        }
        _ => return None,
    };
    let payload = json!({
        "actions": [action],
        // A string here, a number in `blocks.actions`.
        "attachment_id": legacy.attachment_id.to_string(),
        "callback_id": legacy.callback_id.as_ref()?,
        "channel_id": m.channel,
        "is_ephemeral": false,
        "message_ts": m.ts,
        "prompt_app_install": false,
    });
    Some(ElementValue(payload.to_string()))
}

/// The `payload` of `chat.attachmentSuggestion` for `query` typed in a legacy menu of `m`.
pub(crate) fn legacy_suggestion(
    m: &MessageRecord,
    menu: &LegacyIdsRecord,
    query: &str,
) -> Option<ElementValue> {
    let payload = json!({
        "name": menu.name,
        "value": query,
        "attachment_id": menu.attachment_id.to_string(),
        "callback_id": menu.callback_id.as_ref()?,
        "channel_id": m.channel,
        "is_ephemeral": false,
        "message_ts": m.ts,
    });
    Some(ElementValue(payload.to_string()))
}
