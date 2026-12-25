//! #93: a refused edit comes back with what was typed, without taking the focus from where the
//! user moved on to. #111: a failed command's text comes back to its composer. Headless, on
//! demo data, with the views the core would publish.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, ComposerRestore, Doc, FailedEdit, ViewState, composer_key};
use std::sync::Arc;
use support::{demo_state, focused_key, launch, press, settle, type_text};

const OLD: &str = "my old words";
const TYPED: &str = "my *new* words";

/// The demo with its last two channel messages made yours; returns their ts, newest last.
fn runtime() -> (Runtime<State>, [String; 2]) {
    let mut state = demo_state();
    let mut own = Vec::new();
    state.edit_view(|v| {
        let n = v.messages.len();
        for row in &mut v.messages[n - 2..] {
            let row = Arc::make_mut(row);
            row.is_own = true;
            row.edit_text = Some(OLD.into());
            row.edit_doc = Some(Doc::from_mrkdwn(OLD));
            own.push(row.ts.clone());
        }
        v.last_own_ts = own.last().cloned();
    });
    (launch(state, true), own.try_into().unwrap())
}

fn publish(rt: &mut Runtime<State>, edit: impl FnOnce(&mut ViewState)) {
    let mut v = rt.state.view_state().clone();
    edit(&mut v);
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

fn failure(v: &mut ViewState, ts: &str, seq: u64) {
    v.failed_edits = Arc::new(vec![FailedEdit {
        channel: v.selected.clone().unwrap(),
        ts: ts.into(),
        doc: Doc::from_mrkdwn(TYPED),
        seq,
    }]);
}

fn fail(rt: &mut Runtime<State>, ts: &str) {
    publish(rt, |v| failure(v, ts, 1));
}

/// Up in the empty composer, then a new text saved.
fn edit_and_save(rt: &mut Runtime<State>) {
    press(rt, Key::Up, Mods::NONE);
    press(rt, Key::Text("!".into()), Mods::NONE);
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
    assert_eq!(rt.state.editing(), None);
}

fn saved(rt: &Runtime<State>) -> Vec<Doc> {
    let docs = rt.state.sent_commands().iter().filter_map(|c| match c {
        Command::EditDoc { doc, .. } => Some(doc.clone()),
        _ => None,
    });
    docs.collect()
}

fn dropped(rt: &Runtime<State>, ts: &str) -> bool {
    let sent = rt.state.sent_commands();
    sent.iter()
        .any(|c| matches!(c, Command::DropFailedEdit { ts: t, .. } if t == ts))
}

#[test]
fn a_refused_edit_reopens_with_the_typed_text() {
    let (mut rt, [_, ts]) = runtime();
    edit_and_save(&mut rt);
    fail(&mut rt, &ts);
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    assert_eq!(rt.state.edit_field_doc(), Some(Doc::from_mrkdwn(TYPED)));
    assert_eq!(focused_key(&rt).as_deref(), Some("edit-input"));
    // Saving as it is retries: it differs from the message.
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(saved(&rt).last(), Some(&Doc::from_mrkdwn(TYPED)));
}

#[test]
fn with_text_in_the_composer_it_reopens_without_the_focus() {
    let (mut rt, [_, ts]) = runtime();
    edit_and_save(&mut rt);
    type_text(&mut rt, "next");
    fail(&mut rt, &ts);
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    press(&mut rt, Key::Text("!".into()), Mods::NONE);
    assert_eq!(rt.state.composer_text(), "next!");
}

#[test]
fn another_open_edit_stays_and_the_text_waits() {
    let (mut rt, [other, ts]) = runtime();
    edit_and_save(&mut rt);
    press(&mut rt, Key::Up, Mods::SHIFT);
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Text("e".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(other.as_str()));
    let typing = rt.state.edit_field_doc();
    fail(&mut rt, &ts);
    assert_eq!(rt.state.editing(), Some(other.as_str()));
    assert_eq!(rt.state.edit_field_doc(), typing);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!dropped(&rt, &ts));
    // Editing that message again shows what was typed; cancelling lets it go.
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_doc(), Some(Doc::from_mrkdwn(TYPED)));
    press(&mut rt, Key::Escape, Mods::NONE);
    assert!(dropped(&rt, &ts));
}

