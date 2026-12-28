//! The join bar in place of the message box of a channel you are not in. Headless, on the main
//! demo, where #book-club is one to join.

use crate::support;
use rune::{Env, Key, Mods, Runtime, Tx};
use rusty_slack::ui::{self, State};
use slack_core::{ChannelAdminCommand, Command, ComposerBar, ViewState};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use support::{
    count, demo_runtime_keys, demo_state, focused_key, has_key, has_text, info, press, settle,
    type_text, wait,
};

const BOOK_CLUB: &str = "CDEMOBOOK";

/// Takes the core's views as the app does (`wake_refresh`) until `done`, then lets it settle.
pub(crate) fn woken(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

pub(crate) fn visit(mut rt: Runtime<State>) -> Runtime<State> {
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt.state.open_channel(BOOK_CLUB);
    woken(&mut rt, "the visited channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(BOOK_CLUB)
            && !v.messages.is_empty()
            && v.composer_bar.is_some()
    });
    rt
}

pub(crate) fn click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn joins(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::JoinShown { .. }))
}

fn listed(s: &State) -> bool {
    let rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
    rows.into_iter().any(|r| r.id == BOOK_CLUB)
}

#[test]
fn the_bar_replaces_the_box_and_nothing_can_be_written() {
    let mut rt = visit(demo_runtime_keys());
    assert!(has_key(&rt, "join-bar"));
    assert!(has_text(&rt, "#book-club"));
    for gone in ["composer", "composer-input", "composer-send"] {
        assert!(!has_key(&rt, gone), "{gone}");
    }
    let button = info(&rt, "join-button").expect("the button");
    assert_eq!(button.label.as_deref(), Some("Join #book-club"));

    let before = rt.state.sent_commands().len();
    type_text(&mut rt, "hello");
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.paste("pasted");
    rt.drop_files(vec![PathBuf::from("/nowhere/t.png")], Some((700.0, 400.0)));
    press(&mut rt, Key::Command('o'), Mods::CMD);
    settle(&mut rt);
    let wrote = &rt.state.sent_commands()[before..];
    assert!(
        !wrote
            .iter()
            .any(|c| matches!(c, Command::Send { .. } | Command::AttachFiles { .. })),
        "{wrote:?}"
    );
    assert!(rt.state.sent_drafts().is_empty());
    assert!(!has_key(&rt, "composer-input"));
}

#[test]
fn joining_brings_the_box_back_with_the_focus() {
    let mut rt = visit(demo_runtime_keys());
    let first = rt.state.view_state().messages[0].ts.clone();
    let top = info(&rt, &first).expect("the first message").rect;
    assert!(!listed(&rt.state));
    click(&mut rt, "join-button");
    woken(&mut rt, "the join", |s| {
        s.view_state().composer_bar.is_none()
    });
    assert_eq!(joins(&rt), 1);
    assert!(!has_key(&rt, "join-bar"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    assert!(listed(&rt.state));
    assert_eq!(rt.state.view_state().selected.as_deref(), Some(BOOK_CLUB));
    // A list that was not scrolled keeps its messages where the bottom edge puts them.
    let now = info(&rt, &first).expect("the first message").rect;
    assert!(now[1] <= top[1], "{now:?} {top:?}");
    type_text(&mut rt, "hi");
    settle(&mut rt);
    assert!(!rt.state.sent_drafts().is_empty());
}

/// Through a message link, no view offers a box for the channel you are not in.
#[test]
fn a_message_link_there_never_shows_a_box() {
    let mut rt = visit(demo_runtime_keys());
    let ts = rt.state.view_state().messages[0].ts.clone();
    rt.state.open_channel("CDEMOENG");
    woken(&mut rt, "another channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some("CDEMOENG") && !v.messages.is_empty()
    });
    rt.state.send(Command::OpenLinked {
        channel: BOOK_CLUB.into(),
        ts: Some(ts),
        thread_ts: None,
    });
    woken(&mut rt, "the message", |s| {
        let v = s.view_state();
        let there = v.selected.as_deref() == Some(BOOK_CLUB);
        assert!(!there || v.composer_bar.is_some(), "a box");
        there && !v.messages.is_empty()
    });
    assert!(has_key(&rt, "join-bar"));
    assert!(!has_key(&rt, "composer-input"));
}

#[test]
fn a_thread_there_shows_the_bar_too() {
    let mut rt = visit(demo_runtime_keys());
    let root = rt.state.view_state().messages[0].ts.clone();
    rt.state.notification_clicked(BOOK_CLUB, Some(&root));
    woken(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.composer_bar.is_some())
    });
    assert!(has_key(&rt, "thread-join-bar"));
    assert!(!has_key(&rt, "thread-composer-input"));
    click(&mut rt, "thread-join-button");
    woken(&mut rt, "the join", |s| {
        let v = s.view_state();
        v.composer_bar.is_none() && v.thread.as_ref().is_some_and(|t| t.composer_bar.is_none())
    });
    assert!(has_key(&rt, "composer-input"));
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
}

