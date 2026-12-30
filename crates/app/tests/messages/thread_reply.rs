//! The reply box in the Threads view. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime, Tx};
use rusty_slack::ui::State;
use slack_core::{
    Command, ComposerBar, JoinBar, SnippetCommand, ThreadItem, ThreadsCommand, ViewBody,
    composer_key,
};
use std::path::PathBuf;
use std::sync::Arc;
use support::{
    demo_runtime_keys, focused_key, has_key, info, press, settle, step, type_text, wait,
};

const BOX: &str = "card-composer-input";

fn open_threads() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    // Every card drawn.
    rt.set_viewport((1800.0, 4000.0), 1.0);
    let mods = Mods {
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('t'), mods);
    wait(&mut rt, "threads", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.threads().is_some_and(|t| t.items.len() > 1))
    });
    settle(&mut rt);
    rt
}

fn item(rt: &Runtime<State>, n: usize) -> ThreadItem {
    let view = rt.state.view_state().view.as_ref().unwrap();
    view.threads().unwrap().items[n].clone()
}

fn line(i: &ThreadItem) -> String {
    format!("card-reply-line-{}-{}", i.channel, i.thread_ts)
}

fn card(i: &ThreadItem) -> String {
    format!("thread-card-{}-{}", i.channel, i.thread_ts)
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn label(rt: &Runtime<State>, key: &str) -> String {
    let mut all = rt.elements().into_iter();
    let of = |e: &rune::ElementInfo| e.key.as_deref() == Some(key) && !e.exiting;
    all.find_map(|e| of(&e).then_some(e.label).flatten())
        .unwrap_or_default()
}

fn boxes(rt: &Runtime<State>) -> usize {
    let is = |e: &rune::ElementInfo| e.key.as_deref() == Some(BOX) && !e.exiting;
    rt.elements().into_iter().filter(|e| is(e)).count()
}

fn open_pane(rt: &mut Runtime<State>, i: &ThreadItem) {
    click(rt, &card(i));
    let root = i.thread_ts.clone();
    wait(rt, "the thread pane", |s| {
        (s.view_state().thread.as_ref()).is_some_and(|t| t.root_ts == root)
    });
    // The card opened its conversation; back to the list, the thread still beside it.
    click(rt, "top-threads");
    wait(rt, "threads again", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.threads().is_some_and(|t| t.items.len() > 1))
    });
}

fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..200 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("{key} not reached with Tab");
}

#[test]
fn a_reply_from_a_card_goes_to_its_thread_while_another_is_open() {
    let mut rt = open_threads();
    let (a, b) = (item(&rt, 0), item(&rt, 1));
    open_pane(&mut rt, &b);
    rt.state.record_commands();

    click(&mut rt, &line(&a));
    assert_eq!(focused_key(&rt).as_deref(), Some(BOX));
    type_text(&mut rt, "from the card");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let sent = rt.state.sent_commands();
    assert!(
        sent.iter().any(|c| matches!(
            c,
            Command::SendDoc { conversation, thread: Some(t), broadcast: false, .. }
                if *conversation == a.channel && *t == a.thread_ts
        )),
        "{sent:?}"
    );
}

#[test]
fn one_box_at_a_time_made_only_for_the_card_asked() {
    let mut rt = open_threads();
    let (a, b) = (item(&rt, 0), item(&rt, 1));
    assert_eq!(boxes(&rt), 0);
    rt.state.record_commands();
    click(&mut rt, &line(&a));
    type_text(&mut rt, "kept text");
    click(&mut rt, &line(&b));
    assert_eq!(boxes(&rt), 1);
    assert!(has_key(&rt, &line(&a)));
    assert!(label(&rt, &line(&a)).ends_with(", draft: kept text"));
    let opened = |c: &&Command| matches!(c, Command::Threads(ThreadsCommand::BoxOpened { .. }));
    assert_eq!(rt.state.sent_commands().iter().filter(opened).count(), 2);
}

#[test]
fn keyboard_opens_types_sends_and_leaves() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    // Past the card: its rows are not stops, the line is.
    tab_to(&mut rt, &card(&a));
    tab_to(&mut rt, &line(&a));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(BOX));
    rt.state.record_commands();
    type_text(&mut rt, "typed");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let sends = |c: &Command| matches!(c, Command::SendDoc { .. });
    assert!(rt.state.sent_commands().iter().any(sends));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(boxes(&rt), 0);
    assert_eq!(focused_key(&rt), Some(line(&a)));
}