#[test]
fn in_another_channel_nothing_opens_and_the_text_waits() {
    let (mut rt, [_, ts]) = runtime();
    edit_and_save(&mut rt);
    let home = rt.state.view_state().clone();
    publish(&mut rt, |v| {
        v.failed_edits = Arc::new(vec![FailedEdit {
            channel: v.selected.clone().unwrap(),
            ts: ts.clone(),
            doc: Doc::from_mrkdwn(TYPED),
            seq: 1,
        }]);
        v.selected = Some("CDEMOELSE".into());
    });
    assert_eq!(rt.state.editing(), None);
    // Back again: still closed, the focus stays in the composer.
    publish(&mut rt, |v| {
        *v = home.clone();
        failure(v, &ts, 1);
    });
    assert_eq!(rt.state.editing(), None);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_doc(), Some(Doc::from_mrkdwn(TYPED)));
}

#[test]
fn the_same_message_reopened_before_the_refusal_can_still_save() {
    let (mut rt, [_, ts]) = runtime();
    edit_and_save(&mut rt);
    // The row shows the new text while the save runs, and is edited again.
    publish(&mut rt, |v| show(v, &ts, TYPED, true));
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    publish(&mut rt, |v| {
        show(v, &ts, OLD, false);
        failure(v, &ts, 1);
    });
    let before = saved(&rt).len();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(saved(&rt).len(), before + 1);
    assert_eq!(saved(&rt).last(), Some(&Doc::from_mrkdwn(TYPED)));
}

/// The row of `ts` shows `text`; `pending` while an edit of it is on its way.
fn show(v: &mut ViewState, ts: &str, text: &str, pending: bool) {
    let channel = v.selected.clone().unwrap();
    let row = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
    Arc::make_mut(row).edit_doc = Some(Doc::from_mrkdwn(text));
    let edit = (channel, ts.to_string());
    v.unconfirmed_edits = Arc::new(pending.then_some(edit).into_iter().collect());
}

/// The row may still say what Slack has not taken: Enter on it unchanged sends it.
#[test]
fn an_enter_on_a_text_still_on_its_way_sends_it() {
    let (mut rt, [_, ts]) = runtime();
    edit_and_save(&mut rt);
    publish(&mut rt, |v| show(v, &ts, TYPED, true));
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(saved(&rt).last(), Some(&Doc::from_mrkdwn(TYPED)));
}

/// An edit from another device while the box is open: leaving the box as it was keeps it.
#[test]
fn an_enter_on_an_untouched_box_keeps_an_edit_from_elsewhere() {
    let (mut rt, [_, ts]) = runtime();
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    publish(&mut rt, |v| show(v, &ts, "from my phone", false));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(saved(&rt), []);
    assert_eq!(rt.state.editing(), None);
    let rows = &rt.state.view_state().messages;
    let row = rows.iter().find(|m| m.ts == ts).unwrap();
    assert_eq!(row.edit_doc, Some(Doc::from_mrkdwn("from my phone")));
}

/// Two saves refused, the later first; then the first one's text is typed again.
#[test]
fn after_two_refusals_the_first_text_typed_again_is_sent() {
    let first = format!("{TYPED}!");
    let (mut rt, [_, ts]) = runtime();
    edit_and_save(&mut rt);
    publish(&mut rt, |v| show(v, &ts, &first, true));
    edit_and_save(&mut rt);
    publish(&mut rt, |v| {
        show(v, &ts, &first, true);
        failure(v, &ts, 1);
    });
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    publish(&mut rt, |v| show(v, &ts, OLD, false));
    press(&mut rt, Key::Text("!".into()), Mods::NONE);
    let before = saved(&rt).len();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(saved(&rt).len(), before + 1);
    assert_eq!(saved(&rt).last(), Some(&Doc::from_mrkdwn(&first)));
}

