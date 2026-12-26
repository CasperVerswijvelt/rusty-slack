//! Drafts: a new composer is prefilled from the view, every edit is saved, a send is not.
//! Headless, on demo data (its #general has a draft).

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc, FilesCommand};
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

/// A New message whose conversation had not opened at quit: the pane opens with both.
#[test]
fn a_kept_new_message_opens_in_the_pane_and_is_not_sent() {
    let mut rt = demo_runtime();
    let mut v = rt.state.view_state().clone();
    v.new_message_kept = Some(Arc::new(slack_core::KeptNewMessage {
        people: vec![person("U1", "Ada")],
        doc: Doc::from_mrkdwn("half a hello"),
    }));
    rt.state.publish_view(Arc::new(v.clone()));
    assert_eq!(rt.state.new_message_text(), Some("half a hello"));
    assert_eq!(rt.state.new_message_people(), Some(vec!["U1".into()]));
    assert!(
        !rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::OpenDmAndSendDoc { .. }))
    );
    // Taken once: a closed pane does not come back with the next view.
    rt.click("CDEMOENG");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    assert_eq!(rt.state.new_message_text(), None);
    rt.state.publish_view(Arc::new(v));
    assert_eq!(rt.state.new_message_text(), None);
}

/// The pane says it is on screen only when it is: core uploads its kept files then.
#[test]
fn a_restored_pane_of_a_hidden_workspace_says_so_once_switched_to() {
    let shown = |rt: &Runtime<State>| {
        let says = |c: &Command| matches!(c, Command::Files(FilesCommand::NewMessageShown));
        support::count(rt, says)
    };
    let kept = |rt: &Runtime<State>| {
        let mut v = rt.state.view_state().clone();
        v.new_message_kept = Some(Arc::new(slack_core::KeptNewMessage {
            people: vec![person("U1", "Ada")],
            doc: Doc::from_mrkdwn("half"),
        }));
        Arc::new(v)
    };
    let mut rt = demo_runtime();
    let view = kept(&rt);
    rt.state.publish_view(view);
    assert_eq!(shown(&rt), 1, "the workspace on screen");

    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, true);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let (teams, _) = rt.state.workspace_teams();
    // The second workspace's own view, taken while it is on screen.
    press(&mut rt, Key::Command('2'), Mods::CMD);
    wait(&mut rt, "its channel", |s| {
        s.view_state().team_id == teams[1] && s.view_state().selected.is_some()
    });
    let view = kept(&rt);
    press(&mut rt, Key::Command('1'), Mods::CMD);
    rt.state.publish_view_in(&teams[1], view);
    assert_eq!(shown(&rt), 0, "hidden");
    press(&mut rt, Key::Command('2'), Mods::CMD);
    assert_eq!(rt.state.new_message_text(), Some("half"));
    assert_eq!(shown(&rt), 1);
}

/// Only a restored pane's changes are kept: its record would else go stale.
#[test]
fn a_restored_new_message_keeps_what_is_typed_on() {
    let mut rt = demo_runtime();
    rt.poll = Some(rusty_slack::ui::poll);
    let mut v = rt.state.view_state().clone();
    v.new_message_kept = Some(Arc::new(slack_core::KeptNewMessage {
        people: vec![person("U1", "Ada")],
        doc: Doc::from_mrkdwn("half"),
    }));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    rt.frame(1.0);
    assert_eq!(kept_edits(&rt), []);
    type_text(&mut rt, " a hello");
    rt.frame(2.0);
    let typed = (vec!["U1".to_string()], Doc::from_mrkdwn("half a hello"));
    assert_eq!(kept_edits(&rt).last(), Some(&typed));
}

#[test]
fn a_new_message_typed_in_this_run_is_not_kept() {
    let mut rt = demo_runtime();
    rt.poll = Some(rusty_slack::ui::poll);
    rt.click("sidebar-compose");
    rt.click("composer-input");
    type_text(&mut rt, "hello");
    rt.frame(1.0);
    assert_eq!(rt.state.new_message_text(), Some("hello"));
    assert_eq!(kept_edits(&rt), []);
}

fn kept_edits(rt: &rune::Runtime<rusty_slack::ui::State>) -> Vec<(Vec<String>, Doc)> {
    let sent = rt.state.sent_commands().iter();
    sent.filter_map(|c| match c {
        Command::KeepNewMessage { users, doc } => Some((users.clone(), doc.clone())),
        _ => None,
    })
    .collect()
}

fn person(id: &str, name: &str) -> slack_core::PersonRow {
    slack_core::PersonRow {
        id: id.into(),
        name: name.into(),
        second_name: String::new(),
        title: String::new(),
        avatar: None,
        presence: None,
        status: None,
    }
}