/// The real join takes a while: its disabled button must not hand the focus to a name.
#[test]
fn a_join_seen_running_still_ends_in_the_box() {
    for in_thread in [false, true] {
        let mut rt = visit(demo_runtime_keys());
        let (button, input) = if in_thread {
            let root = rt.state.view_state().messages[0].ts.clone();
            rt.state.notification_clicked(BOOK_CLUB, Some(&root));
            woken(&mut rt, "the thread", |s| {
                let t = s.view_state().thread.as_ref();
                t.is_some_and(|t| t.composer_bar.is_some())
            });
            ("thread-join-button", "thread-composer-input")
        } else {
            ("join-button", "composer-input")
        };
        let joining = running(rt.state.view_state(), true);
        click(&mut rt, button);
        rt.update(|s, tx: &mut Tx| s.wake_with(joining, tx));
        rt.frame(1.0 / 60.0);
        woken(&mut rt, "the join", |s| {
            let v = s.view_state();
            v.composer_bar.is_none() && v.thread.as_ref().is_none_or(|t| t.composer_bar.is_none())
        });
        assert_eq!(focused_key(&rt).as_deref(), Some(input));
    }
}

/// Sets whether the unarchive or join of every bar in `view` runs.
pub(crate) fn running(view: &ViewState, on: bool) -> ViewState {
    let mut view = view.clone();
    let thread = view
        .open
        .thread
        .as_mut()
        .and_then(|t| t.composer_bar.as_mut());
    for bar in [view.open.composer_bar.as_mut(), thread]
        .into_iter()
        .flatten()
    {
        match bar {
            ComposerBar::Join(bar) => bar.joining = on,
            ComposerBar::Archived(bar) => bar.unarchiving = on,
            ComposerBar::Pending => {}
        }
    }
    view
}

pub(crate) fn take(rt: &mut Runtime<State>, view: ViewState) {
    rt.update(|s, tx: &mut Tx| s.wake_with(view, tx));
    settle(rt);
}

#[test]
fn a_failed_join_gives_the_focus_back_to_the_button() {
    for in_thread in [false, true] {
        let mut rt = visit(demo_runtime_keys());
        let mut button = "join-button";
        if in_thread {
            let root = rt.state.view_state().messages[0].ts.clone();
            rt.state.notification_clicked(BOOK_CLUB, Some(&root));
            woken(&mut rt, "the thread", |s| {
                let t = s.view_state().thread.as_ref();
                t.is_some_and(|t| t.composer_bar.is_some())
            });
            button = "thread-join-button";
        }
        let before = rt.state.view_state().clone();
        click(&mut rt, button);
        take(&mut rt, running(&before, true));
        assert_ne!(focused_key(&rt).as_deref(), Some(button));
        take(&mut rt, running(&before, false));
        assert_eq!(focused_key(&rt).as_deref(), Some(button));

        // The keyboard moved on while it ran: it stays there.
        take(&mut rt, running(&before, true));
        press(&mut rt, Key::Tab, Mods::NONE);
        settle(&mut rt);
        let moved = focused_key(&rt);
        assert!(moved.is_some());
        take(&mut rt, running(&before, false));
        assert_eq!(focused_key(&rt), moved);
    }
}