/// A thread root saved in the thread, then edited in the channel before the refusal.
#[test]
fn a_root_edited_in_the_channel_before_its_refusal_can_still_save() {
    let mut rt = support::demo_runtime_keys();
    rt.click("CDEMOGEN");
    support::wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let rows = rt.state.view_state().messages.clone();
    let root = rows.iter().find(|m| m.reply_count > 0).unwrap().ts.clone();
    rt.click(&format!("replies-{root}"));
    support::wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    rt.state.record_commands();
    let own = |row: &mut Arc<slack_core::MessageRow>| {
        let row = Arc::make_mut(row);
        row.is_own = true;
        row.edit_text = Some(OLD.into());
        row.edit_doc = Some(Doc::from_mrkdwn(OLD));
    };
    publish(&mut rt, |v| {
        own(v.messages.iter_mut().find(|m| m.ts == root).unwrap());
        v.last_own_ts = Some(root.clone());
        let thread = v.thread.as_mut().unwrap();
        own(thread.rows.iter_mut().find(|m| m.ts == root).unwrap());
        thread.last_own_ts = Some(root.clone());
    });
    edit_and_save(&mut rt);
    publish(&mut rt, |v| {
        v.thread = None;
        show(v, &root, TYPED, true);
    });
    rt.click("composer-input");
    settle(&mut rt);
    // The demo's draft goes: Up edits from an empty composer only.
    press(&mut rt, Key::Text("a".into()), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(root.as_str()));
    publish(&mut rt, |v| {
        show(v, &root, OLD, false);
        failure(v, &root, 1);
    });
    let before = saved(&rt).len();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(saved(&rt).len(), before + 1);
    assert_eq!(saved(&rt).last(), Some(&Doc::from_mrkdwn(TYPED)));
}

#[test]
fn a_refused_thread_edit_reopens_in_the_thread() {
    let mut rt = support::demo_runtime_keys();
    rt.click("CDEMOGEN");
    support::wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let rows = rt.state.view_state().messages.clone();
    let root = rows.iter().find(|m| m.reply_count > 0).unwrap().ts.clone();
    rt.click(&format!("replies-{root}"));
    support::wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    let mut ts = String::new();
    publish(&mut rt, |v| {
        let thread = v.thread.as_mut().unwrap();
        let row = Arc::make_mut(thread.rows.last_mut().unwrap());
        row.is_own = true;
        row.edit_text = Some(OLD.into());
        row.edit_doc = Some(Doc::from_mrkdwn(OLD));
        ts = row.ts.clone();
        thread.last_own_ts = Some(ts.clone());
    });
    press(&mut rt, Key::Up, Mods::NONE);
    press(&mut rt, Key::Text("!".into()), Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    fail(&mut rt, &ts);
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    assert_eq!(focused_key(&rt).as_deref(), Some("edit-input"));
    // In the thread pane, over its reply composer.
    let x = |k: &str| support::info(&rt, k).expect("drawn").rect[0];
    assert!(x("edit-input") >= x("thread-composer"));
}

fn restore(key: &str, seq: u64) -> ComposerRestore {
    ComposerRestore {
        key: key.into(),
        text: "/giphy cats".into(),
        doc: Some(Doc::from_mrkdwn("/giphy *cats*")),
        seq,
    }
}

#[test]
fn a_restore_for_a_hidden_workspace_is_in_its_composer() {
    // Both demo workspaces.
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    support::wait_state(&mut state, "the demo", |s| {
        s.view_state().selected.is_some()
    });
    let (teams, _) = state.workspace_teams();
    let mut first = state.view_state().clone();
    first.drafts = Arc::default();
    let channel = first.selected.clone().unwrap();
    state.notification_clicked_in(&teams[1], "CNWLGEN", None);
    first.composer_restores = Arc::new(vec![restore(&composer_key(&channel, None), 1)]);
    state.publish_view_in(&teams[0], Arc::new(first));
    let other = state.composer_text().to_string();
    assert!(!other.contains("/giphy"), "{other}");
    state.notification_clicked_in(&teams[0], &channel, None);
    assert_eq!(state.composer_doc(), Doc::from_mrkdwn("/giphy *cats*"));
}

/// The box was opened again before the answer, and its workspace is hidden when it lands.
#[test]
fn a_refusal_in_a_hidden_workspace_leaves_the_open_box_able_to_save() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    support::wait_state(&mut state, "the demo", |s| {
        s.view_state().selected.is_some()
    });
    let (teams, _) = state.workspace_teams();
    let channel = state.view_state().selected.clone().unwrap();
    let mut ts = String::new();
    state.edit_view(|v| {
        let row = Arc::make_mut(v.messages.last_mut().unwrap());
        row.is_own = true;
        row.edit_text = Some(TYPED.into());
        row.edit_doc = Some(Doc::from_mrkdwn(TYPED));
        ts = row.ts.clone();
        v.last_own_ts = Some(ts.clone());
        v.unconfirmed_edits = Arc::new(vec![(channel.clone(), ts.clone())]);
    });
    state.record_commands();
    let mut rt = launch(state, true);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    let mut refused = rt.state.view_state().clone();
    let row = refused.messages.iter_mut().find(|m| m.ts == ts).unwrap();
    Arc::make_mut(row).edit_doc = Some(Doc::from_mrkdwn(OLD));
    refused.unconfirmed_edits = Arc::default();
    failure(&mut refused, &ts, 1);
    rt.state.notification_clicked_in(&teams[1], "CNWLGEN", None);
    rt.state.publish_view_in(&teams[0], Arc::new(refused));
    rt.state.notification_clicked_in(&teams[0], &channel, None);
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(saved(&rt).last(), Some(&Doc::from_mrkdwn(TYPED)));
}

