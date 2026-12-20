//! The rich composer: marks, blocks and the strip drive a `Doc`, which is what Send and the inline
//! edit hand to core. Headless, on demo data.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc, DocBlock, Inline, Style};
use std::sync::Arc;
use support::{channel, demo_runtime, demo_state, info, launch, press, settle, type_text};

const CMD_SHIFT: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

fn text(t: &str, style: Style) -> Inline {
    Inline::Text {
        text: t.into(),
        style,
    }
}

fn bold() -> Style {
    Style {
        bold: true,
        ..Style::default()
    }
}

fn para(inlines: Vec<Inline>) -> DocBlock {
    DocBlock::Paragraph(inlines)
}

fn select_all(rt: &mut Runtime<State>) {
    press(rt, Key::Command('a'), Mods::CMD);
}

#[test]
fn bold_shortcut_marks_selection() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello");
    select_all(&mut rt);
    press(&mut rt, Key::Command('b'), Mods::CMD);
    assert_eq!(
        rt.state.composer_doc(),
        Doc {
            blocks: vec![para(vec![text("hello", bold())])]
        }
    );
    // A strike through the shortcut table joins it.
    press(&mut rt, Key::Command('x'), CMD_SHIFT);
    let strike = Style {
        strike: true,
        ..bold()
    };
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![text("hello", strike)])]
    );
}

#[test]
fn strip_button_shows_active_mark() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello");
    select_all(&mut rt);
    let on = |rt: &Runtime<State>, name: &str| {
        info(rt, &format!("format-{name}-on")).expect(name).opacity
    };
    assert_eq!(on(&rt, "bold"), 0.0, "nothing is bold yet");

    rt.click("format-bold");
    settle(&mut rt);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![text("hello", bold())])]
    );
    assert_eq!(on(&rt, "bold"), 1.0, "bold shows active");
    assert_eq!(on(&rt, "italic"), 0.0, "italic does not");
    // The typing focus stays in the field.
    assert_eq!(support::focused_key(&rt).as_deref(), Some("composer-input"));

    rt.click("format-bold");
    settle(&mut rt);
    assert_eq!(on(&rt, "bold"), 0.0);
}

#[test]
fn bullet_shortcut_makes_list() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "item");
    press(&mut rt, Key::Command('8'), CMD_SHIFT);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![DocBlock::List {
            ordered: false,
            indent: 0,
            offset: 0,
            border: false,
            items: vec![vec![text("item", Style::default())]],
        }]
    );
    // Quote and ordered list use their own chords.
    press(&mut rt, Key::Command('9'), CMD_SHIFT);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![DocBlock::Quote(vec![text("item", Style::default())])]
    );
}

#[test]
fn aa_hides_strip() {
    let mut rt = demo_runtime();
    assert!(support::has_key(&rt, "format-bold"));
    rt.click("composer-aa");
    settle(&mut rt);
    assert!(!support::has_key(&rt, "format-bold"), "strip hidden");
    // The state is kept for the run: another composer opens without it.
    rt.click("composer-aa");
    settle(&mut rt);
    assert!(support::has_key(&rt, "format-bold"), "strip shown again");
}

#[test]
fn send_sends_doc_with_marks() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hi");
    select_all(&mut rt);
    press(&mut rt, Key::Command('b'), Mods::CMD);
    press(&mut rt, Key::End, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SendDoc {
            conversation: channel(&rt),
            thread: None,
            doc: Doc {
                blocks: vec![para(vec![text("hi", bold())])]
            },
            broadcast: false,
        }]
    );
    assert_eq!(rt.state.composer_text(), "");
}

/// A demo state whose newest message is yours, with `doc` as its edit document.
fn state_with_own(doc: &Doc) -> State {
    let mut state = demo_state();
    state.edit_view(|v| {
        let n = v.messages.len();
        let own = Arc::make_mut(&mut v.messages[n - 1]);
        own.is_own = true;
        own.edit_text = Some("ignored".into());
        own.edit_doc = Some(doc.clone());
        v.last_own_ts = Some(own.ts.clone());
    });
    state
}

#[test]
fn edit_field_loads_rich_message() {
    let doc = Doc {
        blocks: vec![
            para(vec![
                text("so ", Style::default()),
                text("bold", bold()),
                Inline::Link {
                    url: "https://example.com".into(),
                    text: Some(" link".into()),
                    style: Style::default(),
                },
            ]),
            DocBlock::List {
                ordered: true,
                indent: 0,
                offset: 0,
                border: false,
                items: vec![vec![text("one", Style::default())]],
            },
            DocBlock::Quote(vec![text("said", Style::default())]),
        ],
    };
    let mut rt = launch(state_with_own(&doc), true);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    assert!(rt.state.editing().is_some());
    assert_eq!(rt.state.edit_field_doc(), Some(doc.clone()));
    assert_eq!(rt.state.edit_field_text(), Some("so bold link\none\nsaid"));

    // Saving it unchanged sends nothing; a change sends the document. (Enter in a list or quote
    // line is Rune's own: a new line.)
    rt.click("edit-save");
    settle(&mut rt);
    assert!(rt.state.editing().is_none());
    assert!(rt.state.sent_commands().is_empty());
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    assert!(rt.state.editing().is_some());
    press(&mut rt, Key::Backspace, Mods::NONE);
    rt.click("edit-save");
    settle(&mut rt);
    let Some(Command::EditDoc { doc: sent, .. }) = rt.state.sent_commands().first() else {
        panic!("an EditDoc was sent: {:?}", rt.state.sent_commands());
    };
    assert_eq!(sent.blocks[0], doc.blocks[0]);
    assert_eq!(
        sent.blocks[2],
        DocBlock::Quote(vec![text("sai", Style::default())])
    );
}

#[test]
fn apply_markdown_converts_field() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "*hi* there");
    press(&mut rt, Key::Command('f'), CMD_SHIFT);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![
            text("hi", bold()),
            text(" there", Style::default())
        ])]
    );
    assert_eq!(rt.state.composer_text(), "hi there");
}
