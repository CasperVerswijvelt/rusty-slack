//! "Add a description?" before pictures without one go out. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, FileClass, PendingFileRow, PendingStrip, composer_key};
use std::collections::HashMap;
use std::sync::Arc;
use support::{channel, count, demo_runtime, focused_key, has_key, press, settle, type_text};

/// Turns the reminder on in Preferences.
fn remind(rt: &mut Runtime<State>) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    rt.click("prefs-nav-messages");
    settle(rt);
    rt.update(|_, tx| tx.scroll_into_view("prefs-alt-reminder"));
    settle(rt);
    rt.click("prefs-alt-reminder");
    settle(rt);
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// One picture without a description waits in the open channel's box. No later frame
/// refreshes the view.
fn picture(rt: &mut Runtime<State>) {
    let row = PendingFileRow {
        local_id: 7,
        name: "harbour.png".into(),
        title: "harbour.png".into(),
        alt: None,
        size_label: "12 KB".into(),
        kind_label: "PNG".into(),
        class: FileClass::Image,
        preview: None,
        progress: None,
        failed: None,
        completing: false,
        can_edit: true,
        can_describe: true,
        can_move: false,
    };
    let strip = PendingStrip {
        files: vec![row],
        can_send_files: true,
        ..PendingStrip::default()
    };
    let key = composer_key(&channel(rt), None);
    let mut view = rt.state.view_state().clone();
    view.pending_files = Arc::new(HashMap::from([(key, strip)]));
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    settle(rt);
}

fn sends(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SendDoc { .. }))
}

fn enter(rt: &mut Runtime<State>) {
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
}

#[test]
fn every_answer_keeps_the_message_until_send_anyway_sends_it_once() {
    let mut rt = demo_runtime();
    remind(&mut rt);
    picture(&mut rt);
    rt.click("composer-input");
    type_text(&mut rt, "the view");
    let doc = rt.state.composer_doc();
    enter(&mut rt);
    assert!(has_key(&rt, "alt-confirm"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "alt-confirm"));
    assert_eq!((sends(&rt), rt.state.composer_doc()), (0, doc.clone()));

    // "Add descriptions" has the focus: it opens the picture's description, and sends nothing.
    enter(&mut rt);
    enter(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("form-input-2"));
    assert_eq!((sends(&rt), rt.state.composer_doc()), (0, doc));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    rt.click("composer-input");
    enter(&mut rt);
    rt.click("alt-confirm-send");
    settle(&mut rt);
    assert!(!has_key(&rt, "alt-confirm"));
    assert_eq!(sends(&rt), 1);
    assert!(rt.state.composer_doc().is_empty());
}
