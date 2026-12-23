//! The fields of a dialog: rows, checks, what is sent and what an update keeps.

use super::*;
use crate::BlockRow;
use crate::interact::control::Kind;

fn limits(min: Option<u32>, max: Option<u32>) -> TextInputKind {
    TextInputKind::Plain {
        multiline: true,
        min_length: min,
        max_length: max,
    }
}

fn number(decimal: bool, min: &str, max: &str) -> TextInputKind {
    let limit = |s: &str| (!s.is_empty()).then(|| s.to_string());
    TextInputKind::Number {
        decimal,
        min: limit(min),
        max: limit(max),
    }
}

/// The error a submit gives for the only field, holding `t`.
fn error(kind: &TextInputKind, t: &str) -> Option<String> {
    let mut d = with(view("V1", vec![typed("q", kind.clone(), None)]));
    assert!(d.input(&id("V1", "q"), text(t)));
    let sent = d.submit(token("s")).is_ok();
    let error = input(&d, 0).error;
    assert_eq!(sent, error.is_none(), "{t}");
    error
}

#[test]
fn a_view_becomes_rows() {
    let mut v = view("V1", vec![]);
    let button = json!({"type": "button", "action_id": "a", "text": plain("Go"), "value": "g"});
    let rich: slack_api::RichTextBlock = serde_json::from_value(json!({
        "type": "rich_text", "elements": [{"type": "rich_text_section", "elements": [
            {"type": "text", "text": "a < b", "style": {"bold": true}}]}]}))
    .unwrap();
    v.blocks = vec![
        content(json!({"type": "header", "text": plain("Hello")})),
        content(
            json!({"type": "section", "block_id": "s", "text": plain("Pick"),
            "accessory": {"type": "static_select", "action_id": "a", "options": options(&["x"])}}),
        ),
        content(json!({"type": "actions", "block_id": "b", "elements": [button]})),
        ViewBlock::RichText(rich),
        ViewBlock::Block(slack_api::Block::Other),
        ViewBlock::Input(InputBlock {
            hint: Some("Short".into()),
            ..optional(typed("q", LINE, Some("Soup")))
        }),
    ];
    let d = with(v);
    let v = drawn(&d);
    let [
        DialogRow::Block(BlockRow::Header(_)),
        DialogRow::Section { section, accessory },
        DialogRow::Controls(buttons),
        DialogRow::Text(rich),
        DialogRow::Input(field),
    ] = v.rows.as_slice()
    else {
        panic!("{v:?}")
    };
    assert!(matches!(
        section,
        BlockRow::Section {
            accessory: None,
            ..
        }
    ));
    assert_eq!(accessory.id, Some(id("V1", "s")));
    assert!(accessory.enabled && matches!(accessory.kind, Kind::Menu { .. }));
    assert_eq!(buttons[0].id, Some(id("V1", "b")));
    assert!(matches!(&rich[..], [Span::Text { text, style }] if text == "a < b" && style.bold));
    assert_eq!(
        (field.label.as_str(), field.mark),
        ("q", Some("(optional)"))
    );
    assert_eq!(field.hint.as_deref(), Some("Short"));
    assert_eq!(value(&d, 4), "Soup");
    assert_eq!(
        (v.submit.as_deref(), v.close.as_str()),
        (Some("Submit"), "Cancel")
    );
    assert!(v.submit_enabled);

    let v = drawn(&with(view("V1", vec![])));
    assert_eq!((v.submit, v.close.as_str()), (None, "Close"));
}

