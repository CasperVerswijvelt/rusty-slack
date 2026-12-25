//! Drafts: a new composer is prefilled from the view, every edit is saved, a send is not.
//! Headless, on demo data (its #general has a draft).

use crate::support;
use rune::{Key, Mods};
use slack_core::{Command, Doc};
use std::sync::Arc;
use support::{demo_runtime, press, type_text, wait};

#[test]
fn draft_prefills_new_composer_only() {
    let mut rt = demo_runtime();
    // #general has the demo draft: its composer is created with it.
    rt.click("CDEMOGEN");
    wait(&mut rt, "CDEMOGEN", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    assert!(rt.state.composer_text().starts_with("Notes for Friday"));

    // Live typing is never overwritten by a newer draft in the view.
    type_text(&mut rt, "!");
    let mut v = rt.state.view_state().clone();
    v.drafts = Arc::new([("CDEMOGEN".to_string(), "other".to_string())].into());
    rt.state.publish_view(Arc::new(v));
    assert!(rt.state.composer_text().ends_with("bench!"));

    // A composer that does not exist yet takes its draft.
    let mut v = rt.state.view_state().clone();
    v.selected = Some("CDEMOENG".into());
    v.drafts = Arc::new([("CDEMOENG".to_string(), "half a thought".to_string())].into());
    rt.state.publish_view(Arc::new(v));
    assert_eq!(rt.state.composer_text(), "half a thought");
}

#[test]
fn draft_saved_on_edit() {
    let mut rt = demo_runtime();
    let channel = rt.state.view_state().selected.clone().unwrap();
    type_text(&mut rt, "abc");
    assert_eq!(
        rt.state.sent_drafts().last(),
        Some(&Command::SaveDraft {
            key: channel,
            text: Doc::from_mrkdwn("abc").to_draft()
        })
    );
}

#[test]
fn send_does_not_send_empty_draft() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello");
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.composer_text(), "");
    assert!(
        rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::SendDoc { .. }))
    );
    let drafts = rt.state.sent_drafts();
    assert!(!drafts.is_empty());
    assert!(
        drafts
            .iter()
            .all(|c| matches!(c, Command::SaveDraft { text, .. } if !text.is_empty())),
        "{drafts:?}"
    );
}
