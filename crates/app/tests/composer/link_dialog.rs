//! The link dialog of the message box. Headless, on demo data.

use crate::composer_rich::{CMD_SHIFT, link, para, select_all, text};
use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Doc, Style};
use support::{demo_runtime, press, settle, type_text};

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
fn a_bad_address_is_told_once_the_field_is_left() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "see docs");
    select_all(&mut rt);
    press(&mut rt, Key::Command('u'), CMD_SHIFT);
    settle(&mut rt);
    let told = |rt: &Runtime<State>| support::has_key(rt, "link-error");
    type_text(&mut rt, "wikipedia.");
    settle(&mut rt);
    assert!(!told(&rt), "still typing");
    press(&mut rt, Key::Tab, Mods::NONE);
    settle(&mut rt);
    assert!(told(&rt));
    rt.click("link-url");
    type_text(&mut rt, "o");
    settle(&mut rt);
    assert!(!told(&rt), "edited");
    // Leaving for Cancel moves nothing from under the press.
    rt.click("link-cancel");
    settle(&mut rt);
    assert!(!support::has_key(&rt, "link-dialog"));
}
