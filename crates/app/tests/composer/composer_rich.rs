//! The rich composer: marks, blocks and the strip drive a `Doc`, which is what Send and the inline
//! edit hand to core. Headless, on demo data.

use crate::support;
use rune::{ClipboardContent, Key, Mods, Runtime};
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

/// A paste of plain text and the frame that takes it.
fn paste(rt: &mut Runtime<State>, text: &str) {
    rt.paste(text);
    rt.frame(1.0 / 60.0);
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

/// A mention, an emoji with a skin tone, a code block with its language, an inline and a whole
/// block this client does not model: editing the last line changes that line and nothing else.
#[test]
fn edit_keeps_what_the_user_did_not_touch() {
    let unknown_block = serde_json::json!({"type": "rich_text_unknown", "n": [1, {"a": 2}]});
    let unknown_inline = serde_json::json!({"type": "date", "timestamp": 5, "format": "{date}",
        "fallback": "May 5"});
    let code = DocBlock::Code {
        text: "let a = 1;\n\n  let b = 2;".into(),
        border: false,
        language: Some("rust".into()),
    };
    let rest = vec![
        para(vec![
            text("hi ", Style::default()),
            Inline::User("U1".into(), Default::default()),
            text(" and ", bold()),
            Inline::Emoji {
                name: "wave".into(),
                skin_tone: Some(3),
                style: Default::default(),
            },
            Inline::Channel("C1".into(), Default::default()),
            Inline::Other(unknown_inline),
        ]),
        code,
        DocBlock::Other(unknown_block),
    ];
    let mut blocks = rest.clone();
    blocks.push(para(vec![text("end", Style::default())]));
    let doc = Doc { blocks };
    let mut rt = launch(state_with_own(&doc), true);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    // The field has no place for a code block's language: Save puts it back.
    assert!(rt.state.edit_field_text().unwrap().contains("[May 5]"));
    let field = rt.state.edit_field_doc().unwrap();
    assert_eq!(field.with_code_attrs_of(&doc), doc);
    // Saved unchanged: nothing is sent.
    rt.click("edit-save");
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty());
    // The last line changes; every other block comes back as it was.
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    press(&mut rt, Key::Backspace, Mods::NONE);
    rt.click("edit-save");
    settle(&mut rt);
    let Some(Command::EditDoc { doc: sent, .. }) = rt.state.sent_commands().first() else {
        panic!("an EditDoc was sent: {:?}", rt.state.sent_commands());
    };
    let mut want = rest;
    want.push(para(vec![text("en", Style::default())]));
    assert_eq!(sent.blocks, want);
}

/// Backspace joins the line of an unsupported block into the code line above: Rune drops the pill
/// and leaves its label. Save is refused (button and Enter) so the label is not sent as text; Cancel
/// keeps the message.
#[test]
fn edit_refuses_to_save_a_dropped_unsupported_pill() {
    let unknown = serde_json::json!({"type": "rich_text_unknown", "text": "Plan"});
    let doc = Doc {
        blocks: vec![DocBlock::code("x"), DocBlock::Other(unknown)],
    };
    let mut rt = launch(state_with_own(&doc), true);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    assert!(!info(&rt, "edit-save").unwrap().disabled);
    // The caret is after the pill: Left puts it before, Backspace joins the lines.
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("x[Plan]"));
    assert!(info(&rt, "edit-save").unwrap().disabled);
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.click("edit-save");
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty());
    assert!(rt.state.editing().is_some());
    // Cancel keeps the message as it was. (Undo here brings back the text but not the pill.)
    rt.click("edit-cancel");
    settle(&mut rt);
    assert!(rt.state.editing().is_none());
    assert!(rt.state.sent_commands().is_empty());
}

/// A message that really contains the word saves: only a grown count refuses.
#[test]
fn edit_saves_a_message_that_says_unsupported() {
    let doc = Doc {
        blocks: vec![para(vec![text("it is [unsupported]", Style::default())])],
    };
    let mut rt = launch(state_with_own(&doc), true);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    type_text(&mut rt, "!");
    assert!(!info(&rt, "edit-save").unwrap().disabled);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let Some(Command::EditDoc { doc: sent, .. }) = rt.state.sent_commands().first() else {
        panic!("an EditDoc was sent: {:?}", rt.state.sent_commands());
    };
    assert_eq!(sent.to_mrkdwn(), "it is [unsupported]!");
}

