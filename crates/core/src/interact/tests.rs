//! What a choice sends, against the tables of `docs/reference/slack-web-api.md`.

use super::action::{action_json, legacy_payload, message_state, state_values};
use super::control::{Control, Kind, control};
use super::time::{date_text_at, date_time_text, typed_date, typed_time, unix_at};
use super::*;
use crate::mrkdwn::NameLookup;
use chrono_tz::Tz;
use serde_json::{Value, json};

struct People;
impl NameLookup for People {
    fn user(&self, id: &str) -> Option<String> {
        (id == "U1").then(|| "Ana".into())
    }
    fn channel(&self, id: &str) -> Option<String> {
        (id == "C1").then(|| "design".into())
    }
}

const TZ: Tz = Tz::Europe__Brussels;

fn plain(t: &str) -> Value {
    json!({"type": "plain_text", "text": t})
}

/// An option with a field core does not know: an echo has to keep it.
fn opt(v: &str) -> Value {
    json!({"text": plain(&v.to_uppercase()), "value": v, "extra": [1]})
}

fn message(v: Value) -> MessageRecord {
    let m = serde_json::from_value(v).unwrap();
    crate::sync::records("C9", vec![m]).remove(0)
}

fn in_block(elements: Value) -> MessageRecord {
    message(json!({"ts": "5.000001", "bot_id": "B1",
        "blocks": [{"type": "actions", "block_id": "b", "elements": elements}]}))
}

/// The element `v`, with `extra` fields, in block `b` under action `a`.
fn element(kind: &str, extra: Value) -> ElementRecord {
    let mut v = json!({"type": kind, "action_id": "a", "confirm": {"title": plain("Sure?")},
        "focus_on_load": true});
    let o = v.as_object_mut().unwrap();
    o.extend(extra.as_object().unwrap().clone());
    message_controls(&in_block(json!([v])))[0].1.clone()
}

fn read(v: Option<ElementValue>) -> Option<Value> {
    v.map(|v| serde_json::from_str(&v.0).unwrap())
}

fn sent(e: &ElementRecord, choice: Choice) -> Option<Value> {
    read(action_json(Field::Element(e), &choice, &Found::new()))
}

