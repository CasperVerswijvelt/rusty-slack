//! The app outliving its window: close keeps core running and reads nothing, a closed window
//! notifies, reopening restores the view, quit flushes drafts, the sign-in screen's close quits,
//! and the app icon badge follows the workspaces. A recording badge and notifier only.

use crate::support;

use rusty_slack::badge::RecordingBadge;
use rusty_slack::notify::RecordingNotifier;
use rusty_slack::ui::{self, State};
use slack_core::{CloseAction, Command, DockBadge, FilesCommand, Status};
use std::sync::Arc;
use support::{demo_runtime, type_text, wait};

fn demo() -> (State, RecordingBadge) {
    let mut s = State::demo(None, false, chrono_tz::Tz::UTC, None);
    s.record_commands();
    let badge = RecordingBadge::default();
    s.set_badge_sink(Arc::new(badge.clone()));
    (s, badge)
}

fn set_counts(s: &mut State, team: &str, unread: bool, mentions: u32) {
    s.edit_view_in(team, |v| {
        v.later_due = 0;
        let mut first = true;
        for row in v.sections.iter_mut().flat_map(|s| &mut s.rows) {
            row.unread = unread && first;
            row.mentions = if first { mentions } else { 0 };
            first = false;
        }
    });
    s.update_badge();
}

#[test]
fn badge_totals_every_workspace_the_open_one_included() {
    let (mut s, badge) = demo();
    set_counts(&mut s, "TDEMO", false, 3);
    set_counts(&mut s, "TDEMO2", false, 4);
    assert_eq!(s.dock_badge(), DockBadge::Count(7));
    assert_eq!(badge.last(), Some(DockBadge::Count(7)));
}

#[test]
fn badge_sets_only_on_change() {
    let (mut s, badge) = demo();
    set_counts(&mut s, "TDEMO", false, 3);
    let n = badge.history().len();
    s.update_badge();
    s.update_badge();
    assert_eq!(badge.history().len(), n);
}

#[test]
fn badge_clears_when_read_in_another_client() {
    let (mut s, badge) = demo();
    set_counts(&mut s, "TDEMO", true, 3);
    set_counts(&mut s, "TDEMO2", true, 4);
    assert_eq!(badge.last(), Some(DockBadge::Count(7)));
    // The other client read everything: the next view has no mention and no unread.
    set_counts(&mut s, "TDEMO", false, 0);
    set_counts(&mut s, "TDEMO2", false, 0);
    assert_eq!(badge.last(), Some(DockBadge::None));
}

#[test]
fn badge_clears_on_sign_out_and_quit() {
    let (mut s, badge) = demo();
    set_counts(&mut s, "TDEMO", false, 3);
    set_counts(&mut s, "TDEMO2", false, 4);
    // Slack ended one session: its numbers stop counting.
    s.edit_view_in("TDEMO", |v| v.status = Status::SignedOut { by_user: false });
    s.update_badge();
    assert_eq!(badge.last(), Some(DockBadge::Count(4)));
    s.edit_view_in("TDEMO2", |v| {
        v.status = Status::SignedOut { by_user: false }
    });
    s.update_badge();
    assert_eq!(badge.last(), Some(DockBadge::None));
    // Quit clears whatever shows.
    set_counts(&mut s, "TDEMO2", false, 0);
    s.edit_view_in("TDEMO2", |v| v.status = Status::Ready);
    set_counts(&mut s, "TDEMO2", false, 2);
    assert_eq!(badge.last(), Some(DockBadge::Count(2)));
    s.clear_badge();
    assert_eq!(badge.last(), Some(DockBadge::None));
}

#[test]
fn close_keeps_core_running_and_marks_nothing_read() {
    let (mut s, _) = demo();
    assert_eq!(s.close_requested(true), CloseAction::KeepRunning);
    s.window_closed();
    // Every workspace's core hears the window is gone, so the open channel notifies and no
    // message is viewed.
    let sent = s.focus_sent();
    assert!(sent.contains(&("TDEMO".to_string(), false)), "{sent:?}");
    assert!(sent.contains(&("TDEMO2".to_string(), false)), "{sent:?}");
    assert!(
        !s.sent_commands().iter().any(|c| matches!(
            c,
            Command::SignOut | Command::ViewedLatest { .. } | Command::MarkRead { .. }
        )),
        "{:?}",
        s.sent_commands()
    );
    assert!(
        !s.sent_reads()
            .iter()
            .any(|c| matches!(c, Command::ViewedLatest { .. })),
        "{:?}",
        s.sent_reads()
    );
    // The state is still there and still takes views.
    assert!(s.has_workspace());
    s.refresh();
}