fn text_restore(key: &str, seq: u64, text: &str) -> ComposerRestore {
    ComposerRestore {
        key: key.into(),
        text: text.into(),
        doc: Some(Doc::from_mrkdwn(text)),
        seq,
    }
}

#[test]
fn every_restore_lands_in_its_composer_in_order() {
    let (mut rt, _) = runtime();
    let channel = rt.state.view_state().selected.clone().unwrap();
    let here = composer_key(&channel, None);
    let there = composer_key("CDEMOELSE", None);
    publish(&mut rt, |v| {
        v.composer_restores = Arc::new(vec![
            text_restore(&here, 1, "/giphy one"),
            text_restore(&there, 2, "/giphy two"),
            text_restore(&here, 3, "/giphy three"),
        ]);
    });
    assert_eq!(rt.state.composer_text(), "/giphy one\n\n/giphy three");
    // Into an empty composer the caret is at the end.
    press(&mut rt, Key::Text("!".into()), Mods::NONE);
    assert_eq!(rt.state.composer_text(), "/giphy one\n\n/giphy three!");
    let other: Vec<_> = (rt.state.sent_drafts().iter())
        .filter_map(|c| match c {
            Command::SaveDraft { key, text } if *key == there => Some(Doc::from_draft(text)),
            _ => None,
        })
        .collect();
    assert_eq!(other, [Doc::from_mrkdwn("/giphy two")]);
}

#[test]
fn a_restore_leaves_the_caret_in_what_was_typed() {
    let (mut rt, _) = runtime();
    let channel = rt.state.view_state().selected.clone().unwrap();
    type_text(&mut rt, "next");
    press(&mut rt, Key::Left, Mods::NONE);
    publish(&mut rt, |v| {
        let key = composer_key(&channel, None);
        v.composer_restores = Arc::new(vec![text_restore(&key, 1, "/giphy cats")]);
    });
    press(&mut rt, Key::Text("!".into()), Mods::NONE);
    assert_eq!(rt.state.composer_text(), "nex!t\n\n/giphy cats");
}