#[test]
fn a_required_field_must_be_filled_in() {
    let menu = json!({"options": options(&["x", "y"])});
    let mut d = with(view(
        "V1",
        vec![
            optional(typed("free", limits(Some(3), None), None)),
            typed("name", LINE, None),
            chosen("boxes", "checkboxes", menu.clone()),
            chosen("menu", "static_select", menu),
        ],
    ));
    // Spaces are no answer, and unticking all is none either.
    d.input(&id("V1", "name"), text("  "));
    d.input(&id("V1", "boxes"), own(&[]));
    let first = Some(id("V1", "name"));
    assert_eq!(
        d.submit(token("s")),
        Err(Refused::Fields {
            first: first.clone()
        })
    );
    assert_eq!(drawn(&d).first_error, first);
    let errors = |d: &Dialogs| [0, 1, 2, 3].map(|i| input(d, i).error.is_some());
    assert_eq!(errors(&d), [false, true, true, true]);
    assert_eq!(input(&d, 1).error.as_deref(), Some("Fill this in"));

    d.input(&id("V1", "name"), text("Ana"));
    assert_eq!(errors(&d), [false, false, true, true]);
    d.input(&id("V1", "boxes"), own(&[1]));
    d.input(&id("V1", "menu"), own(&[0]));
    let sent = values(&send(&mut d));
    assert_eq!(sent["free"]["a"]["value"], Value::Null);
    assert_eq!(sent["name"]["a"]["value"], "Ana");
    assert_eq!(sent["boxes"]["a"]["selected_options"][0]["value"], "y");
    assert_eq!(sent["menu"]["a"]["selected_option"]["value"], "x");
}

#[test]
fn texts_are_checked_against_their_limits() {
    let says = |kind: &TextInputKind, t: &str, want: &str| {
        assert_eq!(error(kind, t).as_deref(), Some(want), "{t}");
    };
    let short = limits(Some(3), Some(5));
    // Only what is sent counts, in characters.
    says(&short, " ab ", "Use at least 3 characters");
    says(&short, "abcdef", "Use at most 5 characters");
    assert_eq!(error(&short, " ééééé "), None);
    says(&limits(None, Some(1)), "ab", "Use at most 1 character");

    let whole = number(false, "-2", "20");
    for t in ["1.5", "2.0", "ten", "1e3", "-", "+4"] {
        says(&whole, t, "Enter a whole number");
    }
    says(&whole, "-3", "Enter -2 or more");
    says(&whole, "100", "Enter 20 or less");
    for t in ["-2", "-1", "0", "9", "020"] {
        assert_eq!(error(&whole, t), None, "{t}");
    }
    let decimal = number(true, "0.5", "9007199254740993");
    says(&decimal, "1,5", "Enter a number, such as 12 or 1.5");
    says(&decimal, "0.49", "Enter 0.5 or more");
    // One too many, and the same number as a float.
    says(
        &decimal,
        "9007199254740993.1",
        "Enter 9007199254740993 or less",
    );
    for t in ["0.5", "0.50", "0.51", "9007199254740993.0"] {
        assert_eq!(error(&decimal, t), None, "{t}");
    }

    for t in [
        "ana",
        "ana@",
        "@example.com",
        "ana@example",
        "a b@example.com",
        "a@b@c.com",
    ] {
        assert!(error(&TextInputKind::Email, t).is_some(), "{t}");
    }
    assert_eq!(error(&TextInputKind::Email, "ana+x@mail.example.com"), None);
    for t in [
        "example.com",
        "https://",
        "https://a b.com",
        "javascript:alert(1)",
    ] {
        assert!(error(&TextInputKind::Url, t).is_some(), "{t}");
    }
    assert_eq!(
        error(&TextInputKind::Url, "HTTPS://example.com/a?b=c"),
        None
    );
}

#[test]
fn a_multi_menu_keeps_to_its_maximum() {
    let menu = json!({"options": options(&["x", "y", "z"]), "max_selected_items": 2});
    let mut d = with(view("V1", vec![chosen("m", "multi_static_select", menu)]));
    d.input(&id("V1", "m"), own(&[0, 1, 2]));
    assert!(d.submit(token("s")).is_err());
    assert_eq!(input(&d, 0).error.as_deref(), Some("Choose at most 2"));
    d.input(&id("V1", "m"), own(&[0, 2]));
    send(&mut d);
}