#[test]
fn a_message_in_the_open_channel_notifies_while_closed() {
    let notes = RecordingNotifier::default();
    let mut s = State::new(
        None,
        Some(slack_core::Source::Demo {
            live: false,
            workspace: slack_core::DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    s.set_notifier(Arc::new(notes.clone()));
    s.window_closed();
    let open = s.view_state().selected.clone().expect("a channel is open");
    // The demo's rhythm: every fifth step is a message, the open channel included once closed.
    let deadline = std::time::Instant::now() + support::scaled(std::time::Duration::from_secs(10));
    for _ in 0..40 {
        s.demo_tick();
    }
    while !notes.posted().iter().any(|n| n.channel == open) {
        assert!(
            std::time::Instant::now() < deadline,
            "nothing from {open}: {:?}",
            notes.posted()
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
        s.refresh();
    }
}

#[test]
fn reopening_restores_the_view() {
    let mut rt = demo_runtime();
    rt.click("CDEMOGEN");
    wait(&mut rt, "CDEMOGEN", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    type_text(&mut rt, "half a thought");
    let before = (
        rt.state.view_state().team_id.clone(),
        rt.state.view_state().selected.clone(),
        rt.state.composer_text().to_string(),
    );
    rt.state.window_closed();
    rt.state.refresh();
    rt.state.window_reopened();
    rt.invalidate();
    support::settle(&mut rt);
    let after = (
        rt.state.view_state().team_id.clone(),
        rt.state.view_state().selected.clone(),
        rt.state.composer_text().to_string(),
    );
    assert_eq!(before, after);
    assert!(rt.state.composer_text().contains("half a thought"));
    assert!(!rt.state.is_window_closed());
}

#[test]
fn reopening_focuses_only_the_active_workspace_once_the_shell_says_so() {
    let (s, _) = demo();
    let mut rt = rune::Runtime::new(s, ui::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.window_focus(true);
    rt.state.window_closed();
    // The next window's runtime starts unfocused too.
    rt.window_focus(false);
    rt.state.window_reopened();
    // It may open unfocused (Wayland): nothing is read until the shell reports focus.
    assert!(!rt.state.is_window_closed());
    let sent = rt.state.focus_sent();
    assert!(!sent.iter().any(|(_, shown)| *shown), "{sent:?}");
    rt.window_focus(true);
    rt.frame(0.1);
    let sent = rt.state.focus_sent();
    let tail: Vec<_> = sent.iter().rev().take(2).collect();
    assert!(tail.contains(&&("TDEMO".to_string(), true)), "{sent:?}");
    assert!(tail.contains(&&("TDEMO2".to_string(), false)), "{sent:?}");
}

#[test]
fn quit_and_close_flush_drafts() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "unsent");
    assert_eq!(rt.state.flush_count(), 0);
    // Closing the window writes the drafts that still wait out their delay ...
    rt.update(ui::on_close);
    assert_eq!(rt.state.flush_count(), 1);
    // ... and so does quitting (Cmd+Q, the app menu, the Dock menu), with the badge cleared.
    rt.update(ui::on_quit);
    assert_eq!(rt.state.flush_count(), 2);
}

#[test]
fn the_close_hook_never_blocks_a_close() {
    let mut rt = demo_runtime();
    let mut answers = Vec::new();
    rt.update(|s, tx| answers.push(ui::on_close_request(s, tx)));
    assert!(matches!(answers[0], rune::CloseResponse::Close));
}

#[test]
fn close_on_the_sign_in_screen_quits() {
    // No account: closing quits, with or without a way back.
    let s = State::new(None, None, chrono_tz::Tz::UTC);
    assert_eq!(s.close_requested(true), CloseAction::Quit);
    assert_eq!(s.close_requested(false), CloseAction::Quit);
    // An account but no way back (Windows and Linux before the tray): quits too.
    let (s, _) = demo();
    assert_eq!(s.close_requested(false), CloseAction::Quit);
}

/// Restored files wait in core for the window: the workspace in it hears of it, once.
#[test]
fn the_first_window_after_a_background_start_is_told_once() {
    let (mut s, _) = demo();
    let told = |s: &State| {
        let opened = |c: &&Command| matches!(c, Command::Files(FilesCommand::WindowOpened));
        s.sent_commands().iter().filter(opened).count()
    };
    s.start_in_background();
    s.refresh();
    assert!(s.is_window_closed());
    assert_eq!(told(&s), 0);
    s.window_reopened();
    assert_eq!(told(&s), 1, "the workspace on screen");
    s.window_closed();
    s.window_reopened();
    assert_eq!(told(&s), 1, "a later close holds nothing back");
}