#[test]
fn a_failed_unarchive_gives_the_focus_back_to_the_button() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    archive(&mut rt);
    let before = rt.state.view_state().clone();
    click(&mut rt, "join-button");
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    take(&mut rt, running(&before, true));
    assert_ne!(focused_key(&rt).as_deref(), Some("join-button"));
    take(&mut rt, running(&before, false));
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
}

#[test]
fn a_narrow_window_keeps_the_button_whole() {
    let mut rt = Runtime::new(demo_state(), ui::view, (640.0, 600.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    let mut rt = visit(rt);
    let short = info(&rt, "join-button").expect("the button").rect;
    rt.state.edit_view(|v| {
        if let Some(ComposerBar::Join(bar)) = &mut v.composer_bar {
            bar.name = "a-very-long-channel-name-".repeat(6);
        }
    });
    rt.invalidate();
    settle(&mut rt);
    let bar = info(&rt, "join-bar").expect("the bar").rect;
    let button = info(&rt, "join-button").expect("the button").rect;
    assert!((button[2] - short[2]).abs() < 0.5, "{button:?} {short:?}");
    assert!(button[0] >= bar[0] && button[0] + button[2] <= bar[0] + bar[2]);
    assert!(bar[0] + bar[2] <= 640.0, "{bar:?}");
}

/// The toast sits above the box: with the bar in its place it must still show (a refused join).
#[test]
fn a_toast_shows_above_the_bar() {
    let mut rt = visit(demo_runtime_keys());
    let text = "Couldn't join #book-club. Try again.";
    rt.state.edit_view(|v| {
        v.toast = Some(slack_core::Toast {
            text: text.into(),
            undo: None,
            label: "Undo".into(),
            seq: 7,
        })
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_text(&rt, text));
    // Above the bar, as above the box.
    let toast = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(text) && !e.exiting)
        .expect("the toast")
        .rect;
    let bar = info(&rt, "join-bar").expect("the bar").rect;
    assert!(
        toast[1] + toast[3] <= bar[1] && bar[1] - toast[1] < 120.0,
        "{toast:?} {bar:?}"
    );
}

/// A bar that goes while the keyboard is on a message leaves the focus there.
#[test]
fn a_bar_that_goes_leaves_a_focused_message_alone() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    let held = rt.state.focused_message().map(str::to_string);
    assert!(held.is_some());
    // The bar as if you had left the channel, then you join in another client.
    rt.state.edit_view(|v| {
        v.composer_bar = Some(ComposerBar::Join(slack_core::JoinBar {
            channel: v.selected.clone().unwrap_or_default(),
            name: "here".into(),
            private: false,
            joining: false,
            button_label: "Join #here".into(),
        }))
    });
    rt.invalidate();
    settle(&mut rt);
    rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
    settle(&mut rt);
    assert!(!has_key(&rt, "join-bar"));
    assert_eq!(rt.state.focused_message(), held.as_deref());
    assert_ne!(focused_key(&rt).as_deref(), Some("composer-input"));
}

/// While Slack has not named a channel the card stands exactly where the box does, with nothing
/// to type in or press, and the box comes back in the same place with the focus.
#[test]
fn the_neutral_card_gives_way_to_the_box_without_a_jump() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let channel = rt.state.view_state().selected.clone().unwrap();
    let root = rt.state.view_state().messages[0].ts.clone();
    rt.state.notification_clicked(&channel, Some(&root));
    woken(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    let rect = |rt: &Runtime<State>, key: &str| info(rt, key).expect(key).rect;
    // The strip shown, hidden by Aa, and folded by a low window though not hidden.
    for strip in ["shown", "hidden", "low"] {
        if strip != "shown" {
            click(&mut rt, "composer-aa");
            settle(&mut rt);
        }
        if strip == "low" {
            rt.set_system_text_scale(2.0);
            settle(&mut rt);
            settle(&mut rt);
            assert!(!has_key(&rt, "format-bold"), "the low window folds it");
        }
        let boxes = [rect(&rt, "composer"), rect(&rt, "thread-composer")];
        let list = rect(&rt, "message-list");
        rt.state.edit_view(|v| {
            v.composer_bar = Some(ComposerBar::Pending);
            if let Some(thread) = &mut v.thread {
                thread.composer_bar = Some(ComposerBar::Pending);
            }
        });
        rt.invalidate();
        settle(&mut rt);
        let cards = [rect(&rt, "pending-bar"), rect(&rt, "thread-pending-bar")];
        assert_eq!(cards, boxes, "strip {strip}");
        assert_eq!(rect(&rt, "message-list"), list, "strip {strip}");
        for gone in ["composer-input", "thread-composer-input", "join-button"] {
            assert!(!has_key(&rt, gone), "{gone}");
        }
        rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
        rt.frame(1.0 / 60.0);
        assert!(!has_key(&rt, "pending-bar"), "it goes at once");
        assert_eq!([rect(&rt, "composer"), rect(&rt, "thread-composer")], boxes);
        settle(&mut rt);
        let focused = focused_key(&rt).unwrap_or_default();
        assert!(focused.ends_with("composer-input"), "{focused}");
    }
}

/// A jump there again, its name not at hand yet: the card, then the Join bar, never a box.
#[test]
fn a_jump_before_the_name_waits_in_the_card() {
    let mut rt = visit(demo_runtime_keys());
    let ts = rt.state.view_state().messages[0].ts.clone();
    rt.state.open_channel("CDEMOENG");
    woken(&mut rt, "another channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some("CDEMOENG") && !v.messages.is_empty()
    });
    slack_core::set_demo_hold(true);
    rt.state.send(Command::JumpToMessage {
        channel: BOOK_CLUB.into(),
        ts,
        thread_ts: None,
    });
    woken(&mut rt, "the jump", |s| {
        s.view_state().selected.as_deref() == Some(BOOK_CLUB)
    });
    assert!(has_key(&rt, "pending-bar"));
    for gone in ["composer-input", "join-bar"] {
        assert!(!has_key(&rt, gone), "{gone}");
    }
    slack_core::set_demo_hold(false);
    woken(&mut rt, "the name", |s| {
        let bar = s.view_state().composer_bar.as_ref();
        assert!(bar.is_some(), "a box");
        bar.is_some_and(|b| b.join().is_some())
    });
    assert!(has_key(&rt, "join-bar"));
    assert!(!has_key(&rt, "pending-bar"));
}

