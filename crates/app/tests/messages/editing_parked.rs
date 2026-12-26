//! An open message edit survives leaving its rows: a channel switch, a jump that replaces them, a
//! closed thread. It comes back with its row, without the focus, and nothing is sent. Headless, on
//! demo data with messages sent by the test.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, Doc, KeptEdit, SearchStatus};
use std::sync::Arc;
use support::{
    channel, count, demo_runtime_keys, focused_key, has_key, hover, info, press, settle, type_text,
    wait, wait_sent, wait_state,
};

const HOME: &str = "CDEMOFIRE";
const AWAY: &str = "CDEMOGEN";

fn open(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    wait(rt, id, |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(id) && !v.messages.is_empty()
    });
}

fn start() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    rt.state.open_channel(HOME);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(HOME) && s.view_state().messages.len() > 20
    });
    rt
}

/// Empties the focused field.
fn clear(rt: &mut Runtime<State>) {
    press(rt, Key::Command('a'), Mods::CMD);
    press(rt, Key::Backspace, Mods::NONE);
}

/// Sends `text` from the channel's composer and returns the message's ts.
fn send(rt: &mut Runtime<State>, text: &str) -> String {
    rt.click("composer-input");
    clear(rt);
    type_text(rt, text);
    press(rt, Key::Enter, Mods::NONE);
    wait_sent(rt, text, |s| &s.view_state().messages)
}

/// Up in the empty composer, then `more` typed in bold at the end.
fn edit_newest(rt: &mut Runtime<State>, ts: &str, more: &str) -> Doc {
    press(rt, Key::Up, Mods::NONE);
    settle(rt);
    assert_eq!(rt.state.editing(), Some(ts));
    press(rt, Key::Command('b'), Mods::CMD);
    type_text(rt, more);
    rt.state.edit_field_doc().unwrap()
}

/// Edits the message `ts` from its More menu.
fn edit_from_menu(rt: &mut Runtime<State>, ts: &str) {
    hover(rt, ts);
    rt.click(&format!("more-{ts}"));
    settle(rt);
    rt.click("menu-edit");
    settle(rt);
}

fn nothing_sent(rt: &Runtime<State>) {
    let writes = |c: &Command| matches!(c, Command::EditDoc { .. } | Command::Delete { .. });
    assert_eq!(count(rt, writes), 0);
}

/// The box is back as it was, and the typing focus stayed in the message box.
fn came_back(rt: &Runtime<State>, ts: &str, doc: &Doc) {
    assert_eq!(rt.state.editing(), Some(ts));
    assert_eq!(rt.state.edit_field_doc().as_ref(), Some(doc));
    assert!(has_key(rt, "edit-input"), "the box is drawn");
    assert_eq!(focused_key(rt).as_deref(), Some("composer-input"));
}

#[test]
fn a_channel_switch_keeps_the_edit_and_its_selection() {
    let mut rt = start();
    let ts = send(&mut rt, "first words");
    let doc = edit_newest(&mut rt, &ts, " and more");
    press(&mut rt, Key::Command('a'), Mods::CMD);
    open(&mut rt, AWAY);
    assert_eq!(rt.state.editing(), None);
    assert!(!has_key(&rt, "edit-input"));

    // The rows and the box land in one frame.
    rt.click(HOME);
    wait_state(&mut rt.state, "back", |s| {
        s.view_state().messages.iter().any(|m| m.ts == ts)
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    let height = |rt: &Runtime<State>| info(rt, &ts).expect("the row").rect[3];
    let first = height(&rt);
    assert!(has_key(&rt, "edit-input"), "there in the first frame");
    settle(&mut rt);
    assert_eq!(height(&rt), first, "the box does not ease in");
    came_back(&rt, &ts, &doc);

    // Up from the message box goes into the same box, with its selection: typing replaces it.
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("edit-input"));
    assert_eq!(rt.state.edit_field_doc(), Some(doc));
    type_text(&mut rt, "z");
    assert_eq!(rt.state.edit_field_text(), Some("z"));
    nothing_sent(&rt);
}

/// Searches and clicks the oldest result of the open channel: its window replaces the rows,
/// and `gone` is not in it.
fn jump_to_an_old_message(rt: &mut Runtime<State>, gone: &str) {
    press(rt, Key::Command('g'), Mods::CMD);
    type_text(rt, "the");
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "results", |s| {
        let search = s.view_state().search.as_ref();
        search.is_some_and(|v| v.current().status == SearchStatus::Done)
    });
    let old = {
        let search = rt.state.view_state().search.as_ref().unwrap();
        let rows = search.tabs.messages.rows.iter().rev();
        let mut top = rows.filter(|r| r.channel_id == HOME && r.thread_ts.is_none());
        let r = top.next().expect("an old result");
        format!("{}-{}", r.channel_id, r.ts)
    };
    let whole = |rt: &Runtime<State>| {
        info(rt, &old).is_some_and(|e| (e.visible[3] - e.rect[3]).abs() < 0.5)
    };
    for _ in 0..200 {
        if whole(rt) {
            break;
        }
        rt.wheel(600.0, 400.0, -200.0);
        rt.frame(1.0 / 60.0);
    }
    rt.click(&old);
    wait(rt, "the jumped window", |s| {
        let v = s.view_state();
        v.search.is_none() && v.messages.iter().all(|m| m.ts != gone)
    });
}

