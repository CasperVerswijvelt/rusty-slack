//! A clip with a second window on the same state: the bar is its own window's, and the other
//! window's turns leave the clip alone.

use crate::clip_rig::*;
use crate::support;
use rune::{App, AppSpec, Env, Runtime, SharedWindowSpec};
use rusty_slack::ui::{self, ClipPhase, Pane};
use slack_core::{Command, WindowCommand};
use support::{click, demo_state, has_key, settle, settle_frames, wait, wait_synced};

fn in_window(rt: &mut Runtime<ui::State>, key: &str, f: impl FnOnce(&mut Runtime<ui::State>)) {
    rt.with_window(key, f).expect("the second window");
}

#[test]
fn a_clip_stays_with_the_window_it_was_started_in() {
    let app = App::new(AppSpec {
        poll: Some(ui::poll),
        ..AppSpec::new("Test", (1200.0, 800.0), demo_state, ui::view)
    })
    .turn_scope_with_key(ui::enter_window, ui::leave_window);
    let mut rt = app.headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    let players = fake_players(&mut rt.state);
    wait_synced(&mut rt);
    open(&mut rt, HELP_DESK);
    let beside = Command::Window(WindowCommand::Open(HELP_DESK.into()));
    rt.state.send(beside);
    wait(&mut rt, "the conversation beside it", |s| {
        let extra = s.view_state().extra.get(HELP_DESK);
        extra.is_some_and(|c| !c.messages.is_empty())
    });
    let second = rt.state.extra_windows().remove(0);
    let spec = SharedWindowSpec::new(second.clone(), "Test", (900.0, 1800.0), ui::extra_view)
        .poll(ui::extra_poll);
    rt.update(|_, tx| {
        tx.open_shared_window(spec);
    });
    rt.frame(0.0);
    in_window(&mut rt, &second, settle_frames);

    // Away in the first window: its bar is there, and only there.
    let video = play(&mut rt, VIDEO);
    let other = other_channel(&rt);
    open(&mut rt, &other);
    redraw(&mut rt);
    assert!(has_key(&rt, "clip-bar"));
    in_window(&mut rt, &second, |w| {
        redraw(w);
        assert!(!has_key(w, "clip-bar"));
    });
    settle(&mut rt);
    assert!(rt.state.clip_bar().is_some());
    assert_eq!(view(&rt, Pane::CHANNEL, &video).phase, ClipPhase::Playing);
    assert!(!player(&players, 0).borrow().dropped);

    // One started in the second takes its place, with no bar anywhere, and goes with it.
    in_window(&mut rt, &second, |w| {
        click(w, &format!("clip-big-{VIDEO}"));
    });
    wait(&mut rt, "the second player", |_| {
        players.borrow().len() == 2
    });
    assert!(player(&players, 0).borrow().dropped);
    redraw(&mut rt);
    assert!(rt.state.clip_bar().is_none());
    assert!(!player(&players, 1).borrow().dropped);
    let close = Command::Window(WindowCommand::Close(HELP_DESK.into()));
    rt.state.send(close);
    wait(&mut rt, "the window gone", |s| s.extra_windows().is_empty());
    assert!(player(&players, 1).borrow().dropped);
}