/// The open conversation and the open thread as archived ones.
pub(crate) fn archive(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| {
        let bar = ComposerBar::Archived(slack_core::ArchivedBar {
            channel: v.selected.clone().unwrap_or_default(),
            name: "here".into(),
            private: false,
            can_unarchive: true,
            unarchiving: false,
        });
        if let Some(thread) = &mut v.thread {
            thread.composer_bar = Some(bar.clone());
        }
        v.composer_bar = Some(bar);
    });
    rt.invalidate();
    settle(rt);
}

/// "Unarchive" asks first, from the channel and from its thread.
#[test]
fn an_archived_channel_has_its_own_bar_in_place_of_the_box() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let channel = rt.state.view_state().selected.clone().unwrap();
    let root = rt.state.view_state().messages[0].ts.clone();
    rt.state.notification_clicked(&channel, Some(&root));
    woken(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    archive(&mut rt);
    assert!(has_key(&rt, "archived-bar") && has_key(&rt, "archived-close"));
    assert!(!has_key(&rt, "composer-input"));
    let sent = |rt: &Runtime<State>| {
        let unarchive = ChannelAdminCommand::Unarchive {
            channel: channel.clone(),
        };
        count(rt, |c| *c == Command::ChannelAdmin(unarchive.clone()))
    };
    for (n, key) in ["join-button", "thread-join-button"]
        .into_iter()
        .enumerate()
    {
        click(&mut rt, key);
        settle(&mut rt);
        assert!(has_key(&rt, "details-confirm"), "{key}");
        assert_eq!(focused_key(&rt).as_deref(), Some("details-confirm-ok"));
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert!(!has_key(&rt, "details-confirm"));
        assert_eq!(sent(&rt), n);
        click(&mut rt, key);
        settle(&mut rt);
        press(&mut rt, Key::Enter, Mods::NONE);
        settle(&mut rt);
        assert!(!has_key(&rt, "details-confirm"));
        assert_eq!(sent(&rt), n + 1);
    }
}