#[test]
fn a_jump_that_replaces_the_rows_keeps_the_edit() {
    let mut rt = start();
    let ts = send(&mut rt, "first words");
    let doc = edit_newest(&mut rt, &ts, " and more");
    jump_to_an_old_message(&mut rt, &ts);
    assert_eq!(rt.state.editing(), None);
    assert!(!has_key(&rt, "edit-input"));

    // Back to latest.
    open(&mut rt, HOME);
    wait(&mut rt, "the latest rows", |s| {
        s.view_state().messages.iter().any(|m| m.ts == ts)
    });
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    assert_eq!(rt.state.edit_field_doc(), Some(doc));
    assert_ne!(focused_key(&rt).as_deref(), Some("edit-input"));
    nothing_sent(&rt);
}

#[test]
fn a_closed_thread_keeps_its_edit() {
    let mut rt = start();
    open(&mut rt, AWAY);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    let open_thread = |rt: &mut Runtime<State>| {
        rt.click(&format!("replies-{root}"));
        wait(rt, "the thread", |s| {
            (s.view_state().thread.as_ref()).is_some_and(|t| !t.rows.is_empty())
        });
    };
    open_thread(&mut rt);
    rt.click("thread-composer-input");
    clear(&mut rt);
    type_text(&mut rt, "a reply");
    press(&mut rt, Key::Enter, Mods::NONE);
    let ts = wait_sent(&mut rt, "a reply", |s| {
        &s.view_state().thread.as_ref().unwrap().rows
    });
    let doc = edit_newest(&mut rt, &ts, " and more");
    rt.click("thread-close");
    wait(&mut rt, "no thread", |s| s.view_state().thread.is_none());
    assert_eq!(rt.state.editing(), None);

    open_thread(&mut rt);
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    assert_eq!(rt.state.edit_field_doc(), Some(doc));
    assert_ne!(focused_key(&rt).as_deref(), Some("edit-input"));
    nothing_sent(&rt);
}

#[test]
fn two_channels_each_keep_their_edit() {
    let mut rt = start();
    let here = send(&mut rt, "here");
    let here_doc = edit_newest(&mut rt, &here, " changed");
    open(&mut rt, AWAY);
    let there = send(&mut rt, "there");
    let there_doc = edit_newest(&mut rt, &there, " changed too");
    open(&mut rt, HOME);
    came_back(&rt, &here, &here_doc);
    open(&mut rt, AWAY);
    came_back(&rt, &there, &there_doc);
    nothing_sent(&rt);
}

#[test]
fn a_second_edit_parks_the_first_until_it_is_started_again() {
    let mut rt = start();
    let first = send(&mut rt, "one");
    let second = send(&mut rt, "two");
    edit_from_menu(&mut rt, &first);
    type_text(&mut rt, " kept");
    let doc = rt.state.edit_field_doc().unwrap();
    edit_from_menu(&mut rt, &second);
    assert_eq!(rt.state.editing(), Some(second.as_str()));
    assert_eq!(rt.state.edit_field_text(), Some("two"));

    // Unchanged, it is dropped; the parked one does not come back by itself.
    open(&mut rt, AWAY);
    open(&mut rt, HOME);
    assert_eq!(rt.state.editing(), None);

    edit_from_menu(&mut rt, &first);
    assert_eq!(rt.state.edit_field_doc(), Some(doc));
    nothing_sent(&rt);
}

#[test]
fn cancel_and_escape_leave_nothing_behind() {
    let mut rt = start();
    let ts = send(&mut rt, "words");
    for cancel in [true, false] {
        edit_newest(&mut rt, &ts, " gone");
        // Back through a switch first: a box that returned can be cancelled too.
        open(&mut rt, AWAY);
        open(&mut rt, HOME);
        assert_eq!(rt.state.editing(), Some(ts.as_str()));
        if cancel {
            rt.click("edit-cancel");
        } else {
            press(&mut rt, Key::Up, Mods::NONE);
            press(&mut rt, Key::Escape, Mods::NONE);
        }
        settle(&mut rt);
        open(&mut rt, AWAY);
        open(&mut rt, HOME);
        assert_eq!(rt.state.editing(), None);
        assert!(!has_key(&rt, "edit-input"));
    }
    nothing_sent(&rt);
}

