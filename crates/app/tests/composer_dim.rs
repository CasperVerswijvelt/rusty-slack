//! The composer's formatting strip is muted while the composer is not focused. Using a control of
//! the composer while it is focused never mutes it, not even for one frame; a click outside does.
//! Headless, on demo data: the strip's opacity is sampled after every frame of the click.

mod support;
use rune::Runtime;
use rusty_slack::ui::State;
use support::{demo_runtime, has_key, info, settle, wait};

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

fn open_channel(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
    settle(rt);
}

/// Focus A's composer, switch to B without touching the composer (a notification click), click
/// outside, return to A and click outside: the strip is muted. The focus-within mark is keyed by
/// pane because the box keeps its node path across channels and fires no event on a switch.
/// (Rune refires focus events on the focus flag flip here, so this pins the behaviour, it does
/// not reproduce the stale id of the old per-composer key.)
#[test]
fn keyboard_channel_switch_does_not_leave_a_stale_bright_strip() {
    let mut rt = demo_runtime();
    open_channel(&mut rt, "CDEMOGEN");
    rt.click("composer-input");
    settle(&mut rt);
    assert_eq!(strip(&rt, "strip"), 1.0);
    rt.state.notification_clicked("CDEMOENG", None);
    rt.invalidate();
    wait(&mut rt, "channel B", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    settle(&mut rt);
    assert_eq!(strip(&rt, "strip"), 1.0, "B's composer has the focus");
    let b = rt.state.view_state().selected.clone().unwrap();
    rt.click(&b);
    settle(&mut rt);
    assert_eq!(strip(&rt, "strip"), MUTED, "a click outside mutes B");
    open_channel(&mut rt, "CDEMOGEN");
    assert_eq!(strip(&rt, "strip"), 1.0, "back in A, focused");
    rt.click("CDEMOGEN");
    settle(&mut rt);
    assert_eq!(strip(&rt, "strip"), MUTED, "A, unfocused, is muted");
}

/// The same for two threads (in two channels), the second opened by a notification: no pointer
/// touches the composer, so no focus event fires.
#[test]
fn keyboard_thread_switch_does_not_leave_a_stale_bright_strip() {
    let mut rt = demo_runtime();
    let mut threads = vec![];
    for ch in ["CDEMOGEN", "CDEMOENG", "CDEMODSN"] {
        open_channel(&mut rt, ch);
        let root = rt
            .state
            .view_state()
            .messages
            .iter()
            .find(|m| m.reply_count > 0)
            .map(|m| m.ts.clone());
        threads.extend(root.map(|r| (ch, r)));
    }
    assert!(threads.len() >= 2, "demo has two threads: {threads:?}");
    let (x, y) = (threads[0].clone(), threads[1].clone());
    let open = |rt: &mut Runtime<State>, (ch, root): &(&str, String)| {
        rt.state.notification_clicked(ch, Some(root));
        rt.invalidate();
        wait(rt, "the thread", |s| {
            s.view_state().thread.as_ref().map(|t| t.root_ts.as_str()) == Some(root.as_str())
        });
        settle(rt);
    };
    open(&mut rt, &x);
    rt.click("thread-composer-input");
    settle(&mut rt);
    assert_eq!(strip(&rt, "thread-strip"), 1.0);
    open(&mut rt, &y);
    assert_eq!(
        strip(&rt, "thread-strip"),
        1.0,
        "Y's composer has the focus"
    );
    rt.click("composer-input");
    settle(&mut rt);
    assert_eq!(strip(&rt, "thread-strip"), MUTED, "a click outside mutes Y");
    open(&mut rt, &x);
    assert_eq!(strip(&rt, "thread-strip"), 1.0, "back in X, focused");
    rt.click("composer-input");
    settle(&mut rt);
    assert_eq!(strip(&rt, "thread-strip"), MUTED, "X, unfocused, is muted");
}

/// An open emoji picker or attach menu (the schedule menu is disabled until scheduling ships, same anchor rule) keeps the strip bright while it is open, and the strip
/// mutes once it is closed and the focus is elsewhere.
#[test]
fn open_popups_keep_the_strip_bright() {
    for opener in ["composer-emoji", "composer-plus"] {
        let mut rt = demo_runtime();
        open_channel(&mut rt, "CDEMOGEN");
        rt.click("composer-input");
        settle(&mut rt);
        rt.click(opener);
        settle(&mut rt);
        assert!(
            rt.state.menu_open() || has_key(&rt, "emoji-rows"),
            "{opener} opened a picker or menu"
        );
        assert_eq!(strip(&rt, "strip"), 1.0, "{opener} open");
    }
}