/// What Slack refuses in an archived channel is not offered; the rest still is.
#[test]
fn messages_of_an_archived_channel_take_no_change() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let own = rt.state.view_state().messages.iter().rev();
    let own = own.filter(|m| m.is_own && m.edit_doc.is_some());
    let ts = own.map(|m| m.ts.clone()).next().expect("one of yours");
    rt.state.edit_view(|v| {
        let m = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
        std::sync::Arc::make_mut(m).reactions = vec![slack_core::ReactionRow {
            emoji: slack_core::EmojiRef {
                name: "+1".into(),
                unicode: Some("\u{1f44d}".into()),
                custom: None,
            },
            count: 1,
            mine: true,
            who: "you".into(),
            unnamed: false,
        }];
    });
    rt.invalidate();
    while rt.state.focused_message() != Some(ts.as_str()) {
        let at = rt.state.focused_message().map(str::to_string);
        press(&mut rt, Key::Up, Mods::SHIFT);
        settle(&mut rt);
        assert_ne!(rt.state.focused_message(), at.as_deref(), "never reached");
    }
    archive(&mut rt);
    let before = rt.state.sent_commands().len();
    for key in ["e", "r", "p"] {
        press(&mut rt, Key::Text(key.into()), Mods::NONE);
    }
    press(&mut rt, Key::Backspace, Mods::NONE);
    press(&mut rt, Key::Delete, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "emoji-search") && !has_key(&rt, "edit-save"));
    assert!(!has_key(&rt, "delete-confirm"));
    assert_eq!(rt.state.sent_commands().len(), before);
    assert_eq!(rt.state.focused_message(), Some(ts.as_str()));

    let r = info(&rt, &ts).expect("the row").rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    let off = |rt: &Runtime<State>, key: &str| {
        let e = info(rt, key).unwrap_or_else(|| panic!("{key} not shown"));
        e.disabled
    };
    for key in ["react", "add-reaction"] {
        assert!(off(&rt, &format!("{key}-{ts}")), "{key}");
    }
    for key in ["save", "forward", "reply", "more"] {
        assert!(!off(&rt, &format!("{key}-{ts}")), "{key}");
    }
    // Who reacted is still told.
    let pill = format!("reaction-{ts}-+1");
    support::hover(&mut rt, &pill);
    settle(&mut rt);
    assert!(has_key(&rt, "reaction-tip"));
    click(&mut rt, &pill);
    let toggled = count(&rt, |c| matches!(c, Command::ToggleReaction { .. }));
    assert_eq!(toggled, 0);
    click(&mut rt, &format!("more-{ts}"));
    settle(&mut rt);
    for key in ["menu-pin", "menu-edit", "menu-delete"] {
        assert!(off(&rt, key), "{key}");
    }
    for key in ["menu-remind", "menu-save", "menu-forward", "menu-copy-link"] {
        assert!(!off(&rt, key), "{key}");
    }
}