#[test]
fn the_pane_and_the_card_share_the_draft_and_only_one_has_the_box() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    click(&mut rt, &line(&a));
    type_text(&mut rt, "half");
    open_pane(&mut rt, &a);
    assert_eq!(boxes(&rt), 0);
    assert!(label(&rt, &line(&a)).ends_with(", draft: half"));
    // The line of the thread in the pane goes to the pane's box.
    click(&mut rt, &line(&a));
    assert_eq!(boxes(&rt), 0);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
    type_text(&mut rt, " more");
    assert!(label(&rt, &line(&a)).ends_with(", draft: half more"));
}

#[test]
fn a_thread_you_have_not_joined_shows_the_join_bar_and_no_box() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    let mut v = rt.state.view_state().clone();
    let mut data = (**v.view.as_ref().unwrap()).clone();
    if let ViewBody::Threads(t) = &mut data.body {
        let i = &mut t.items[0];
        i.can_reply = false;
        i.composer_bar = Some(ComposerBar::Join(JoinBar {
            channel: i.channel.clone(),
            name: "plans".into(),
            private: false,
            joining: false,
            button_label: "Join plans".into(),
        }));
    }
    v.view = Some(Arc::new(data));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, &line(&a)));
    assert!(has_key(&rt, "card-join-bar"));
    assert_eq!(boxes(&rt), 0);
}

#[test]
fn a_card_whose_bar_ends_hands_its_focus_to_the_reply_line() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    let was = rt.state.view_state().clone();
    let mut v = was.clone();
    let mut data = (**v.view.as_ref().unwrap()).clone();
    if let ViewBody::Threads(t) = &mut data.body {
        for i in t.items.iter_mut().take(2) {
            i.can_reply = false;
            i.composer_bar = Some(ComposerBar::Join(JoinBar {
                channel: i.channel.clone(),
                name: "plans".into(),
                private: false,
                joining: false,
                button_label: "Join plans".into(),
            }));
        }
    }
    v.view = Some(Arc::new(data));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    let buttons: Vec<String> = (rt.elements().into_iter())
        .filter_map(|e| e.key.filter(|k| k.ends_with("join-button")))
        .collect();
    assert!(
        buttons.len() == 2 && buttons[0] != buttons[1],
        "{buttons:?}"
    );
    tab_to(&mut rt, &buttons[0]);
    // As the app takes it, with the focus to move.
    rt.update(|s, tx: &mut Tx| s.wake_with(was.clone(), tx));
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(line(&a)));
}

#[test]
fn a_menu_from_the_keyboard_gives_the_focus_back_to_its_row() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    tab_to(&mut rt, &card(&a));
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    let row = rt.state.focused_message().map(str::to_string);
    assert!(row.is_some(), "a focused row");
    press(&mut rt, Key::Function(10), Mods::SHIFT);
    settle(&mut rt);
    assert!(has_key(&rt, "menu-copy-link"), "Shift+F10 opens the menu");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message().map(str::to_string), row);
    // "t" replies from the row.
    press(&mut rt, Key::Text("t".into()), Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(BOX));
}

/// A listed thread of another conversation than the selected one.
fn elsewhere(rt: &Runtime<State>) -> ThreadItem {
    let view = rt.state.view_state();
    let selected = view.selected.clone();
    let list = view.view.as_ref().unwrap().threads().unwrap();
    let mut items = list.items.iter();
    let found = items.find(|i| Some(&i.channel) != selected.as_ref() && i.can_reply);
    found.expect("a thread elsewhere").clone()
}

fn key_of(i: &ThreadItem) -> String {
    composer_key(&i.channel, Some(&i.thread_ts))
}

/// The box of a thread elsewhere, with the app's poll for what a command opens.
fn box_elsewhere() -> (Runtime<State>, ThreadItem) {
    let mut rt = open_threads();
    rt.poll = Some(rusty_slack::ui::poll);
    let a = elsewhere(&rt);
    click(&mut rt, &line(&a));
    (rt, a)
}

/// Sends `text` from the focused box and waits until a command's answer is there.
fn command(rt: &mut Runtime<State>, text: &str) {
    let seq = |s: &State| s.view_state().slash_open.as_ref().map_or(0, |o| o.seq);
    let before = seq(&rt.state);
    type_text(rt, &format!("{text} "));
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, text, |s| seq(s) > before);
}

#[test]
fn a_snippet_from_a_card_goes_to_its_thread() {
    let (mut rt, a) = box_elsewhere();
    command(&mut rt, "/snippet");
    assert_eq!(focused_key(&rt).as_deref(), Some("snippet-content"));
    type_text(&mut rt, "x");
    rt.state.record_commands();
    click(&mut rt, "snippet-create");
    let sent = rt.state.sent_commands();
    let to = |c: &Command| matches!(c, Command::Snippet(SnippetCommand::Send { key, .. }) if *key == key_of(&a));
    assert!(sent.iter().any(to), "{sent:?}");
}