#[test]
fn clearing_an_optional_field_sends_nothing_in_it() {
    let one = json!({"options": options(&["x"]), "initial_option": options(&["x"])[0]});
    let many = json!({"options": options(&["x"]), "initial_options": options(&["x"])});
    let mut d = with(view(
        "V1",
        vec![
            optional(typed("t", LINE, Some("Soup"))),
            optional(chosen("one", "static_select", one.clone())),
            optional(chosen("many", "multi_static_select", many.clone())),
            optional(chosen(
                "day",
                "datepicker",
                json!({"initial_date": "2031-01-02"}),
            )),
            chosen("must", "static_select", one),
            chosen("some", "multi_static_select", many.clone()),
        ],
    ));
    for (i, block) in ["t", "one", "many", "day"].iter().enumerate() {
        assert!(input(&d, i).can_clear, "{block}");
        assert!(d.input(&id("V1", block), Choice::Cleared), "{block}");
        assert!(!input(&d, i).can_clear, "{block}");
    }
    assert!(!input(&d, 4).can_clear);
    assert!(!d.input(&id("V1", "must"), Choice::Cleared));
    // The last pick of many can go: the submit then asks for one.
    assert!(d.input(&id("V1", "some"), Choice::Cleared));
    assert!(d.submit(token("s")).is_err());
    d.input(&id("V1", "some"), own(&[0]));
    let sent = values(&send(&mut d));
    assert_eq!(sent["t"]["a"]["value"], Value::Null);
    assert_eq!(sent["one"]["a"]["selected_option"], Value::Null);
    assert_eq!(sent["many"]["a"]["selected_options"], json!([]));
    assert_eq!(sent["day"]["a"]["selected_date"], Value::Null);
    assert_eq!(sent["must"]["a"]["selected_option"]["value"], "x");
}

#[test]
fn the_apps_errors_land_on_their_field_or_on_top() {
    let mut d = with(view(
        "V1",
        vec![typed("a", LINE, Some("1")), typed("b", LINE, Some("2"))],
    ));
    let s = send(&mut d);
    let errors =
        [("b", "Taken"), ("gone", "Closed today")].map(|(b, t)| (b.to_string(), t.to_string()));
    assert!(d.submitted(s.number, SubmitReply::Errors(errors.into())));
    let v = drawn(&d);
    assert_eq!(v.phase, Phase::Ready);
    assert_eq!(v.error.as_deref(), Some("Closed today"));
    assert_eq!(v.first_error, Some(id("V1", "b")));
    assert_eq!(input(&d, 0).error, None);
    assert_eq!(input(&d, 1).error.as_deref(), Some("Taken"));
    // They do not stand in the way of the next try.
    d.input(&id("V1", "b"), text("3"));
    assert_eq!(values(&send(&mut d))["b"]["a"]["value"], "3");
    assert_eq!(drawn(&d).error, None);
}

#[test]
fn a_submit_goes_out_once_and_a_failure_keeps_the_input() {
    let mut d = with(view("V1", vec![typed("q", LINE, None)]));
    d.input(&id("V1", "q"), text("Soup"));
    let s = send(&mut d);
    assert_eq!(d.submit(token("s2")), Err(Refused::NotNow));
    assert!(!d.input(&id("V1", "q"), text("Late")));
    assert!(!drawn(&d).submit_enabled);

    assert!(d.failed(s.number, "The app didn't respond"));
    let v = drawn(&d);
    assert_eq!(v.phase, Phase::Failed("The app didn't respond".into()));
    assert!(v.submit_enabled);
    assert_eq!(value(&d, 0), "Soup");
    let again = send(&mut d);
    // The first answer comes after all: it is not the one waited for.
    assert!(!d.submitted(s.number, SubmitReply::Close));
    assert!(d.submitted(again.number, SubmitReply::Close));
}