#[test]
fn edit_keeps_list_border() {
    let list = |item: &str| DocBlock::List {
        ordered: false,
        indent: 0,
        offset: 0,
        border: true,
        items: vec![vec![text(item, Style::default())]],
    };
    let doc = Doc {
        blocks: vec![para(vec![text("lead", Style::default())]), list("one")],
    };
    let mut rt = launch(state_with_own(&doc), true);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    // Saved unchanged: nothing is sent.
    rt.click("edit-save");
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty());
    // Changed: the list keeps its quote border.
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    press(&mut rt, Key::Backspace, Mods::NONE);
    rt.click("edit-save");
    settle(&mut rt);
    let Some(Command::EditDoc { doc: sent, .. }) = rt.state.sent_commands().first() else {
        panic!("an EditDoc was sent: {:?}", rt.state.sent_commands());
    };
    assert_eq!(sent.blocks[1], list("on"));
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

fn link(url: &str, label: Option<&str>) -> Inline {
    Inline::Link {
        url: url.into(),
        text: label.map(Into::into),
        style: Style::default(),
    }
}

fn bullets(indent: u8, items: &[&str]) -> DocBlock {
    DocBlock::List {
        ordered: false,
        indent,
        offset: 0,
        border: false,
        items: items
            .iter()
            .map(|i| {
                if i.is_empty() {
                    vec![]
                } else {
                    vec![text(i, Style::default())]
                }
            })
            .collect(),
    }
}

#[test]
fn link_dialog_sets_link() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "see docs");
    select_all(&mut rt);
    press(&mut rt, Key::Command('u'), CMD_SHIFT);
    settle(&mut rt);
    assert!(support::has_text(&rt, "Add link"));
    assert_eq!(support::focused_key(&rt).as_deref(), Some("link-url"));
    // Save waits for an address.
    type_text(&mut rt, "not an address");
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![text("see docs", Style::default())])]
    );
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(
        support::has_key(&rt, "link-dialog"),
        "a bad address does not save"
    );
    select_all(&mut rt);
    type_text(&mut rt, "example.com/a");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!support::has_key(&rt, "link-dialog"));
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![link("https://example.com/a", Some("see docs"))])]
    );
    assert_eq!(support::focused_key(&rt).as_deref(), Some("composer-input"));

    // The strip's link button opens it too; Cancel changes nothing.
    press(&mut rt, Key::Left, Mods::NONE);
    rt.click("format-link");
    settle(&mut rt);
    assert!(
        support::has_text(&rt, "Edit link"),
        "the caret is on the link"
    );
    rt.click("link-cancel");
    settle(&mut rt);
    assert!(!support::has_key(&rt, "link-dialog"));
}

#[test]
fn link_dialog_edits_existing_link() {
    let mut rt = demo_runtime();
    rt.state.set_composer_doc(&Doc {
        blocks: vec![para(vec![
            text("go ", Style::default()),
            link("https://old.test", Some("site")),
            text(" now", Style::default()),
        ])],
    });
    rt.frame(1.0 / 60.0);
    // Caret inside the link: the link's own text and address open.
    press(&mut rt, Key::Left, Mods::NONE);
    for _ in 0..5 {
        press(&mut rt, Key::Left, Mods::NONE);
    }
    press(&mut rt, Key::Command('u'), CMD_SHIFT);
    settle(&mut rt);
    assert!(support::has_text(&rt, "Edit link"));
    select_all(&mut rt);
    type_text(&mut rt, "https://new.test/x");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![
            text("go ", Style::default()),
            link("https://new.test/x", Some("site")),
            text(" now", Style::default()),
        ])]
    );

    // Renaming the text keeps the link on the new text.
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Command('u'), CMD_SHIFT);
    settle(&mut rt);
    rt.click("link-text");
    select_all(&mut rt);
    type_text(&mut rt, "renamed");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![
            text("go ", Style::default()),
            link("https://new.test/x", Some("renamed")),
            text(" now", Style::default()),
        ])]
    );
}

#[test]
fn paste_html_keeps_bold_and_list() {
    let mut rt = demo_runtime();
    let html = "<p>a <b>bold</b> <a href=\"https://e.test\">link</a></p>\
                <ul><li>one</li><li>two</li></ul><h2>Head</h2>";
    rt.paste_content(ClipboardContent::new("a bold link\none\ntwo\nHead").with_html(html));
    settle(&mut rt);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![
            para(vec![
                text("a ", Style::default()),
                text("bold", bold()),
                text(" ", Style::default()),
                link("https://e.test", Some("link")),
            ]),
            bullets(0, &["one", "two"]),
            // A heading has no block here: it is a plain line.
            para(vec![text("Head", Style::default())]),
        ]
    );
    // Plain text pastes as text, whatever it looks like.
    paste(&mut rt, "*x*");
    assert!(rt.state.composer_text().ends_with("*x*"));
}

