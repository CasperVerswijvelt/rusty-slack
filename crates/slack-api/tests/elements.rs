//! Controls of app messages: every element type from a fixture with invented ids.

mod common;

use common::fixture;
use serde_json::Value;
use slack_api::{
    Block, ControlInfo, ConversationFilter, Element, ElementOption, Message, OptionGroup,
    PickerKind, Picks, SelectElement, SelectSource,
};

fn json() -> Value {
    serde_json::from_str(&fixture("elements_message.json")).unwrap()
}

fn message() -> Message {
    serde_json::from_value(json()).unwrap()
}

/// The controls of the fixture's `actions` block.
fn actions(blocks: &[Block]) -> &[Element] {
    blocks
        .iter()
        .find_map(|b| match b {
            Block::Actions { elements } => Some(elements.as_slice()),
            _ => None,
        })
        .expect("an actions block")
}

fn info(e: &Element) -> Option<&ControlInfo> {
    match e {
        Element::Button(e) => Some(&e.info),
        Element::Select(e) => Some(&e.info),
        Element::Overflow(e) => Some(&e.info),
        Element::Picker(e) => Some(&e.info),
        Element::Choices(e) => Some(&e.info),
        Element::Unsupported { .. } => None,
    }
}

fn find<'a>(list: &'a [Element], action: &str) -> &'a Element {
    list.iter()
        .find(|e| info(e).is_some_and(|i| i.action_id.as_deref() == Some(action)))
        .unwrap_or_else(|| panic!("no {action}"))
}

fn select<'a>(list: &'a [Element], action: &str) -> &'a SelectElement {
    match find(list, action) {
        Element::Select(s) => s,
        e => panic!("{e:?}"),
    }
}

fn labels(list: &[ElementOption]) -> Vec<&str> {
    list.iter().map(|o| o.text.text.as_str()).collect()
}

/// The initial choice as labels or ids.
fn picked(p: &Picks) -> Vec<&str> {
    match p {
        Picks::Options(list) => labels(list),
        Picks::Ids(ids) => ids.iter().map(String::as_str).collect(),
    }
}

fn groups(list: &[OptionGroup]) -> Vec<(Option<&str>, Vec<&str>)> {
    list.iter()
        .map(|g| {
            (
                g.label.as_ref().map(|l| l.text.as_str()),
                labels(&g.options),
            )
        })
        .collect()
}

#[test]
fn every_select_parses_with_its_source_and_initial_choice() {
    let m = message();
    let blocks = m.blocks.unwrap();
    let list = actions(&blocks);
    let external = |min_query_length| SelectSource::External { min_query_length };
    let filter = ConversationFilter {
        include: vec!["im".into(), "public".into()],
        exclude_external: false,
        exclude_bots: true,
    };
    let conversations = |filter| SelectSource::Conversations { filter };
    let want = [
        ("static", false, SelectSource::Static, vec!["High"]),
        ("external", false, external(1), vec!["Ticket 7"]),
        (
            "conversation",
            false,
            conversations(Some(filter)),
            vec!["C1"],
        ),
        ("channel", false, SelectSource::Channels, vec!["C2"]),
        ("multi_static", true, SelectSource::Static, vec!["B"]),
        ("multi_external", true, external(3), vec!["Ticket 8"]),
        ("multi_user", true, SelectSource::Users, vec!["U1", "U2"]),
        (
            "multi_conversation",
            true,
            conversations(None),
            vec!["C1", "D1"],
        ),
        ("multi_channel", true, SelectSource::Channels, vec!["C2"]),
    ];
    for (action, multi, source, initial) in want {
        let s = select(list, action);
        assert_eq!((s.multi, &s.source), (multi, &source), "{action}");
        assert_eq!(picked(&s.initial), initial, "{action}");
    }
    assert_eq!(select(list, "multi_static").max_selected, Some(2));
    // A section's accessory carries its block's id too.
    let Block::Section {
        accessory: Some(Element::Select(s)),
        ..
    } = &blocks[0]
    else {
        panic!("{:?}", blocks[0])
    };
    assert_eq!(
        (&s.source, picked(&s.initial)),
        (&SelectSource::Users, vec!["U1"])
    );
    assert_eq!(s.info.block_id.as_deref(), Some("sec"));
    assert_eq!(s.placeholder.as_ref().unwrap().text, "Choose");
}