#[test]
fn a_required_field_that_is_not_supported_blocks_the_submit() {
    let file = || field("file", InputElement::Unsupported);
    let mut d = with(view("V1", vec![typed("q", LINE, Some("x")), file()]));
    let v = drawn(&d);
    assert!(!v.submit_enabled);
    assert!(v.error.unwrap().contains("can't be filled in here"));
    assert_eq!(d.submit(token("s")), Err(Refused::Fields { first: None }));
    assert!(input(&d, 1).error.is_some());

    let mut d = with(view("V1", vec![optional(file())]));
    assert!(drawn(&d).submit_enabled && drawn(&d).error.is_none());
    assert_eq!(values(&send(&mut d)), json!({}));
}

#[test]
fn a_disabled_submit_waits_for_a_first_input() {
    let v = View {
        submit_disabled: true,
        ..view("V1", vec![optional(typed("q", LINE, None))])
    };
    let mut d = with(v);
    assert_eq!(d.submit(token("s")), Err(Refused::NotNow));
    d.input(&id("V1", "q"), text(" "));
    assert!(!drawn(&d).submit_enabled);
    d.input(&id("V1", "q"), text("x"));
    assert!(drawn(&d).submit_enabled);
    send(&mut d);
}

#[test]
fn an_update_keeps_what_was_typed_where_the_ids_match() {
    let form = |initial: &str, fruit: &[&str]| {
        let menu = json!({"options": options(fruit)});
        view(
            "V1",
            vec![
                typed("typed", LINE, Some(initial)),
                typed("untouched", LINE, Some(initial)),
                chosen("one", "static_select", menu.clone()),
                chosen("many", "checkboxes", menu),
            ],
        )
    };
    let mut d = with(form("old", &["apple", "pear", "plum"]));
    d.input(&id("V1", "typed"), text("mine"));
    d.input(&id("V1", "one"), own(&[1]));
    d.input(&id("V1", "many"), own(&[0, 2]));
    // Same places, other options: a choice follows its option, not its position.
    d.updated(&updated(form("new", &["plum", "fig", "pear"])));
    assert_eq!((value(&d, 0), value(&d, 1)), ("mine".into(), "new".into()));
    assert_eq!(picked(&d, 2), ["PEAR"]);
    assert_eq!(picked(&d, 3), ["PLUM"]);
    d.updated(&updated(form("new", &["fig"])));
    assert!(picked(&d, 2).is_empty() && picked(&d, 3).is_empty());

    // Another action, or another kind of element, takes the new initial value.
    let mut other = form("new", &["fig"]);
    if let ViewBlock::Input(InputBlock {
        element: InputElement::Text(t),
        ..
    }) = &mut other.blocks[0]
    {
        t.action_id = "b".into();
    }
    d.input(&id("V1", "one"), own(&[0]));
    let day = chosen("one", "datepicker", json!({"initial_date": "2031-01-02"}));
    other.blocks[2] = ViewBlock::Input(day);
    d.updated(&updated(other));
    assert_eq!(value(&d, 0), "new");
    assert_eq!(picked(&d, 2).len(), 1);
    let sent = values(&send_filled(&mut d));
    assert_eq!(sent["one"]["a"]["selected_date"], "2031-01-02");

    // An update as the answer to a submit keeps it too, under the new view's id.
    let mut d = with(form("old", &["fig"]));
    d.input(&id("V1", "typed"), text("mine"));
    d.input(&id("V1", "one"), own(&[0]));
    let s = send_filled(&mut d);
    let next = View {
        id: "V2".into(),
        ..form("new", &["fig"])
    };
    d.submitted(s.number, SubmitReply::Update(Box::new(next)));
    assert_eq!(value(&d, 0), "mine");
    assert!(d.input(&id("V2", "typed"), text("more")));
    assert!(!d.input(&id("V1", "typed"), text("old view")));
}

/// Submits after ticking the first box.
fn send_filled(d: &mut Dialogs) -> Submission {
    assert!(d.input(&id("V1", "many"), own(&[0])));
    send(d)
}

