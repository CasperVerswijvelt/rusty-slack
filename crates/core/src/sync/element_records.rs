//! Records of controls from the API types. No URL in one, nor in its raw JSON, keeps Slack's
//! `t` file token.

use super::content_records::{drop_token, text};
use serde_json::Value;
use slack_api::{
    Confirm, ControlInfo, Element, ElementOption, OptionGroup, PickerKind, Picks, SelectSource,
};
use slack_store::{
    ButtonRecord, ChoicesRecord, ConfirmRecord, ControlRecord, ConversationFilterRecord,
    ElementOptionRecord, ElementRecord, ElementValue, LegacyIdsRecord, OptionGroupRecord,
    OverflowRecord, PickerKindRecord, PickerRecord, PicksRecord, SelectRecord, SelectSourceRecord,
};

fn value(v: slack_api::ElementValue) -> ElementValue {
    ElementValue(v.0)
}

/// `raw` without file tokens; empty if it is not JSON.
fn raw(raw: slack_api::ElementValue) -> ElementValue {
    let mut v = serde_json::from_str(&raw.0).unwrap_or_default();
    strip(&mut v);
    ElementValue(v.to_string())
}

/// Drops the file token of every `url` or `..._url` in `v`. An app's `value` stays whole.
fn strip(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (key, v) in o.iter_mut() {
                match v {
                    Value::String(u) if key.ends_with("url") => *u = drop_token(std::mem::take(u)),
                    v => strip(v),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(strip),
        _ => {}
    }
}

fn option(o: ElementOption) -> ElementOptionRecord {
    ElementOptionRecord {
        text: text(o.text),
        description: o.description.map(text),
        value: o.value.map(value),
        url: o.url.map(drop_token),
        raw: raw(o.raw),
    }
}

fn options(list: Vec<ElementOption>) -> Vec<ElementOptionRecord> {
    list.into_iter().map(option).collect()
}

/// The options an app suggested, as records.
pub(super) fn option_groups(groups: Vec<OptionGroup>) -> Vec<OptionGroupRecord> {
    groups.into_iter().map(group).collect()
}

fn group(g: OptionGroup) -> OptionGroupRecord {
    OptionGroupRecord {
        label: g.label.map(text),
        options: options(g.options),
    }
}

fn confirm(c: Confirm) -> ConfirmRecord {
    ConfirmRecord {
        title: c.title,
        text: c.text.map(text),
        confirm: c.confirm,
        deny: c.deny,
        style: c.style,
    }
}

fn info(i: ControlInfo) -> ControlRecord {
    ControlRecord {
        action_id: i.action_id,
        block_id: i.block_id,
        confirm: i.confirm.map(|c| Box::new(confirm(*c))),
        legacy: i.legacy.map(|l| {
            Box::new(LegacyIdsRecord {
                callback_id: l.callback_id,
                attachment_id: l.attachment_id,
                id: l.id,
                name: l.name,
            })
        }),
        raw: i.raw.map(raw),
    }
}

fn source(s: SelectSource) -> SelectSourceRecord {
    match s {
        SelectSource::Static => SelectSourceRecord::Static,
        SelectSource::External { min_query_length } => {
            SelectSourceRecord::External { min_query_length }
        }
        SelectSource::Users => SelectSourceRecord::Users,
        SelectSource::Conversations { filter } => SelectSourceRecord::Conversations {
            filter: filter.map(|f| ConversationFilterRecord {
                include: f.include,
                exclude_external: f.exclude_external,
                exclude_bots: f.exclude_bots,
            }),
        },
        SelectSource::Channels => SelectSourceRecord::Channels,
    }
}

pub(super) fn element_record(e: Element) -> ElementRecord {
    match e {
        Element::Button(b) => ElementRecord::Button(ButtonRecord {
            info: info(b.info),
            text: text(b.text),
            value: b.value.map(value),
            url: b.url.map(drop_token),
            style: b.style,
        }),
        Element::Select(s) => ElementRecord::Select(Box::new(SelectRecord {
            info: info(s.info),
            multi: s.multi,
            max_selected: s.max_selected,
            source: source(s.source),
            placeholder: s.placeholder.map(text),
            groups: s.groups.into_iter().map(group).collect(),
            initial: match s.initial {
                Picks::Options(list) => PicksRecord::Options(options(list)),
                Picks::Ids(ids) => PicksRecord::Ids(ids),
            },
        })),
        Element::Overflow(o) => ElementRecord::Overflow(OverflowRecord {
            info: info(o.info),
            options: options(o.options),
        }),
        Element::Picker(p) => ElementRecord::Picker(PickerRecord {
            info: info(p.info),
            kind: match p.kind {
                PickerKind::Date => PickerKindRecord::Date,
                PickerKind::Time => PickerKindRecord::Time,
                PickerKind::DateTime => PickerKindRecord::DateTime,
            },
            placeholder: p.placeholder.map(text),
            initial: p.initial,
        }),
        Element::Choices(c) => ElementRecord::Choices(ChoicesRecord {
            info: info(c.info),
            radio: c.radio,
            options: options(c.options),
            initial: options(c.initial),
        }),
        Element::Unsupported { label } => ElementRecord::Unsupported { label: text(label) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record(v: Value) -> ElementRecord {
        element_record(Element::from_value(&v, Some("b".into())))
    }

    fn plain(t: &str) -> Value {
        json!({"type": "plain_text", "text": t})
    }

    /// R12: no file token reaches the cache through a control, its options or their raw JSON.
    #[test]
    fn controls_lose_slacks_file_token() {
        let slack = "https://files.slack.com/a.png?t=xoxe-1";
        // Another host's `t` is its own.
        let other = "https://grafana.example.com/d?t=5m";
        let button = |url: &str| match record(
            json!({"type": "button", "text": plain("Open"), "url": url}),
        ) {
            ElementRecord::Button(b) => b,
            e => panic!("{e:?}"),
        };
        let b = button(slack);
        assert_eq!(b.url.as_deref(), Some("https://files.slack.com/a.png"));
        assert_eq!(b.info.raw, None, "a link button has no raw");
        assert_eq!(button(other).url.as_deref(), Some(other));

        let rich = json!({"type": "rich_text", "elements": [
            {"type": "rich_text_section", "elements": [{"type": "link", "url": slack}]}]});
        let menu = record(json!({"type": "overflow", "action_id": "more", "options": [
            {"text": plain("File"), "value": slack.replace("xoxe-1", "own"), "url": slack},
            {"text": rich, "value": "r"},
            {"text": plain("Graph"), "value": "g", "url": other},
        ]}));
        let stored = serde_json::to_string(&menu).unwrap();
        assert!(!stored.contains("xoxe"), "{stored}");
        let ElementRecord::Overflow(o) = menu else {
            panic!("{menu:?}")
        };
        let raw: Value = serde_json::from_str(&o.info.raw.unwrap().0).unwrap();
        assert_eq!(raw["options"][0]["url"], "https://files.slack.com/a.png");
        // What the app gets back is its own and stays whole.
        assert_eq!(
            raw["options"][0]["value"],
            "https://files.slack.com/a.png?t=own"
        );
        assert_eq!(raw["options"][2]["url"], other);
        assert_eq!(o.options[2].url.as_deref(), Some(other));
    }

    #[test]
    fn a_record_keeps_raw_unchanged() {
        let v = json!({"type": "conversations_select", "action_id": "c", "unknown": [1, null],
            "response_url_enabled": true, "placeholder": plain("Where")});
        let e = record(v.clone());
        let info = e.info().unwrap();
        let raw: Value = serde_json::from_str(&info.raw.as_ref().unwrap().0).unwrap();
        assert_eq!(raw, v);
        assert_eq!(info.block_id.as_deref(), Some("b"));
    }

    /// With the switch off every control keeps its look and its words, and only links work.
    #[test]
    fn unused_controls_draw_disabled_under_their_labels() {
        use crate::interact::control::Kind;
        use crate::{BlockRow, ControlRow};
        let options = json!([{"text": plain("A"), "value": "a"}]);
        let with = |kind: &str| json!({"type": kind, "options": options});
        let blocks = json!([{"type": "actions", "elements": [
            with("static_select"), with("multi_static_select"), {"type": "external_select"},
            {"type": "users_select", "initial_user": "U1"},
            {"type": "conversations_select", "placeholder": plain("Where")},
            {"type": "multi_channels_select"}, {"type": "datepicker", "initial_date": "2031-12-24"},
            {"type": "timepicker"}, {"type": "datetimepicker"}, with("checkboxes"),
            with("radio_buttons"),
        ]}]);
        let message = json!({"ts": "1.000001", "blocks": blocks, "attachments": [{"actions": [
            {"type": "button", "text": "Close", "style": "danger"},
            {"type": "button", "text": "Open", "url": "https://example.com"},
            {"type": "select", "data_source": "users"},
            {"type": "select", "text": "Size", "options": [{"text": "S", "value": "s"}],
                "selected_options": [{"text": "S", "value": "s"}]},
        ]}]});
        let message = serde_json::from_value(message).unwrap();
        let rec = super::super::records("C1", vec![message]).remove(0);
        let model = crate::model::Model::default();
        let names = crate::model::Names::new(
            &model.users,
            &model.convs,
            &model.groups,
            &model.emoji,
            None,
            Default::default(),
        );
        let controls = crate::interact::uses::Controls::new(&rec, None, chrono_tz::UTC);
        let drawn = |blocks| match crate::rows::content::block_rows(blocks, &names, &controls, None)
            .remove(0)
        {
            BlockRow::Actions(list) => list,
            b => panic!("{b:?}"),
        };
        let own = drawn(&rec.blocks);
        let legacy = drawn(&rec.attachments[0].blocks);
        let shown = |list: &[ControlRow]| -> Vec<(String, Kind, bool)> {
            let one = |c: &ControlRow| (c.control.shown(), c.control.kind, c.control.enabled);
            list.iter().map(one).collect()
        };
        let menu = |multi, search| {
            let max = None;
            Kind::Menu { multi, max, search }
        };
        let off = |list: &[(&str, Kind)]| -> Vec<_> {
            list.iter()
                .map(|(t, k)| (t.to_string(), *k, false))
                .collect()
        };
        assert_eq!(
            shown(&own),
            off(&[
                ("Choose an option", menu(false, None)),
                ("Choose options", menu(true, None)),
                ("Choose an option", menu(false, Some(3))),
                ("Unknown user", menu(false, Some(0))),
                ("Where", menu(false, Some(0))),
                ("Choose options", menu(true, Some(0))),
                ("Dec 24th, 2031", Kind::Date),
                ("Choose a time", Kind::Time),
                ("Choose a date and time", Kind::DateTime),
                ("Choices", Kind::Checkboxes),
                ("Options", Kind::Radios),
            ])
        );
        let mut want = off(&[
            ("Close", Kind::Button),
            ("Open", Kind::Button),
            ("Choose an option", menu(false, Some(0))),
            ("S", menu(false, None)),
        ]);
        want[1].2 = true;
        assert_eq!(shown(&legacy), want);
    }
}