#[test]
fn paste_url_over_selection_links() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "docs");
    select_all(&mut rt);
    paste(&mut rt, "https://example.com/d");
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![link("https://example.com/d", Some("docs"))])]
    );
    // Without a selection the address is text; other text over a selection replaces it.
    press(&mut rt, Key::End, Mods::NONE);
    paste(&mut rt, " https://plain.test");
    assert_eq!(rt.state.composer_text(), "docs https://plain.test");
    select_all(&mut rt);
    paste(&mut rt, "two words https://x.test");
    assert_eq!(rt.state.composer_text(), "two words https://x.test");
}

#[test]
fn typed_star_converts_to_bold() {
    let mut rt = demo_runtime();
    for c in ["s", "a", "y", " ", "*", "h", "i", "*"] {
        type_text(&mut rt, c);
    }
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![
            text("say ", Style::default()),
            text("hi", bold())
        ])]
    );
    assert_eq!(rt.state.composer_text(), "say hi");
    // Typing goes on outside the bold.
    type_text(&mut rt, "!");
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![
            text("say ", Style::default()),
            text("hi", bold()),
            text("!", Style::default())
        ])]
    );
    // A marker pair inside a word stays, and so does a pasted one.
    for c in ["a", "*", "b", "*"] {
        type_text(&mut rt, c);
    }
    assert!(rt.state.composer_text().ends_with("a*b*"));
    paste(&mut rt, " _x_");
    assert!(rt.state.composer_text().ends_with("a*b* _x_"));
}

#[test]
fn typed_quote_marker_converts() {
    let plain = |t: &str| vec![text(t, Style::default())];
    let mut rt = demo_runtime();
    // The first key in a field, and the first after a send.
    for _ in 0..2 {
        type_text(&mut rt, ">");
        type_text(&mut rt, "hi");
        assert_eq!(
            rt.state.composer_doc().blocks,
            vec![DocBlock::Quote(plain("hi"))]
        );
        select_all(&mut rt);
        press(&mut rt, Key::Backspace, Mods::NONE);
        press(&mut rt, Key::Backspace, Mods::NONE);
        type_text(&mut rt, "sent");
        press(&mut rt, Key::Enter, Mods::NONE);
        assert_eq!(rt.state.composer_text(), "");
    }
    // A later line converts alone, and `>` inside a quote is text.
    type_text(&mut rt, "one");
    press(&mut rt, Key::Enter, Mods::SHIFT);
    type_text(&mut rt, ">");
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(plain("one")), DocBlock::Quote(vec![])]
    );
    type_text(&mut rt, ">");
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(plain("one")), DocBlock::Quote(plain(">"))]
    );
}

#[test]
fn undo_gives_the_typed_quote_marker_back() {
    let literal = |t: &str| vec![para(vec![text(t, Style::default())])];
    let mut rt = demo_runtime();
    type_text(&mut rt, ">");
    press(&mut rt, Key::Command('z'), Mods::CMD);
    assert_eq!(rt.state.composer_doc().blocks, literal(">"));
    // The caret is after it, and typing goes on.
    type_text(&mut rt, "5");
    assert_eq!(rt.state.composer_doc().blocks, literal(">5"));
}

#[test]
fn quote_marker_typed_over_a_selection_converts() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello");
    select_all(&mut rt);
    type_text(&mut rt, ">");
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![DocBlock::Quote(vec![])]
    );
}

/// As the Code block button: a line holding an element a code line cannot keep stays as it is.
#[test]
fn typed_fence_leaves_a_line_with_an_unsupported_pill() {
    let date = Inline::Other(serde_json::json!({"type": "date"}));
    let doc = Doc {
        blocks: vec![para(vec![date.clone()])],
    };
    let mut rt = launch(state_with_own(&doc), true);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    press(&mut rt, Key::Left, Mods::NONE);
    for _ in 0..3 {
        type_text(&mut rt, "`");
    }
    assert_eq!(
        rt.state.edit_field_doc().unwrap().blocks,
        vec![para(vec![text("```", Style::default()), date])]
    );
}

#[test]
fn pasted_quote_marker_stays() {
    let mut rt = demo_runtime();
    paste(&mut rt, ">");
    assert_eq!(rt.state.composer_text(), ">");
}