#[test]
fn only_controls_that_act_at_once_tell_the_app() {
    let button = json!({"type": "button", "action_id": "a", "text": plain("Go"), "value": "g"});
    let mut v = view(
        "V1",
        vec![
            typed("quiet", LINE, Some("typed")),
            InputBlock {
                dispatch_action: true,
                ..chosen("live", "static_select", json!({"options": options(&["x"])}))
            },
        ],
    );
    v.blocks.push(content(
        json!({"type": "actions", "block_id": "b", "elements": [button]}),
    ));
    let mut d = with(v);
    let act =
        |d: &Dialogs, block: &str, c: Choice| d.action(&id("V1", block), &c, "T1", token("p"));
    assert_eq!(act(&d, "quiet", text("x")), None);
    assert!(!d.input(&id("V1", "b"), Choice::Press));
    assert!(d.input(&id("V1", "live"), own(&[0])));
    let call = act(&d, "live", own(&[0])).unwrap();
    let action: Value = serde_json::from_str(&call.action.0).unwrap();
    assert_eq!(action["selected_option"]["value"], "x");
    let call = act(&d, "b", Choice::Press).unwrap();
    assert_eq!(
        (call.app.bot_id.as_str(), call.app.team_id.as_str()),
        ("B1", "T1")
    );
    let state: Value = serde_json::from_str(&call.state.0).unwrap();
    assert_eq!(state["values"]["quiet"]["a"]["value"], "typed");
    assert_eq!(
        state["values"]["live"]["a"]["selected_option"]["value"],
        "x"
    );
    assert!(state["values"].get("b").is_none());
}

#[test]
fn debug_shows_no_input() {
    let secret = "secret";
    let menu = json!({"options": options(&[secret]), "initial_option": options(&[secret])[0]});
    let mut d = with(view(
        "Vsecret",
        vec![
            typed("q", LINE, Some(secret)),
            chosen("m", "static_select", menu),
        ],
    ));
    d.input(&id("Vsecret", "q"), text("secret text"));
    let s = send(&mut d);
    let mut seen = format!("{d:?} {:?} {s:?}", drawn(&d));
    let errors = [("q", "secret text is taken"), ("x", "secret")];
    let errors = errors.map(|(b, t)| (b.to_string(), t.to_string()));
    d.submitted(s.number, SubmitReply::Errors(errors.into()));
    seen += &format!("{d:?} {:?} {:?}", drawn(&d), input(&d, 0));
    let s = send(&mut d);
    d.failed(s.number, secret);
    d.input(&id("Vsecret", "q"), text(""));
    let refused = d.submit(token("secret"));
    seen += &format!(
        "{d:?} {:?} {refused:?} {:?}",
        drawn(&d),
        Change::Fetch(secret.into(), 1)
    );
    assert!(!seen.to_lowercase().contains(secret), "{seen}");
}

/// An external menu never lists its options: those the app preselected are only among its
/// initial ones.
#[test]
fn an_update_keeps_the_preselected_options_of_a_searched_menu() {
    let menu = |initial: Value| {
        let mut extra = json!({"min_query_length": 1});
        if !initial.is_null() {
            extra["initial_options"] = initial;
        }
        view("V1", vec![chosen("m", "multi_external_select", extra)])
    };
    let mut d = with(menu(options(&["a", "b", "c"])));
    let kept = Choice::Options(vec![OptionKey::Initial(0), OptionKey::Initial(2)]);
    assert!(d.input(&id("V1", "m"), kept));
    for initial in [Value::Null, options(&["x"]), options(&["c"]), Value::Null] {
        d.updated(&updated(menu(initial)));
        assert_eq!(picked(&d, 0), ["A", "C"]);
    }
    let sent = values(&send(&mut d));
    let sent = sent["m"]["a"]["selected_options"].as_array().unwrap();
    let sent: Vec<_> = sent.iter().map(|o| &o["value"]).collect();
    assert_eq!(sent, ["a", "c"]);
}

#[test]
fn a_field_says_whether_it_tells_the_app_at_once() {
    let mut told = typed("told", LINE, None);
    told.dispatch_action = true;
    let d = with(view("V1", vec![told, typed("kept", LINE, None)]));
    assert!(input(&d, 0).reports);
    assert!(!input(&d, 1).reports);
}