#[test]
fn what_a_command_opens_is_about_the_cards_channel() {
    let (mut rt, a) = box_elsewhere();
    command(&mut rt, "/notifications");
    rt.state.record_commands();
    click(&mut rt, "bell-mentions");
    let sent = format!("{:?}", rt.state.sent_commands());
    assert!(sent.contains(&a.channel), "{sent}");
    let (mut rt, a) = box_elsewhere();
    command(&mut rt, "/description");
    wait(&mut rt, "the form", |s| {
        (s.view_state().details.as_ref()).is_some_and(|d| d.loaded && d.conversation == a.channel)
    });
    assert!(has_key(&rt, "form-input"));
    press(&mut rt, Key::Escape, Mods::NONE);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
}

#[test]
fn an_unknown_command_from_a_card_shows_its_reason() {
    let (mut rt, _) = box_elsewhere();
    type_text(&mut rt, "/nosuchthing ");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let shown = rt
        .elements()
        .into_iter()
        .any(|e| (e.key.as_deref()).is_some_and(|k| k.starts_with("card-ephemeral-label-")));
    assert!(shown, "{:?}", rt.state.view_state().ephemerals);
}

#[test]
fn a_dialog_from_a_card_box_gives_it_the_focus_back() {
    let (mut rt, _) = box_elsewhere();
    for key in ['k', ','] {
        press(&mut rt, Key::Command(key), Mods::CMD);
        settle(&mut rt);
        assert_ne!(focused_key(&rt).as_deref(), Some(BOX), "{key}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert_eq!(focused_key(&rt).as_deref(), Some(BOX), "{key}");
    }
}

#[test]
fn cmd_o_picks_files_for_the_card_and_they_reach_its_thread() {
    let (mut rt, a) = box_elsewhere();
    let dir = tempfile::tempdir().unwrap();
    let path: PathBuf = dir.path().join("notes.txt");
    std::fs::write(&path, b"notes").unwrap();
    rt.state.record_commands();
    press(&mut rt, Key::Command('o'), Mods::CMD);
    assert!(rt.file_dialog().is_some(), "Cmd+O opens the file dialog");
    rt.resolve_file_dialog_files(Some(vec![path])).unwrap();
    let key = key_of(&a);
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "the upload", |s| {
        let strip = s.view_state().pending_files.get(&key);
        strip.is_some_and(|f| f.files.iter().all(|f| f.progress.is_none()))
    });
    click(&mut rt, BOX);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let sent = rt.state.sent_commands();
    let to = |c: &Command| {
        matches!(c, Command::SendDoc { conversation, thread: Some(t), .. }
            if *conversation == a.channel && *t == a.thread_ts)
    };
    assert!(sent.iter().any(to), "{sent:?}");
}

#[test]
fn also_send_ticked_on_a_card_goes_to_the_channel_too() {
    let (mut rt, a) = box_elsewhere();
    click(&mut rt, "card-broadcast");
    type_text(&mut rt, "both");
    rt.state.record_commands();
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    if has_key(&rt, "broadcast-confirm") {
        click(&mut rt, "broadcast-confirm");
    }
    let sent = rt.state.sent_commands();
    let both = |c: &Command| matches!(c, Command::SendDoc { thread: Some(t), broadcast: true, .. } if *t == a.thread_ts);
    assert!(sent.iter().any(both), "{sent:?}");
}

#[test]
fn up_in_an_empty_card_box_edits_your_last_reply_there() {
    let mut rt = open_threads();
    let list = rt.state.view_state().view.clone().unwrap();
    let mut items = list.threads().unwrap().items.iter();
    let a = items.find(|i| i.last_own_ts.is_some() && i.can_reply);
    let a = a.expect("a thread with a reply of yours").clone();
    click(&mut rt, &line(&a));
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), a.last_own_ts.as_deref());
}

#[test]
fn a_box_scrolled_far_out_keeps_its_text_and_takes_no_other_boxs_typing() {
    let mut rt = open_threads();
    rt.set_viewport((1200.0, 500.0), 1.0);
    settle(&mut rt);
    // Enough cards below the first that it leaves the list's sight.
    let mut v = rt.state.view_state().clone();
    let mut data = (**v.view.as_ref().unwrap()).clone();
    if let ViewBody::Threads(t) = &mut data.body {
        for n in 0..30 {
            let mut more = t.items[1].clone();
            more.thread_ts = format!("{n}.000001");
            t.items.push(more);
        }
    }
    v.view = Some(Arc::new(data));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(&mut rt);
    let a = item(&rt, 0);
    click(&mut rt, &line(&a));
    type_text(&mut rt, "kept");
    rt.state.record_commands();
    for _ in 0..40 {
        rt.wheel(900.0, 300.0, -600.0);
        settle(&mut rt);
    }
    assert_eq!(boxes(&rt), 0, "the card is out of sight");
    type_text(&mut rt, "zzz");
    for _ in 0..40 {
        rt.wheel(900.0, 300.0, 600.0);
        settle(&mut rt);
    }
    let sent = format!("{:?}", rt.state.sent_commands());
    assert!(!sent.contains("zzz"), "{sent}");
    assert_eq!(label(&rt, BOX), a.reply_line("").label);
    click(&mut rt, BOX);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    let sent = format!("{:?}", rt.state.sent_commands());
    assert!(sent.contains("SendDoc") && sent.contains("kept"), "{sent}");
}