#[test]
fn enter_continues_list_and_empty_item_leaves() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "one");
    press(&mut rt, Key::Command('8'), CMD_SHIFT);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(
        rt.state.sent_commands().is_empty(),
        "Enter in a list does not send"
    );
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![bullets(0, &["one", ""])]
    );
    type_text(&mut rt, "two");
    press(&mut rt, Key::Enter, Mods::NONE);
    // Enter on the empty item leaves the list.
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(rt.state.sent_commands().is_empty());
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![bullets(0, &["one", "two"]), para(vec![])]
    );
    // Then Enter sends as usual.
    type_text(&mut rt, "after");
    press(&mut rt, Key::Enter, Mods::NONE);
    let [Command::SendDoc { doc, .. }] = rt.state.sent_commands() else {
        panic!("one send: {:?}", rt.state.sent_commands());
    };
    assert_eq!(
        doc.blocks,
        vec![
            bullets(0, &["one", "two"]),
            para(vec![text("after", Style::default())])
        ]
    );
}

#[test]
fn tab_indents_list_item() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "a");
    press(&mut rt, Key::Command('8'), CMD_SHIFT);
    press(&mut rt, Key::Enter, Mods::NONE);
    type_text(&mut rt, "b");
    press(&mut rt, Key::Tab, Mods::NONE);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![bullets(0, &["a"]), bullets(1, &["b"])]
    );
    press(&mut rt, Key::Tab, Mods::SHIFT);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![bullets(0, &["a", "b"])]
    );
}

#[test]
fn apply_markdown_keeps_existing_marks() {
    let mut rt = demo_runtime();
    paste(&mut rt, "a *x*");
    press(&mut rt, Key::Home, Mods::NONE);
    press(&mut rt, Key::Right, Mods::SHIFT);
    press(&mut rt, Key::Command('b'), Mods::CMD);
    press(&mut rt, Key::End, Mods::NONE);
    press(&mut rt, Key::Command('f'), CMD_SHIFT);
    assert_eq!(
        rt.state.composer_doc().blocks,
        vec![para(vec![
            text("a", bold()),
            text(" ", Style::default()),
            text("x", bold())
        ])]
    );
}

/// The edit box has the composer's strip: a button there formats the edit field, not the composer.
#[test]
fn edit_box_strip_formats_the_edit_field() {
    let doc = Doc {
        blocks: vec![para(vec![text("said", Style::default())])],
    };
    let mut rt = launch(state_with_own(&doc), true);
    press(&mut rt, Key::Up, Mods::CMD);
    settle(&mut rt);
    rt.click("edit-format-quote");
    settle(&mut rt);
    assert_eq!(
        rt.state.edit_field_doc().map(|d| d.blocks),
        Some(vec![DocBlock::Quote(vec![text("said", Style::default())])])
    );
}

/// Bold stays on over a pill picked while typing, and after it.
#[test]
fn a_pill_picked_while_typing_in_bold_keeps_the_bold() {
    let text_of = |i: &Inline| match i {
        Inline::Text { text, style } => (text.clone(), *style),
        Inline::User(_, style) => ("@".to_string(), *style),
        Inline::Emoji { style, .. } => (":".to_string(), *style),
        other => panic!("{other:?}"),
    };
    let sent = |rt: &Runtime<State>| match &rt.state.composer_doc().blocks[..] {
        [DocBlock::Paragraph(inlines)] => inlines.iter().map(text_of).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let all_bold = |parts: [&str; 3]| parts.map(|p| (p.to_string(), bold())).to_vec();
    // A mention and an emoji accepted from the list.
    for (typed, pill) in [("hi @", "@"), ("hi :smile", ":")] {
        let mut rt = demo_runtime();
        press(&mut rt, Key::Command('b'), Mods::CMD);
        type_text(&mut rt, typed);
        press(&mut rt, Key::Tab, Mods::NONE);
        type_text(&mut rt, "more");
        let space = if pill == "@" { " more" } else { "more" };
        let got = sent(&rt);
        assert_eq!(got.len(), 3, "{typed}: {got:?}");
        assert_eq!(got[1], (pill.to_string(), bold()), "{typed}");
        assert_eq!(got[0], ("hi ".to_string(), bold()), "{typed}");
        assert!(got[2].0.ends_with(space.trim_start()), "{typed}: {got:?}");
        assert_eq!(got[2].1, bold(), "{typed}");
    }
    // An emoji from the picker.
    let mut rt = demo_runtime();
    press(&mut rt, Key::Command('b'), Mods::CMD);
    type_text(&mut rt, "hi ");
    rt.click("composer-emoji");
    settle(&mut rt);
    type_text(&mut rt, "smile");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    type_text(&mut rt, "more");
    assert_eq!(sent(&rt), all_bold(["hi ", ":", "more"]));
}
