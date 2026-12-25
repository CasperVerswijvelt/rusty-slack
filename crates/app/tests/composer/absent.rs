//! The question before a message that mentions someone who is not in the channel (T6).
//! Headless, on demo data: Barbara Liskov is in no channel.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, InviteState};
use support::{
    channel, click, count, demo_runtime, has_key, has_text, press, settle, type_text, wait,
};

fn runtime() -> Runtime<State> {
    let mut rt = demo_runtime();
    rt.poll = Some(ui::poll);
    // #general holds a demo draft.
    open(&mut rt, "CDEMORND");
    rt
}

fn open(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    let id = id.to_string();
    wait(rt, "the channel", move |s| {
        s.view_state().selected.as_deref() == Some(id.as_str())
    });
}

fn sends(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SendDoc { .. }))
}

fn invites(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::InviteAbsent { .. }))
}

fn checks(rt: &Runtime<State>) -> usize {
    (rt.state.sent_reads().iter())
        .filter(|c| matches!(c, Command::CheckMembers { .. }))
        .count()
}

fn asked(rt: &Runtime<State>) -> bool {
    has_key(rt, "absent-confirm")
}

fn enter(rt: &mut Runtime<State>) {
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
}

/// Types a mention of Barbara, taken from the list, and waits for the member list.
fn mention(rt: &mut Runtime<State>) {
    type_text(rt, "@barbara");
    press(rt, Key::Enter, Mods::NONE);
    type_text(rt, "look");
    let id = channel(rt);
    wait(rt, "the member list", move |s| {
        let reply = s.thread_composer_doc();
        let doc = match reply.is_empty() {
            true => s.composer_doc(),
            false => reply,
        };
        s.view_state().absent_ask(&id, &doc).is_some()
    });
}

#[test]
fn cancel_keeps_the_text_and_invites_nobody() {
    let mut rt = runtime();
    mention(&mut rt);
    let doc = rt.state.composer_doc();
    enter(&mut rt);
    assert!(asked(&rt) && has_text(&rt, "@barbara is not in #random"));
    // Enter again lands on Cancel: a double Enter neither invites nor sends.
    enter(&mut rt);
    assert!(!asked(&rt));
    assert_eq!((sends(&rt), invites(&rt)), (0, 0));
    assert_eq!(rt.state.composer_doc(), doc);
    enter(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!asked(&rt));
    assert_eq!((sends(&rt), invites(&rt)), (0, 0));
}

#[test]
fn send_anyway_sends_once() {
    let mut rt = runtime();
    mention(&mut rt);
    enter(&mut rt);
    click(&mut rt, "absent-send");
    settle(&mut rt);
    assert!(!asked(&rt));
    assert_eq!((sends(&rt), invites(&rt)), (1, 0));
    assert!(rt.state.composer_doc().is_empty());
}

#[test]
fn invite_and_send_invites_on_the_click_and_sends_after() {
    let mut rt = runtime();
    mention(&mut rt);
    enter(&mut rt);
    assert_eq!(invites(&rt), 0);
    click(&mut rt, "absent-invite");
    assert_eq!((sends(&rt), invites(&rt)), (0, 1));
    // The frames after the answer send it.
    wait(&mut rt, "the invite", |s| {
        s.view_state().absent_invite.state == InviteState::Done
    });
    assert!(!asked(&rt));
    assert_eq!((sends(&rt), invites(&rt)), (1, 1));
    assert!(rt.state.composer_doc().is_empty());
    // Now in the channel: the next one goes at once.
    mention_again(&mut rt);
    enter(&mut rt);
    assert!(!asked(&rt));
    assert_eq!(sends(&rt), 2);
}

fn mention_again(rt: &mut Runtime<State>) {
    type_text(rt, "@barbara");
    press(rt, Key::Enter, Mods::NONE);
}

#[test]
fn cancel_while_inviting_sends_nothing() {
    let mut rt = runtime();
    mention(&mut rt);
    enter(&mut rt);
    click(&mut rt, "absent-invite");
    press(&mut rt, Key::Escape, Mods::NONE);
    wait(&mut rt, "the invite", |s| {
        s.view_state().absent_invite.state == InviteState::Done
    });
    assert!(!asked(&rt));
    assert_eq!(sends(&rt), 0);
    assert!(!rt.state.composer_doc().is_empty());
}

#[test]
fn leaving_the_channel_while_inviting_sends_nothing() {
    let mut rt = runtime();
    mention(&mut rt);
    enter(&mut rt);
    click(&mut rt, "absent-invite");
    let mut view = rt.state.view_state().clone();
    view.selected = Some("CDEMOGEN".into());
    rt.state.publish_view(std::sync::Arc::new(view));
    wait(&mut rt, "the invite", |s| {
        s.view_state().absent_invite.state == InviteState::Done
    });
    assert!(!asked(&rt));
    assert_eq!(sends(&rt), 0);
}

