//! The composer's formatting strip is muted while the composer is not focused. Using a control of
//! the composer while it is focused never mutes it, not even for one frame; a click outside does.
//! Headless, on demo data: the strip's opacity is sampled after every frame of the click.

use crate::support;
use rune::Runtime;
use rusty_slack::ui::State;
use support::{demo_runtime, info, settle, wait};

const MUTED: f32 = rusty_slack::ui::theme::COMPOSER_STRIP_MUTED;

fn strip(rt: &Runtime<State>, key: &str) -> f32 {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .opacity
}

/// A real press: down, a frame, up, then frames until the fade could have ended. Returns the
/// lowest strip opacity seen at any step.
fn press_sampling(rt: &mut Runtime<State>, target: &str, strip_key: &str) -> f32 {
    let r = info(rt, target)
        .unwrap_or_else(|| panic!("{target} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    let mut low = strip(rt, strip_key);
    rt.pointer_down(x, y);
    low = low.min(strip(rt, strip_key));
    rt.frame(1.0 / 60.0);
    low = low.min(strip(rt, strip_key));
    rt.pointer_up(x, y);
    low = low.min(strip(rt, strip_key));
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
        low = low.min(strip(rt, strip_key));
    }
    low
}

fn open_thread(rt: &mut Runtime<State>) {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    settle(rt);
}

#[test]
fn thread_checkbox_does_not_dim_the_strip() {
    let mut rt = demo_runtime();
    open_thread(&mut rt);
    rt.click("thread-composer-input");
    settle(&mut rt);
    assert_eq!(strip(&rt, "thread-strip"), 1.0, "focused composer");
    assert_eq!(
        press_sampling(&mut rt, "thread-broadcast", "thread-strip"),
        1.0
    );
}

#[test]
fn thread_controls_do_not_dim_the_strip() {
    for control in [
        "thread-composer-mention",
        "thread-format-bold",
        "thread-composer-plus",
    ] {
        let mut rt = demo_runtime();
        open_thread(&mut rt);
        rt.click("thread-composer-input");
        settle(&mut rt);
        assert_eq!(
            press_sampling(&mut rt, control, "thread-strip"),
            1.0,
            "{control}"
        );
    }
}

#[test]
fn channel_controls_do_not_dim_the_strip() {
    for control in [
        "composer-mention",
        "composer-emoji",
        "composer-plus",
        "format-bold",
    ] {
        let mut rt = demo_runtime();
        rt.click("CDEMOGEN");
        wait(&mut rt, "the channel", |s| {
            s.view_state().selected.as_deref() == Some("CDEMOGEN")
        });
        settle(&mut rt);
        rt.click("composer-input");
        settle(&mut rt);
        assert_eq!(strip(&rt, "strip"), 1.0, "focused composer");
        assert_eq!(press_sampling(&mut rt, control, "strip"), 1.0, "{control}");
    }
}

#[test]
fn click_outside_still_dims_the_strip() {
    let mut rt = demo_runtime();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    rt.click("composer-input");
    settle(&mut rt);
    assert_eq!(strip(&rt, "strip"), 1.0);
    // Mid fade the strip is between the two, at the end it is muted.
    rt.click("CDEMOGEN");
    settle(&mut rt);
    assert_eq!(strip(&rt, "strip"), MUTED);
    rt.click("composer-input");
    settle(&mut rt);
    assert_eq!(strip(&rt, "strip"), 1.0, "focusing brings it back");
}