#[test]
fn pickers_choices_and_overflow_parse_with_their_initial_choice() {
    let blocks = message().blocks.unwrap();
    let list = actions(&blocks);
    for (action, kind, initial) in [
        ("date", PickerKind::Date, "2026-12-24"),
        ("time", PickerKind::Time, "09:30"),
        ("datetime", PickerKind::DateTime, "1796000000"),
    ] {
        let Element::Picker(p) = find(list, action) else {
            panic!("{action}")
        };
        assert_eq!((p.kind, p.initial.as_deref()), (kind, Some(initial)));
    }
    for (action, radio, initial) in [("checks", false, "*Log* it"), ("radio", true, "No")] {
        let Element::Choices(c) = find(list, action) else {
            panic!("{action}")
        };
        assert_eq!((c.radio, labels(&c.initial)), (radio, vec![initial]));
        assert_eq!(c.options.len(), 2);
    }
    assert!(
        matches!(find(list, "overflow"), Element::Overflow(o) if labels(&o.options) == ["Mute"])
    );
}

#[test]
fn option_groups_keep_their_order_headings_and_descriptions() {
    let blocks = message().blocks.unwrap();
    let s = select(actions(&blocks), "static");
    assert_eq!(
        groups(&s.groups),
        [
            (Some("Loud"), vec!["High", "Mid"]),
            (Some("Quiet"), vec!["Low"])
        ]
    );
    let description = s.groups[0].options[0].description.as_ref();
    assert_eq!(description.unwrap().text, "Pages");
    let confirm = s.info.confirm.as_ref().unwrap();
    assert_eq!(confirm.title.as_deref(), Some("Sure?"));
}

#[test]
fn a_rich_text_option_label_survives() {
    let sent = json();
    let blocks = message().blocks.unwrap();
    let Element::Choices(c) = find(actions(&blocks), "checks") else {
        panic!("checkboxes")
    };
    assert_eq!(c.options[0].text.text, "Tell everyone:wave:");
    // The option is echoed as received, not rebuilt from its label.
    let raw: Value = serde_json::from_str(&c.options[0].raw.0).unwrap();
    let checks = sent["blocks"][1]["elements"].as_array().unwrap();
    let checks = checks.iter().find(|e| e["action_id"] == "checks").unwrap();
    assert_eq!(raw, checks["options"][0]);
}

/// Every control keeps its raw JSON and its block; a link button has no raw, and an element not
/// handled here keeps only its label.
#[test]
fn elements_keep_their_raw_json() {
    let sent = json();
    let blocks = message().blocks.unwrap();
    let sent = sent["blocks"][1]["elements"].as_array().unwrap();
    let list = actions(&blocks);
    assert_eq!(sent.len(), list.len());
    for (sent, e) in sent.iter().zip(list) {
        if sent["type"] == "workflow_button" {
            assert!(matches!(e, Element::Unsupported { label } if label.text == "Start"));
            continue;
        }
        let i = info(e).unwrap_or_else(|| panic!("{sent}"));
        assert_eq!(i.block_id.as_deref(), Some("act"));
        let raw = i.raw.as_ref().map(|r| serde_json::from_str(&r.0).unwrap());
        let want = (sent["action_id"] != "docs").then(|| sent.clone());
        assert_eq!(raw, want);
    }
}