#[test]
fn a_message_deleted_elsewhere_takes_its_edit() {
    let mut rt = start();
    let ts = send(&mut rt, "words");
    edit_newest(&mut rt, &ts, " gone");
    let mut without = rt.state.view_state().clone();
    without.messages.retain(|m| m.ts != ts);
    without.last_own_ts = None;
    open(&mut rt, AWAY);
    // Back, and the message is not there any more.
    rt.state.publish_view(Arc::new(without));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(channel(&rt), HOME);
    assert_eq!(rt.state.editing(), None);
    assert!(!has_key(&rt, "edit-input"));
    nothing_sent(&rt);
}

/// The delete confirm from an open edit's message leaves no parked box behind.
#[test]
fn delete_forgets_a_parked_edit() {
    let mut rt = start();
    let first = send(&mut rt, "one");
    let second = send(&mut rt, "two");
    edit_from_menu(&mut rt, &first);
    type_text(&mut rt, " kept");
    edit_from_menu(&mut rt, &second);
    let before = rt.state.view_state().clone();
    hover(&mut rt, &first);
    rt.click(&format!("more-{first}"));
    settle(&mut rt);
    rt.click("menu-delete");
    settle(&mut rt);
    rt.click("delete-confirm-delete");
    wait(&mut rt, "the delete", |s| {
        s.view_state().messages.iter().all(|m| m.ts != first)
    });
    // Were the row ever shown again, its edit starts from the message.
    rt.state.publish_view(Arc::new(before));
    rt.invalidate();
    settle(&mut rt);
    edit_from_menu(&mut rt, &first);
    assert_eq!(rt.state.edit_field_text(), Some("one"));
}

/// A box that came back without the focus is not typing: the list's keys work.
#[test]
fn a_returned_box_without_the_focus_leaves_the_keys() {
    let mut rt = start();
    let ts = send(&mut rt, "words");
    let doc = edit_newest(&mut rt, &ts, " more");
    open(&mut rt, AWAY);
    open(&mut rt, HOME);
    came_back(&rt, &ts, &doc);
    let marks = |rt: &Runtime<State>| count(rt, |c| matches!(c, Command::MarkRead { .. }));
    let before = marks(&rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(marks(&rt), before + 1, "Esc marks read");
    press(&mut rt, Key::Escape, Mods::SHIFT);
    assert_eq!(count(&rt, |c| matches!(c, Command::MarkAllRead)), 1);
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
    nothing_sent(&rt);
}

/// Saved in the thread, the older text parked for the channel's row is gone.
#[test]
fn a_save_forgets_the_box_parked_in_the_other_pane() {
    let mut rt = start();
    let ts = send(&mut rt, "root");
    edit_from_menu(&mut rt, &ts);
    type_text(&mut rt, " old");
    rt.state.notification_clicked(HOME, Some(&ts));
    wait(&mut rt, "the thread", |s| {
        (s.view_state().thread.as_ref()).is_some_and(|t| !t.rows.is_empty())
    });
    let row = format!("thread-{ts}");
    hover(&mut rt, &row);
    rt.click(&format!("thread-more-{ts}"));
    settle(&mut rt);
    rt.click("menu-edit");
    settle(&mut rt);
    assert_eq!(rt.state.edit_field_text(), Some("root"));
    type_text(&mut rt, " new");
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the save", |s| {
        let rows = &s.view_state().messages;
        rows.iter().any(|m| m.ts == ts && m.edited)
    });
    edit_from_menu(&mut rt, &ts);
    assert_eq!(rt.state.edit_field_text(), Some("root new"));
}

/// The box open in the thread cancelled, or put back to how it opened: the text parked for the
/// channel's row is what core keeps.
#[test]
fn a_cancel_keeps_the_box_parked_in_the_other_pane() {
    let mut rt = start();
    let ts = send(&mut rt, "root");
    edit_from_menu(&mut rt, &ts);
    type_text(&mut rt, " old");
    let parked = rt.state.edit_field_doc().unwrap();
    rt.state.notification_clicked(HOME, Some(&ts));
    wait(&mut rt, "the thread", |s| {
        (s.view_state().thread.as_ref()).is_some_and(|t| !t.rows.is_empty())
    });
    let row = format!("thread-{ts}");
    hover(&mut rt, &row);
    rt.click(&format!("thread-more-{ts}"));
    settle(&mut rt);
    rt.click("menu-edit");
    settle(&mut rt);
    type_text(&mut rt, "x");
    assert_eq!(kept(&rt, &ts), Some(rt.state.edit_field_doc()));
    press(&mut rt, Key::Backspace, Mods::NONE);
    assert_eq!(kept(&rt, &ts), Some(Some(parked.clone())), "put back");
    type_text(&mut rt, " new");
    assert_eq!(kept(&rt, &ts), Some(rt.state.edit_field_doc()));
    rt.click("edit-cancel");
    settle(&mut rt);
    assert_eq!(kept(&rt, &ts), Some(Some(parked)), "cancelled");
    nothing_sent(&rt);
}