/// A thread pane that closes is drawn as it was: what its channel takes does not change with it.
#[test]
fn a_closing_thread_keeps_its_reactions_as_they_were() {
    for archived in [false, true] {
        let mut rt = demo_runtime_keys();
        wait(&mut rt, "sections", |s| s.view_state().sections_editable);
        let channel = rt.state.view_state().selected.clone().unwrap();
        let mut newest = rt.state.view_state().messages.iter().rev();
        let root = newest.find(|m| !m.reactions.is_empty());
        let root = root.expect("one with reactions").ts.clone();
        rt.state.notification_clicked(&channel, Some(&root));
        woken(&mut rt, "the thread", |s| {
            let thread = s.view_state().thread.as_ref();
            thread.is_some_and(|t| t.rows.iter().any(|m| m.ts == root))
        });
        if archived {
            archive(&mut rt);
        }
        let add = format!("thread-add-reaction-{root}");
        assert_eq!(info(&rt, &add).expect("the pill").disabled, archived);
        // Its channel closes with it.
        let mut next = rt.state.view_state().clone();
        next.thread = None;
        next.composer_bar = None;
        rt.state.publish_view(std::sync::Arc::new(next));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.state.view_state().thread.is_none());
        assert_eq!(info(&rt, &add).expect("still drawn").disabled, archived);
    }
}

/// F6 until the keyboard is on a message: with a bar there is no box to start from.
pub(crate) fn on_a_message(rt: &mut Runtime<State>) {
    for _ in 0..8 {
        if rt.state.focused_message().is_some() {
            return;
        }
        key(rt, Key::Function(6), Mods::NONE);
    }
    panic!("F6 never reached a message");
}

pub(crate) fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    press(rt, key, mods);
    settle(rt);
}

/// The keys that go from a message to the box.
const TO_THE_BOX: [(Key, Mods); 4] = [
    (Key::Function(6), Mods::NONE),
    (Key::Tab, Mods::SHIFT),
    (Key::Escape, Mods::NONE),
    (Key::Down, Mods::NONE),
];

#[test]
fn keys_from_a_message_to_the_box_land_on_join() {
    for (k, mods) in TO_THE_BOX {
        let mut rt = visit(demo_runtime_keys());
        on_a_message(&mut rt);
        key(&mut rt, k.clone(), mods);
        assert_eq!(focused_key(&rt).as_deref(), Some("join-button"), "{k:?}");
        assert_eq!(rt.state.focused_message(), None, "{k:?}");
        assert_eq!(joins(&rt), 0);
    }
}

#[test]
fn shift_f6_goes_back_from_join_to_the_message() {
    let mut rt = visit(demo_runtime_keys());
    on_a_message(&mut rt);
    let held = rt.state.focused_message().map(str::to_string);
    key(&mut rt, Key::Function(6), Mods::NONE);
    key(&mut rt, Key::Function(6), Mods::SHIFT);
    assert_eq!(rt.state.focused_message(), held.as_deref());
}

/// The demo with a thread open and the keyboard on its last reply, and the channel's id.
pub(crate) fn on_a_reply() -> (Runtime<State>, String) {
    reply_in(demo_runtime_keys())
}

pub(crate) fn reply_in(mut rt: Runtime<State>) -> (Runtime<State>, String) {
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let channel = rt.state.view_state().selected.clone().unwrap();
    let mut rows = rt.state.view_state().messages.iter().rev();
    let root = rows.find(|m| m.reply_count > 0).expect("a thread");
    let root = root.ts.clone();
    rt.state.notification_clicked(&channel, Some(&root));
    woken(&mut rt, "the thread", |s| {
        let t = s.view_state().thread.as_ref();
        t.is_some_and(|t| t.rows.len() > 1)
    });
    rt.click("thread-composer-input");
    settle(&mut rt);
    key(&mut rt, Key::Up, Mods::SHIFT);
    assert!(rt.state.focused_message().is_some());
    (rt, channel)
}