#[test]
fn a_refused_invite_keeps_the_message_and_send_anyway_works() {
    let mut rt = runtime();
    mention(&mut rt);
    enter(&mut rt);
    click(&mut rt, "absent-invite");
    rt.state.edit_view(|v| {
        v.absent_invite.request = 1;
        v.absent_invite.state = InviteState::Failed("Guest accounts can't do this.".into());
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(asked(&rt) && has_text(&rt, "Guest accounts can't do this."));
    assert_eq!(sends(&rt), 0);
    click(&mut rt, "absent-send");
    settle(&mut rt);
    assert_eq!(sends(&rt), 1);
}

#[test]
fn the_everyone_question_comes_first_and_each_is_asked_once() {
    let mut rt = runtime();
    type_text(&mut rt, "@channel");
    press(&mut rt, Key::Enter, Mods::NONE);
    mention(&mut rt);
    enter(&mut rt);
    assert!(has_key(&rt, "broadcast-confirm") && !asked(&rt));
    enter(&mut rt);
    assert!(asked(&rt) && !has_key(&rt, "broadcast-confirm"));
    assert_eq!(sends(&rt), 0);
    click(&mut rt, "absent-send");
    settle(&mut rt);
    assert!(!asked(&rt) && !has_key(&rt, "broadcast-confirm"));
    assert_eq!(sends(&rt), 1);
}

#[test]
fn a_thread_reply_asks_too() {
    let mut rt = runtime();
    open(&mut rt, "CDEMOGEN");
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0);
    let ts = root.expect("a thread root").ts.clone();
    rt.click(&format!("replies-{ts}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    mention(&mut rt);
    enter(&mut rt);
    assert!(asked(&rt));
    click(&mut rt, "absent-send");
    settle(&mut rt);
    assert_eq!(sends(&rt), 1);
}

#[test]
fn a_command_does_not_ask() {
    let mut rt = runtime();
    type_text(&mut rt, "/me ");
    mention(&mut rt);
    enter(&mut rt);
    assert!(!asked(&rt));
    assert_eq!(count(&rt, |c| matches!(c, Command::RunSlash { .. })), 1);
}

#[test]
fn switching_workspace_while_inviting_sends_nothing() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, false);
    rt.poll = Some(ui::poll);
    open(&mut rt, "CDEMORND");
    mention(&mut rt);
    let doc = rt.state.composer_doc();
    enter(&mut rt);
    click(&mut rt, "absent-invite");
    rt.state.notification_clicked_in("TDEMO2", "CNWLGEN", None);
    settle(&mut rt);
    rt.state.notification_clicked_in("TDEMO", "CDEMORND", None);
    wait(&mut rt, "the invite", |s| {
        s.view_state().absent_invite.state == InviteState::Done
    });
    assert!(!asked(&rt));
    assert_eq!(sends(&rt), 0);
    assert_eq!(rt.state.composer_doc(), doc);
}

#[test]
fn files_and_the_channel_tick_stay_for_the_send_after_the_question() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rt = runtime();
    open(&mut rt, "CDEMOGEN");
    let root = (rt.state.view_state().messages.iter()).find(|m| m.reply_count > 0);
    let ts = root.expect("a thread root").ts.clone();
    rt.click(&format!("replies-{ts}"));
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    mention(&mut rt);
    let file = tmp.path().join("people-absent.txt");
    std::fs::write(&file, b"x").unwrap();
    let r = support::info(&rt, "thread-header")
        .expect("the thread")
        .rect;
    rt.drop_files(vec![file], Some((r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)));
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "the file", |s| {
        !s.view_state().pending_files.is_empty()
    });
    click(&mut rt, "thread-broadcast");
    enter(&mut rt);
    assert!(asked(&rt));
    click(&mut rt, "absent-send");
    wait(&mut rt, "the reply with its file", |s| {
        let thread = s.view_state().thread.as_ref();
        let last = thread.and_then(|t| t.rows.last());
        last.is_some_and(|m| m.files.iter().any(|f| f.name.starts_with("people-absent")))
    });
    let broadcast = rt.state.sent_commands().iter().find_map(|c| match c {
        Command::SendDoc { broadcast, .. } => Some(*broadcast),
        _ => None,
    });
    assert_eq!(broadcast, Some(true));
}

#[test]
fn a_kept_draft_with_a_mention_asks_for_the_list() {
    let mut rt = runtime();
    mention(&mut rt);
    open(&mut rt, "CDEMOGEN");
    let before = checks(&rt);
    open(&mut rt, "CDEMORND");
    assert!(checks(&rt) > before);
}