/// The link dialog belongs to the box it was opened for.
#[test]
fn the_link_dialog_goes_with_its_edit() {
    let mut rt = start();
    let ts = send(&mut rt, "words");
    let doc = edit_newest(&mut rt, &ts, " more");
    press(&mut rt, Key::Command('u'), Mods::CMD.union(Mods::SHIFT));
    settle(&mut rt);
    assert!(has_key(&rt, "link-dialog"));
    rt.state.open_channel(AWAY);
    wait(&mut rt, "away", |s| {
        s.view_state().selected.as_deref() == Some(AWAY)
    });
    settle(&mut rt);
    assert!(!has_key(&rt, "link-dialog"));
    open(&mut rt, HOME);
    assert_eq!(rt.state.edit_field_doc(), Some(doc));
}

// Edits an earlier run left.

/// What core was last told to keep of message `ts`; `None` before it was told anything.
fn kept(rt: &Runtime<State>, ts: &str) -> Option<Option<Doc>> {
    rt.state.sent_drafts().iter().rev().find_map(|c| match c {
        Command::KeepEdit { ts: t, doc, .. } if t == ts => Some(doc.clone()),
        _ => None,
    })
}

/// Goes away and back in a run that starts with the unsaved edits `left`, the newest first.
fn start_with_left(rt: &mut Runtime<State>, left: &[(&str, &str)]) {
    open(rt, AWAY);
    let mut view = rt.state.view_state().clone();
    let left = left.iter().map(|(ts, text)| KeptEdit {
        channel: HOME.into(),
        ts: ts.to_string(),
        in_thread: false,
        doc: Doc::from_draft(text),
    });
    view.kept_edits = Arc::new(left.collect());
    rt.state.publish_view(Arc::new(view));
    open(rt, HOME);
}

#[test]
fn core_keeps_an_edit_while_its_text_differs() {
    let mut rt = start();
    let ts = send(&mut rt, "words");
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(kept(&rt, &ts), None, "nothing typed");
    type_text(&mut rt, "x");
    assert_eq!(kept(&rt, &ts), Some(rt.state.edit_field_doc()));
    press(&mut rt, Key::Backspace, Mods::NONE);
    assert_eq!(kept(&rt, &ts), Some(None), "as it was");
}

#[test]
fn an_edit_of_an_earlier_run_opens_with_its_row() {
    let mut rt = start();
    let first = send(&mut rt, "one");
    let ts = send(&mut rt, "two");
    start_with_left(&mut rt, &[(&ts, "two more"), (&first, "one more")]);
    came_back(&rt, &ts, &Doc::from_draft("two more"));

    // As after a channel switch and back.
    open(&mut rt, AWAY);
    open(&mut rt, HOME);
    came_back(&rt, &ts, &Doc::from_draft("two more"));
    nothing_sent(&rt);

    // The older one waits until its edit is started. Saved, neither is kept.
    edit_from_menu(&mut rt, &first);
    assert_eq!(rt.state.edit_field_text(), Some("one more"));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(kept(&rt, &first), Some(None));
    let saved = |c: &Command| matches!(c, Command::EditDoc { ts, .. } if *ts == first);
    assert_eq!(count(&rt, saved), 1);
    assert!(matches!(kept(&rt, &ts), Some(Some(_))), "still open");
}

#[test]
fn cancel_escape_and_delete_forget_an_edit_of_an_earlier_run() {
    for how in ["cancel", "escape", "delete"] {
        let mut rt = start();
        let ts = send(&mut rt, "words");
        start_with_left(&mut rt, &[(&ts, "words more")]);
        came_back(&rt, &ts, &Doc::from_draft("words more"));
        match how {
            "cancel" => rt.click("edit-cancel"),
            "escape" => {
                press(&mut rt, Key::Up, Mods::NONE);
                press(&mut rt, Key::Escape, Mods::NONE);
            }
            _ => {
                // An emptied box asks to delete.
                press(&mut rt, Key::Up, Mods::NONE);
                settle(&mut rt);
                clear(&mut rt);
                press(&mut rt, Key::Enter, Mods::NONE);
                settle(&mut rt);
                rt.click("delete-confirm-delete");
            }
        }
        settle(&mut rt);
        assert_eq!(rt.state.editing(), None, "{how}");
        assert_eq!(kept(&rt, &ts), Some(None), "{how}");
        open(&mut rt, AWAY);
        open(&mut rt, HOME);
        assert_eq!(rt.state.editing(), None, "{how}");
    }
}