pub(crate) fn join_here(channel: &str) -> Option<ComposerBar> {
    Some(ComposerBar::Join(slack_core::JoinBar {
        channel: channel.into(),
        name: "here".into(),
        private: false,
        joining: false,
        button_label: "Join #here".into(),
    }))
}

/// Left goes to the thread's message in the channel. While that is not loaded, what stands
/// where the channel's box was has the focus.
#[test]
fn left_from_a_thread_without_its_message_lands_on_join() {
    let (mut rt, channel) = on_a_reply();
    rt.state.edit_view(|v| {
        let root = v.thread.as_ref().unwrap().root_ts.clone();
        v.messages.retain(|m| m.ts != root);
        v.composer_bar = join_here(&channel);
    });
    rt.invalidate();
    settle(&mut rt);
    key(&mut rt, Key::Left, Mods::NONE);
    assert_eq!(focused_key(&rt).as_deref(), Some("join-button"));
    assert_eq!(rt.state.focused_message(), None);
}

#[test]
fn a_thread_message_leads_to_its_join() {
    // F6 from a thread's message goes to the window's first stop, bar or box.
    for (k, mods) in &TO_THE_BOX[1..] {
        let (mut rt, channel) = on_a_reply();
        rt.state
            .edit_view(|v| v.thread.as_mut().unwrap().composer_bar = join_here(&channel));
        rt.invalidate();
        settle(&mut rt);
        key(&mut rt, k.clone(), *mods);
        let focused = focused_key(&rt);
        assert_eq!(focused.as_deref(), Some("thread-join-button"), "{k:?}");
    }
}

/// An archived channel: its first button that works, "Close channel" without "Unarchive".
#[test]
fn keys_from_a_message_land_on_the_archived_bar() {
    for (can_unarchive, button) in [(true, "join-button"), (false, "archived-close")] {
        for (k, mods) in TO_THE_BOX {
            let mut rt = demo_runtime_keys();
            wait(&mut rt, "sections", |s| s.view_state().sections_editable);
            on_a_message(&mut rt);
            rt.state.edit_view(|v| {
                v.composer_bar = Some(ComposerBar::Archived(slack_core::ArchivedBar {
                    channel: v.selected.clone().unwrap_or_default(),
                    name: "here".into(),
                    private: false,
                    can_unarchive,
                    unarchiving: false,
                }))
            });
            rt.invalidate();
            settle(&mut rt);
            key(&mut rt, k.clone(), mods);
            assert_eq!(focused_key(&rt).as_deref(), Some(button), "{k:?}");
        }
    }
}

/// With nothing on the bar to press, or its action running, the message keeps the keyboard.
#[test]
fn a_bar_without_a_working_button_leaves_the_focus_on_the_message() {
    for (k, mods) in TO_THE_BOX {
        let mut rt = visit(demo_runtime_keys());
        on_a_message(&mut rt);
        let held = rt.state.focused_message().map(str::to_string);
        let joining = running(rt.state.view_state(), true);
        take(&mut rt, joining);
        key(&mut rt, k.clone(), mods);
        assert_eq!(rt.state.focused_message(), held.as_deref(), "{k:?}");

        archive(&mut rt);
        let unarchiving = running(rt.state.view_state(), true);
        take(&mut rt, unarchiving);
        key(&mut rt, k.clone(), mods);
        assert_eq!(rt.state.focused_message(), held.as_deref(), "{k:?}");
    }
}

#[test]
fn keys_from_a_message_still_reach_the_box() {
    for (k, mods) in TO_THE_BOX {
        let mut rt = demo_runtime_keys();
        wait(&mut rt, "sections", |s| s.view_state().sections_editable);
        on_a_message(&mut rt);
        key(&mut rt, k.clone(), mods);
        assert!(rt.state.composer_focused(), "{k:?}");
    }
}