#[test]
fn legacy_actions_parse_as_buttons_and_selects() {
    let a = &message().attachments.unwrap()[0];
    assert_eq!(a.bot_id.as_deref(), Some("B0OLD"));
    assert_eq!(a.app_id.as_deref(), Some("A0OLD"));
    assert_eq!(a.callback_id.as_deref(), Some("ticket"));
    let list = actions(&a.blocks);
    for (e, (id, name)) in list.iter().zip([
        ("1", "close"),
        ("2", "who"),
        ("3", "find"),
        ("4", "size"),
        ("5", "open"),
    ]) {
        let i = info(e).unwrap();
        let ids = i.legacy.as_ref().unwrap();
        assert_eq!(ids.callback_id.as_deref(), Some("ticket"));
        // Its position: the attachment has no id.
        assert_eq!(ids.attachment_id, 1);
        assert_eq!(
            (ids.id.as_deref(), ids.name.as_deref()),
            (Some(id), Some(name))
        );
        assert_eq!(i.raw.is_some(), name != "open");
    }
    let Element::Button(b) = &list[0] else {
        panic!("{:?}", list[0])
    };
    assert_eq!(b.value.as_ref().unwrap().0, "7");
    let confirm = b.info.confirm.as_ref().unwrap();
    assert_eq!(confirm.text.as_ref().unwrap().text, "For good.");
    assert_eq!(confirm.confirm.as_deref(), Some("Close"));
    assert_eq!(confirm.deny.as_deref(), Some("Cancel"));
    let menus: Vec<&SelectElement> = list[1..4]
        .iter()
        .map(|e| match e {
            Element::Select(s) => &**s,
            e => panic!("{e:?}"),
        })
        .collect();
    assert_eq!(menus[0].source, SelectSource::Users);
    assert_eq!(picked(&menus[0].initial), ["U1"]);
    let min_query_length = 1;
    assert_eq!(menus[1].source, SelectSource::External { min_query_length });
    assert_eq!(
        groups(&menus[2].groups),
        [(Some("Small"), vec!["XS"]), (Some("Large"), vec!["XL"])]
    );
    assert_eq!(picked(&menus[2].initial), ["XL"]);
}

#[test]
fn a_message_names_its_bots_team_and_workflow_step() {
    let m = message();
    assert_eq!(m.bot_team_id.as_deref(), Some("T0FORMS"));
    assert_eq!(m.function_execution_id.as_deref(), Some("Fx0STEP"));
}

/// An empty or null `url` is no link: the button still tells the app.
#[test]
fn a_button_without_a_real_url_can_be_pressed() {
    for url in [Value::Null, "".into()] {
        let v = serde_json::json!({"type": "button", "action_id": "a", "text": "Go", "url": url});
        let Element::Button(b) = Element::from_value(&v, Some("b".into())) else {
            panic!("{v}")
        };
        assert!(b.url.is_none() && b.info.raw.is_some(), "{v}");
    }
}

#[test]
fn an_option_named_by_a_mention_survives() {
    let label = |node: Value| {
        let section = serde_json::json!({"type": "rich_text_section", "elements": [node]});
        let text = serde_json::json!({"type": "rich_text", "elements": [section]});
        let v = serde_json::json!({"type": "checkboxes", "action_id": "a",
            "options": [{"text": text, "value": "v"}]});
        match Element::from_value(&v, Some("b".into())) {
            Element::Choices(c) => c.options[0].text.text.clone(),
            e => panic!("{e:?}"),
        }
    };
    let json = |v: &str| serde_json::from_str(v).unwrap();
    assert_eq!(label(json(r#"{"type":"user","user_id":"U1"}"#)), "@user");
    assert_eq!(
        label(json(r#"{"type":"channel","channel_id":"C1"}"#)),
        "#channel"
    );
    assert_eq!(
        label(json(r#"{"type":"usergroup","usergroup_id":"S1"}"#)),
        "@group"
    );
    assert_eq!(
        label(json(r#"{"type":"broadcast","range":"here"}"#)),
        "@here"
    );
}