#[test]
fn arrows_leave_the_thread_pane_alone_and_go_on_from_the_card_with_the_focus() {
    let mut rt = open_threads();
    let a = item(&rt, 0);
    open_pane(&mut rt, &a);
    click(&mut rt, "thread-composer-input");
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    let newest = rt.state.focused_message().map(str::to_string);
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    let above = rt.state.focused_message().map(str::to_string);
    let replies: Vec<String> = (rt.state.view_state().thread.as_ref().unwrap().rows.iter())
        .map(|m| m.ts.clone())
        .collect();
    assert!(above != newest && above.is_some_and(|t| replies.contains(&t)));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));

    tab_to(&mut rt, &line(&a));
    // Reading `a` may have put the list in another order.
    let at = (0..)
        .find(|n| item(&rt, *n).thread_ts == a.thread_ts)
        .unwrap();
    let next = item(&rt, at + 1).rows[0].ts.clone();
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.focused_message(), Some(next.as_str()));
}

#[test]
fn a_box_opens_without_a_jump_and_ends_in_view() {
    let mut rt = open_threads();
    rt.set_viewport((1200.0, 700.0), 1.0);
    settle(&mut rt);
    // The lowest line in sight: its box does not fit where it is.
    let list = info(&rt, "view-threads").unwrap().rect;
    let bottom = list[1] + list[3];
    let shown = |rt: &Runtime<State>, key: &str| info(rt, key).map(|e| e.rect);
    let a = (0..3)
        .map(|n| item(&rt, n))
        .filter(|i| shown(&rt, &line(i)).is_some_and(|r| r[1] + r[3] <= bottom))
        .last()
        .expect("a line in sight");
    let area = format!("card-reply-{}-{}", a.channel, a.thread_ts);
    let was = shown(&rt, &area).unwrap();
    let before = was[3];
    let r = shown(&rt, &line(&a)).unwrap();
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let mut heights = vec![before];
    let mut tops = vec![was[1]];
    for _ in 0..30 {
        step(&mut rt, 1.0 / 60.0);
        heights.push(shown(&rt, &area).unwrap()[3]);
        tops.push(shown(&rt, &area).unwrap()[1]);
    }
    settle(&mut rt);
    let after = shown(&rt, &area).unwrap();
    let grown = after[3] - before;
    assert!(grown > 20.0, "it grew: {heights:?}");
    assert!(
        heights
            .windows(2)
            .all(|w| (w[1] - w[0]).abs() < grown * 0.6),
        "no jump: {heights:?}"
    );
    // What the list scrolls to keep it in sight moves with it.
    tops.push(after[1]);
    assert!(
        tops.windows(2).all(|w| (w[1] - w[0]).abs() < grown * 0.6),
        "no jump up: {tops:?}"
    );
    assert!(after[1] + after[3] <= bottom + 0.5, "{after:?} {list:?}");
}

#[test]
fn a_card_that_goes_hands_the_focus_in_its_box_on() {
    let mut rt = open_threads();
    let (a, b) = (item(&rt, 0), item(&rt, 1));
    for keep in [1, 0] {
        let first = item(&rt, 0);
        click(&mut rt, &line(&first));
        assert_eq!(focused_key(&rt).as_deref(), Some(BOX));
        let mut v = rt.state.view_state().clone();
        let mut data = (**v.view.as_ref().unwrap()).clone();
        if let ViewBody::Threads(t) = &mut data.body {
            t.items.retain(|i| i.thread_ts != first.thread_ts);
            t.items.truncate(keep);
        }
        v.view = Some(Arc::new(data));
        rt.update(|s, tx: &mut Tx| s.wake_with(v, tx));
        settle(&mut rt);
        let at = focused_key(&rt);
        match keep {
            0 => assert!(at.is_some(), "the list's first control"),
            _ => assert_eq!(at, Some(card(&b)), "after {}", card(&a)),
        }
    }
}
