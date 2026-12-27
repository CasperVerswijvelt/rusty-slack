//! A mount that changes nothing costs no extra view run. Rune builds the view once more after an
//! `on_mount` that does not say `live_only`.

use crate::support;
use rune::Runtime;
use rusty_slack::ui::State;
use std::time::Duration;

/// The view runs of the one frame that takes what `act` did, once `done` is true of the state.
fn runs_to_show(
    rt: &mut Runtime<State>,
    act: impl FnOnce(&mut Runtime<State>),
    done: impl Fn(&State) -> bool,
) -> u64 {
    act(rt);
    // Idle first, so the frame takes the final view however long core took.
    rt.state
        .settle_cores(support::scaled(Duration::from_secs(20)));
    support::wait_state(&mut rt.state, "the view", done);
    let before = rt.stats.rebuilds;
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.stats.rebuilds - before
}

/// The demo, synced, on #general.
fn ready() -> Runtime<State> {
    let mut rt = support::demo_runtime();
    // Debug builds run the view once more to check `live_only`.
    rt.check_live_only(false);
    support::wait_synced(&mut rt);
    rt.click("CDEMOGEN");
    support::wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    rt
}

#[test]
fn the_emoji_picker_opens_without_a_view_run_for_its_mount() {
    let mut rt = ready();
    let before = rt.stats.rebuilds;
    rt.click("composer-emoji");
    // The press, then the field taking the focus.
    assert_eq!(rt.stats.rebuilds - before, 2);
}

#[test]
fn a_thread_opens_without_a_view_run_for_its_mounts() {
    let mut rt = ready();
    let messages = &rt.state.view_state().messages;
    let root = messages.iter().find(|m| m.reply_count > 0);
    let link = format!("replies-{}", root.expect("a thread").ts);
    let runs = runs_to_show(
        &mut rt,
        |rt| rt.click(&link),
        |s| {
            let thread = s.view_state().thread.as_ref();
            thread.is_some_and(|t| !t.rows.is_empty())
        },
    );
    // The new view, without one more for the pane's and the list's mounts.
    assert_eq!(runs, 1);
}

#[test]
fn a_channel_opens_without_a_view_run_for_its_list() {
    let mut rt = ready();
    // A slow core marked #firehose read before `ready` left it: then nothing marks it again.
    let rows = rt.state.view_state().sections.iter().flat_map(|x| &x.rows);
    let unread = { rows }.any(|r| r.id == "CDEMOFIRE" && r.unread);
    let runs = runs_to_show(
        &mut rt,
        |rt| rt.state.open_channel("CDEMOFIRE"),
        |s| {
            let v = s.view_state();
            v.selected.as_deref() == Some("CDEMOFIRE") && !v.messages.is_empty()
        },
    );
    // The new view, and the list at its end when there is something new, without one more for
    // the list's mount.
    assert_eq!(runs, if unread { 2 } else { 1 });
}