fn own(keys: &[usize]) -> Choice {
    Choice::Options(keys.iter().map(|i| OptionKey::Own(*i)).collect())
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn clock(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap()
}

/// Every element: its own fields that go along, a choice, the selection it sends, and what
/// clearing it sends (`None` when it cannot be cleared).
#[test]
fn each_element_sends_its_table_row() {
    let ab = json!([opt("a"), opt("b")]);
    let static_one = json!({"placeholder": plain("Pick"), "initial_option": opt("a")});
    let static_many = json!({"placeholder": plain("Pick"), "initial_options": [opt("a")]});
    let with_options = |v: &Value| {
        let mut v = v.clone();
        v["options"] = ab.clone();
        v
    };
    let null = Some(Value::Null);
    let empty = Some(json!([]));
    let cases = [
        (
            "static_select",
            with_options(&static_one),
            static_one.clone(),
            own(&[1]),
            ("selected_option", opt("b")),
            null.clone(),
        ),
        (
            "external_select",
            static_one.clone(),
            static_one,
            Choice::Options(vec![OptionKey::Initial(0)]),
            ("selected_option", opt("a")),
            null.clone(),
        ),
        (
            "users_select",
            json!({"initial_user": "U1", "placeholder": plain("Who")}),
            json!({"initial_user": "U1"}),
            Choice::Users(ids(&["U2"])),
            ("selected_user", json!("U2")),
            null.clone(),
        ),
        (
            "conversations_select",
            json!({"initial_conversation": "C1", "response_url_enabled": true}),
            json!({"initial_conversation": "C1", "response_url_enabled": true}),
            Choice::Conversations(ids(&["D2"])),
            ("selected_conversation", json!("D2")),
            null.clone(),
        ),
        (
            "channels_select",
            json!({"initial_channel": "C1", "response_url_enabled": false}),
            json!({"initial_channel": "C1", "response_url_enabled": false}),
            Choice::Channels(ids(&["C2"])),
            ("selected_channel", json!("C2")),
            null.clone(),
        ),
        (
            "multi_static_select",
            with_options(&static_many),
            static_many.clone(),
            own(&[1, 0]),
            ("selected_options", json!([opt("b"), opt("a")])),
            empty.clone(),
        ),
        (
            "multi_external_select",
            static_many.clone(),
            static_many,
            Choice::Options(vec![OptionKey::Initial(0)]),
            ("selected_options", json!([opt("a")])),
            empty.clone(),
        ),
        (
            "multi_users_select",
            json!({"initial_users": ["U1"]}),
            json!({"initial_users": ["U1"]}),
            Choice::Users(ids(&["U1", "U2"])),
            ("selected_users", json!(["U1", "U2"])),
            empty.clone(),
        ),
        (
            "multi_conversations_select",
            json!({"initial_conversations": ["C1"]}),
            json!({"initial_conversations": ["C1"]}),
            Choice::Conversations(ids(&["C1", "D2"])),
            ("selected_conversations", json!(["C1", "D2"])),
            empty.clone(),
        ),
        (
            "multi_channels_select",
            json!({"initial_channels": ["C1"]}),
            json!({"initial_channels": ["C1"]}),
            Choice::Channels(ids(&["C2"])),
            ("selected_channels", json!(["C2"])),
            empty.clone(),
        ),
        (
            "overflow",
            json!({"options": ab}),
            json!({}),
            own(&[1]),
            ("selected_option", json!({"text": plain("B"), "value": "b"})),
            None,
        ),
        (
            "datepicker",
            json!({"initial_date": "2026-12-24", "placeholder": plain("Day")}),
            json!({"initial_date": "2026-12-24"}),
            Choice::Date(day(2026, 1, 2)),
            ("selected_date", json!("2026-01-02")),
            null.clone(),
        ),
        (
            "timepicker",
            json!({"initial_time": "13:30", "timezone": "Europe/Brussels"}),
            json!({"initial_time": "13:30", "timezone": "Europe/Brussels"}),
            Choice::Time(clock(9, 5)),
            ("selected_time", json!("09:05")),
            null.clone(),
        ),
        (
            "datetimepicker",
            json!({"initial_date_time": 1_700_000_000}),
            json!({"initial_date_time": 1_700_000_000}),
            Choice::DateTime(1_800_000_000),
            ("selected_date_time", json!(1_800_000_000)),
            null,
        ),
        (
            "checkboxes",
            json!({"options": ab, "initial_options": [opt("a")]}),
            json!({}),
            // Ticked last to first: sent in the app's order.
            own(&[1, 0]),
            ("selected_options", json!([opt("a"), opt("b")])),
            empty,
        ),
        (
            "radio_buttons",
            json!({"options": ab, "initial_option": opt("a")}),
            json!({"initial_option": opt("a")}),
            own(&[1]),
            ("selected_option", opt("b")),
            None,
        ),
    ];
    for (kind, fields, copied, choice, (key, value), cleared) in cases {
        let e = element(kind, fields);
        let action = |value: Value| {
            let mut v = copied.clone();
            v["type"] = json!(kind);
            v["block_id"] = json!("b");
            v["action_id"] = json!("a");
            v[key] = value;
            v
        };
        assert_eq!(sent(&e, choice), Some(action(value)), "{kind}");
        assert_eq!(sent(&e, Choice::Cleared), cleared.map(action), "{kind}");
        assert_eq!(sent(&e, Choice::Press), None, "{kind}");
    }
}

#[test]
fn a_button_sends_its_own_fields() {
    let own_fields = json!({"text": plain("Go"), "value": "v", "style": "danger"});
    let b = element("button", own_fields.clone());
    let mut want = own_fields;
    for (k, v) in [("type", "button"), ("block_id", "b"), ("action_id", "a")] {
        want[k] = json!(v);
    }
    assert_eq!(sent(&b, Choice::Press), Some(want));
    assert_eq!(sent(&b, Choice::Cleared), None);
    // Links only open (decision 4).
    let link = element(
        "button",
        json!({"text": plain("Open"), "url": "https://example.com"}),
    );
    assert_eq!(sent(&link, Choice::Press), None);
    let mut item = opt("a");
    item["url"] = json!("https://example.com");
    let menu = element("overflow", json!({"options": [item, opt("b")]}));
    assert_eq!(sent(&menu, own(&[0])), None);
    assert!(sent(&menu, own(&[1])).is_some());
}

#[test]
fn a_text_input_sends_trimmed_text() {
    let input = TextInput {
        wire_type: "plain_text_input",
        block_id: "b".into(),
        action_id: "a".into(),
        initial: Some(ElementValue("old".into())),
    };
    let sent = |c: Choice| {
        let v = read(action_json(Field::Text(&input), &c, &Found::new()))?;
        assert_eq!(v["initial_value"], "old");
        assert_eq!(v["type"], "plain_text_input");
        Some(v["value"].clone())
    };
    assert_eq!(sent(Choice::Text(" a b\n".into())), Some(json!("a b")));
    assert_eq!(sent(Choice::Text("  ".into())), Some(Value::Null));
    assert_eq!(sent(Choice::Cleared), Some(Value::Null));
    assert_eq!(sent(own(&[0])), None);
    let state = state_values([(Field::Text(&input), None)]);
    assert_eq!(
        read(state),
        Some(json!({"values": {"b": {"a": {"type": "plain_text_input", "value": "old"}}}}))
    );
}

#[test]
fn a_choice_that_does_not_fit_sends_nothing() {
    let ab = json!([opt("a"), opt("b")]);
    let one = element("static_select", json!({"options": ab}));
    // Gone, none, too many, and another kind of choice.
    for c in [
        own(&[2]),
        own(&[]),
        own(&[0, 1]),
        Choice::Options(vec![OptionKey::Initial(0)]),
        Choice::Options(vec![OptionKey::Found { query: 1, index: 0 }]),
        Choice::Users(ids(&["U1"])),
    ] {
        assert_eq!(sent(&one, c), None);
    }
    let many = element(
        "multi_static_select",
        json!({"options": ab, "max_selected_items": 1}),
    );
    assert!(sent(&many, own(&[1])).is_some());
    assert_eq!(sent(&many, own(&[0, 1])), None);
    assert_eq!(sent(&many, own(&[0, 7])), None, "not the rest without it");
    let date = element("datepicker", json!({}));
    assert_eq!(sent(&date, Choice::Time(clock(1, 0))), None);
}

#[test]
fn a_suggested_option_is_named_by_its_search() {
    let e = element("external_select", json!({}));
    let list = |v: &str| match element(
        "static_select",
        json!({"option_groups": [
        {"label": plain("One"), "options": [opt("x")]},
        {"label": plain("Two"), "options": [opt(v)]}]}),
    ) {
        ElementRecord::Select(s) => s.groups,
        e => panic!("{e:?}"),
    };
    let found = Found::from([(1, list("old")), (2, list("new"))]);
    let choice = |query| Choice::Options(vec![OptionKey::Found { query, index: 1 }]);
    let picked = |query| {
        let v = read(action_json(Field::Element(&e), &choice(query), &found))?;
        Some(v["selected_option"].clone())
    };
    assert_eq!(picked(1), Some(opt("old")));
    assert_eq!(picked(2), Some(opt("new")));
    assert_eq!(picked(3), None);
}

/// Held choices win over initial ones; buttons and overflow menus stay out; an element without
/// a choice is there with an empty one.
#[test]
fn state_holds_every_stateful_control_of_the_message() {
    let ab = json!([opt("a"), opt("b")]);
    let el = |kind: &str, action: &str| json!({"type": kind, "action_id": action, "options": ab});
    let mut select = el("static_select", "s");
    select["initial_option"] = opt("a");
    let attachment = |id: i64, date: &str| {
        json!({"id": id, "blocks": [{"type": "actions", "block_id": "same", "elements": [
            {"type": "datepicker", "action_id": "d", "initial_date": date}]}]})
    };
    let m = message(json!({"ts": "5.000001", "bot_id": "B1",
        "blocks": [
            {"type": "actions", "block_id": "b1", "elements": [
                {"type": "button", "action_id": "go", "text": plain("Go")},
                el("overflow", "o"), select, el("checkboxes", "c"), el("radio_buttons", "r")]},
            {"type": "section", "block_id": "b2", "text": plain("Who"),
                "accessory": {"type": "multi_users_select", "action_id": "u"}}],
        "attachments": [attachment(1, "2026-01-01"), attachment(2, "2026-02-02"),
            {"id": 3, "callback_id": "cb", "actions": [{"type": "select", "name": "n"}]}]}));
    let controls = message_controls(&m);
    let id = |action: &str| {
        let is =
            |id: &ControlId| matches!(&id.key, ControlKey::Block { action: a, .. } if a == action);
        controls.iter().find(|(i, _)| is(i)).unwrap().0.clone()
    };
    let hold = |choice| Held {
        choice: Some(choice),
        ..Held::default()
    };
    let mut held = HeldChoices::from([(id("c"), hold(own(&[1])))]);
    // `d` is the first attachment's: its value counts, not the one with the same names.
    let state = read(message_state(&m, &id("d"), &held)).unwrap();
    assert_eq!(
        state,
        json!({"values": {
            "b1": {
                "s": {"type": "static_select", "selected_option": opt("a")},
                "c": {"type": "checkboxes", "selected_options": [opt("b")]},
                "r": {"type": "radio_buttons", "selected_option": null}},
            "b2": {"u": {"type": "multi_users_select", "selected_users": []}},
            "same": {"d": {"type": "datepicker", "selected_date": "2026-01-01"}}}})
    );
    // Cleared is not back to the initial choice.
    held.insert(id("s"), hold(Choice::Cleared));
    let state = read(message_state(&m, &id("s"), &held)).unwrap();
    assert_eq!(state["values"]["b1"]["s"]["selected_option"], Value::Null);
    // A lost option is never left out in silence.
    held.insert(id("s"), hold(own(&[9])));
    assert_eq!(message_state(&m, &id("s"), &held), None);
}

#[test]
fn legacy_actions_send_their_payload() {
    let button = json!({"id": "2", "name": "ignore", "text": "Dismiss", "type": "button",
        "value": "ignore", "style": ""});
    let size = json!({"id": "3", "name": "size", "text": "Size", "type": "select",
        "data_source": "static", "options": [{"text": "S", "value": "s"}, {"text": "M", "value": "m"}]});
    let who = json!({"name": "who", "text": "Who", "type": "select", "data_source": "users"});
    let attachment =
        |callback: Value| json!({"id": 4, "callback_id": callback, "actions": [button, size, who]});
    let m = message(json!({"ts": "5.000001", "bot_id": "B1",
        "attachments": [attachment(json!("cb"))]}));
    let controls = message_controls(&m);
    let keys: Vec<_> = controls.iter().map(|(id, _)| id.key.clone()).collect();
    let id = |s: &str| ControlKey::Legacy(s.into());
    assert_eq!(keys, [id("2"), id("3"), ControlKey::LegacyAt(2)]);
    let sent = |i: usize, c: Choice| read(legacy_payload(&m, controls[i].1, &c, &Found::new()));
    let payload = |action: Value| {
        Some(
            json!({"actions": [action], "attachment_id": "4", "callback_id": "cb",
            "channel_id": "C9", "is_ephemeral": false, "message_ts": "5.000001",
            "prompt_app_install": false}),
        )
    };
    assert_eq!(sent(0, Choice::Press), payload(button.clone()));
    assert_eq!(
        sent(1, own(&[1])),
        payload(
            json!({"id": "3", "name": "size", "text": "Size", "type": "select",
            "data_source": "static", "selected_options": [{"value": "m"}]})
        )
    );
    let mut picked = who.clone();
    picked["selected_options"] = json!([{"value": "U1"}]);
    assert_eq!(sent(2, Choice::Users(ids(&["U1"]))), payload(picked));
    assert_eq!(sent(1, own(&[2])), None);
    assert_eq!(sent(1, Choice::Cleared), None);
    // Neither call takes the other's controls.
    assert_eq!(
        action_json(Field::Element(controls[0].1), &Choice::Press, &Found::new()),
        None
    );
    let unnamed = message(json!({"ts": "5.000001", "bot_id": "B1",
        "attachments": [attachment(Value::Null)]}));
    let e = message_controls(&unnamed)[0].1;
    assert_eq!(
        legacy_payload(&unnamed, e, &Choice::Press, &Found::new()),
        None
    );
}

#[test]
fn the_app_is_the_attachments_bot_else_the_messages() {
    let m = |v: Value| message(v);
    let both = m(json!({"ts": "5.000001", "bot_id": "B1", "app_id": "A1",
        "bot_profile": {"team_id": "T2"},
        "attachments": [{"id": 1, "bot_id": "B2", "text": "x"}, {"id": 2, "bot_id": "B1", "text": "x"},
            {"id": 3, "text": "x"}, {"id": 4, "bot_id": "B1", "is_share": true, "text": "x"}]}));
    let app = |m: &MessageRecord, a| app_ref(m, a, "T1").map(|a| (a.bot_id, a.app_id, a.team_id));
    let is = |b: &str, a: Option<&str>, t: &str| Some((b.into(), a.map(Into::into), t.into()));
    assert_eq!(app(&both, None), is("B1", Some("A1"), "T2"));
    // Another bot does not get the message's app id.
    assert_eq!(app(&both, Some(1)), is("B2", None, "T2"));
    assert_eq!(app(&both, Some(2)), is("B1", Some("A1"), "T2"));
    assert_eq!(app(&both, Some(3)), is("B1", Some("A1"), "T2"));
    assert_eq!(app(&both, Some(4)), None, "a forwarded message");
    assert_eq!(app(&both, Some(9)), None);
    let none = m(json!({"ts": "5.000001", "user": "U1", "attachments": [
        {"id": 1, "text": "x"}, {"id": 2, "bot_id": "B2", "app_id": "A2", "text": "x"}]}));
    assert_eq!(app(&none, None), None);
    assert_eq!(app(&none, Some(1)), None);
    assert_eq!(app(&none, Some(2)), is("B2", Some("A2"), "T1"));
}

#[test]
fn a_container_says_where_the_control_is() {
    let id = |place, attachment| ControlId {
        place,
        attachment,
        key: ControlKey::LegacyAt(0),
    };
    let at = || Place::Message {
        conversation: "C9".into(),
        ts: "5.1".into(),
    };
    let (channel, ts) = ("C9".to_string(), "5.1".to_string());
    assert!(
        id(at(), None).container()
            == Container::Message {
                channel: channel.clone(),
                ts: ts.clone(),
                ephemeral: false
            }
    );
    assert!(
        id(at(), Some(2)).container()
            == Container::Attachment {
                channel,
                ts,
                attachment_id: 2,
                ephemeral: false
            }
    );
    assert!(
        id(Place::View("V1".into()), None).container()
            == Container::View {
                view_id: "V1".into()
            }
    );
}

fn drawn(e: &ElementRecord, held: Option<&Held>, busy: bool) -> Control {
    let place = Place::View("V1".into());
    let id = ControlId::new(place, None, e, 0);
    control(id, e, held, busy, &People, TZ)
}

#[test]
fn a_control_shows_the_held_choice_else_the_initial_one() {
    let shown = |c: Control| c.selected.map(|s| s.texts);
    let texts = |list: &[&str]| Some(ids(list));
    let hold = |choice| Held {
        choice: Some(choice),
        ..Held::default()
    };
    let users = element("multi_users_select", json!({"initial_users": ["U1", "U7"]}));
    assert_eq!(
        shown(drawn(&users, None, false)),
        texts(&["Ana", "Unknown user"])
    );
    let cleared = hold(Choice::Cleared);
    assert_eq!(shown(drawn(&users, Some(&cleared), false)), None);

    let at = element(
        "datetimepicker",
        json!({"initial_date_time": 4_070_908_800_i64}),
    );
    let c = drawn(&at, None, false);
    assert_eq!(c.label, "Choose a date and time");
    assert_eq!(shown(c), texts(&["Jan 1st, 2099 at 1:00"]));
    let time = element("timepicker", json!({"initial_time": "09:30"}));
    assert_eq!(shown(drawn(&time, None, false)), texts(&["9:30"]));

    let select = element(
        "static_select",
        json!({"initial_option": opt("c"), "option_groups": [
        {"label": plain("One"), "options": [opt("a"), opt("b")]},
        {"label": plain("Two"), "options": [opt("c")]}]}),
    );
    let c = drawn(&select, None, false);
    // Keys count on across the groups, and the initial option is the one in the list.
    assert_eq!(c.selected.as_ref().unwrap().choice, own(&[2]));
    assert_eq!(c.groups[1].heading.as_deref(), Some("Two"));
    assert_eq!(c.groups[1].options[0].key, OptionKey::Own(2));
    let held = hold(own(&[1]));
    assert_eq!(shown(drawn(&select, Some(&held), false)), texts(&["B"]));
}

#[test]
fn a_control_is_enabled_when_it_can_be_used() {
    let button = element("button", json!({"text": plain("Go")}));
    assert!(drawn(&button, None, false).enabled);
    assert!(!drawn(&button, None, true).enabled);
    assert!(!control(None, &button, None, false, &People, TZ).enabled);
    let link = |url: &str| element("button", json!({"text": plain("Open"), "url": url}));
    let c = control(None, &link("https://example.com"), None, false, &People, TZ);
    assert!(c.enabled && c.link.is_some());
    assert!(!drawn(&link("file:///etc"), None, false).enabled);
    let mut item = opt("a");
    item["url"] = json!("https://example.com");
    let menu = element("overflow", json!({"options": [item, opt("b")]}));
    let c = control(None, &menu, None, false, &People, TZ);
    let on: Vec<_> = c.groups[0].options.iter().map(|o| o.enabled).collect();
    assert_eq!((c.enabled, on), (true, vec![true, false]));
    assert_eq!(c.kind, Kind::Overflow);
}

#[test]
fn typed_times_and_dates() {
    for (text, want) in [
        ("9:30", Some((9, 30))),
        ("09.30", Some((9, 30))),
        ("0930", Some((9, 30))),
        ("930", Some((9, 30))),
        (" 14 ", Some((14, 0))),
        ("9:30 PM", Some((21, 30))),
        ("12am", Some((0, 0))),
        ("12 pm", Some((12, 0))),
        ("0:00", Some((0, 0))),
        ("13pm", None),
        ("0am", None),
        ("24:00", None),
        ("9:60", None),
        ("9:5", None),
        ("+9:30", None),
        ("é30", None),
        ("pm", None),
        ("", None),
    ] {
        let want = want.map(|(h, m)| clock(h, m));
        assert_eq!(typed_time(text).ok(), want, "{text}");
    }
    let today = day(2026, 12, 23);
    // No limits: long past is fine.
    assert_eq!(typed_date("1999-02-28", today), Ok(day(1999, 2, 28)));
    assert_eq!(typed_date("tomorrow", today), Ok(day(2026, 12, 24)));
    assert!(typed_date("2026-02-30", today).is_err());
}

#[test]
fn unix_seconds_across_clock_changes() {
    let utc = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
    let at = |d, h, m, tz| unix_at(d, clock(h, m), tz);
    assert_eq!(
        at(day(2026, 7, 1), 9, 0, TZ),
        Ok(utc("2026-07-01T07:00:00Z"))
    );
    assert_eq!(
        at(day(2026, 7, 1), 9, 0, Tz::America__New_York),
        Ok(utc("2026-07-01T13:00:00Z"))
    );
    // 2:30 does not exist on 29 March, and comes twice on 25 October.
    assert!(at(day(2026, 3, 29), 2, 30, TZ).is_err());
    assert_eq!(
        at(day(2026, 3, 29), 3, 0, TZ),
        Ok(utc("2026-03-29T01:00:00Z"))
    );
    let first = utc("2026-10-25T00:30:00Z");
    assert_eq!(at(day(2026, 10, 25), 2, 30, TZ), Ok(first));
    assert!(date_time_text(first, TZ, crate::display::HourClock::TwentyFour).ends_with("at 2:30"));
}

#[test]
fn debug_hides_choices_text_and_view_ids() {
    let input = TextInput {
        wire_type: "plain_text_input",
        block_id: "b".into(),
        action_id: "a".into(),
        initial: Some(ElementValue("hush".into())),
    };
    let held = Held {
        choice: Some(Choice::Text("hush".into())),
        ..Held::default()
    };
    let id = ControlId {
        place: Place::View("Vhush".into()),
        attachment: None,
        key: ControlKey::LegacyAt(0),
    };
    let users = Choice::Users(ids(&["Uhush"]));
    let out = format!("{input:?} {held:?} {id:?} {users:?}");
    assert!(!out.contains("hush"), "{out}");
    assert!(out.contains("Text"), "{out}");
}

#[test]
fn a_press_flips_a_checkbox_and_moves_a_radio() {
    let pressed = |kind: &str, chosen: &[&str], at: usize| {
        let option = |v: &str| json!({"text": plain(v), "value": v});
        let mut element = json!({"type": kind, "action_id": "a",
            "options": [option("a"), option("b")]});
        let picks: Vec<_> = chosen.iter().map(|v| option(v)).collect();
        match kind {
            "radio_buttons" => element["initial_option"] = picks[0].clone(),
            _ => element["initial_options"] = picks.into(),
        }
        let e = self::element(kind, element);
        let c = drawn(&e, None, false);
        let choice = c.pressed(OptionKey::Own(at));
        c.sends(&choice).then_some(choice)
    };
    let list = |l: &[usize]| {
        Some(Choice::Options(
            l.iter().map(|i| OptionKey::Own(*i)).collect(),
        ))
    };
    assert_eq!(pressed("checkboxes", &["a"], 1), list(&[0, 1]));
    assert_eq!(pressed("checkboxes", &["a"], 0), list(&[]));
    assert_eq!(pressed("radio_buttons", &["a"], 1), list(&[1]));
    assert_eq!(pressed("radio_buttons", &["a"], 0), None);
}

#[test]
fn a_date_leaves_out_the_year_it_is_for_you() {
    let now = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().to_utc();
    let eve = now("2026-12-31T23:30:00Z");
    assert_eq!(date_text_at(day(2027, 1, 2), TZ, eve), "Jan 2nd");
    assert_eq!(date_text_at(day(2026, 12, 30), TZ, eve), "Dec 30th, 2026");
    let (west, first) = (Tz::America__New_York, now("2027-01-01T02:00:00Z"));
    assert_eq!(date_text_at(day(2026, 12, 30), west, first), "Dec 30th");
}

#[test]
fn a_control_says_what_it_shows_and_sends() {
    let options = json!([opt("a"), opt("b")]);
    let multi = |initial: Value| {
        let v =
            json!({"options": options, "initial_options": initial, "placeholder": plain("Pick")});
        element("multi_static_select", v)
    };
    assert_eq!(drawn(&multi(json!([])), None, false).shown(), "Pick");
    let e = multi(options.clone());
    let c = drawn(&e, None, false);
    assert_eq!(c.shown(), "A, B");
    // The order does not count.
    assert!(!c.sends(&own(&[1, 0])) && c.sends(&own(&[0])) && c.sends(&Choice::Cleared));
    let mut held = Held {
        choice: Some(own(&[0])),
        ..Held::default()
    };
    assert!(!drawn(&e, Some(&held), false).sends(&own(&[0])));
    held.unsent = true;
    assert!(drawn(&e, Some(&held), false).sends(&own(&[0])));

    // These only act, so the same one goes each time.
    let button = element("button", json!({"text": plain("Go")}));
    assert!(drawn(&button, None, false).sends(&Choice::Press));
    let more = element("overflow", json!({"options": options}));
    assert!(drawn(&more, None, false).sends(&own(&[0])));
}

#[test]
fn a_menu_without_options_is_off() {
    let empty = element("static_select", json!({"options": []}));
    assert!(!drawn(&empty, None, false).enabled);
    let searched = element("external_select", json!({}));
    assert!(drawn(&searched, None, false).enabled);
}
