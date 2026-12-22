//! Where an open thread sits: beside the channel when both fit, over the whole message area when
//! not. Opening and closing a thread keeps its motion; a window resize or a sidebar drag that
//! crosses the threshold swaps the layouts at once ("live resizing never animates"). The channel
//! keeps its place under a thread that covered it.

mod support;
use rune::Tx;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{
    self, State,
    theme::{CHANNEL_MIN_W, THREAD_MIN_W},
};
use std::time::Duration;
use support::{demo_state, hover, info, settle, step, wait};

const LIST: &str = "message-list";
/// What the two layouts differ in.
const KEYS: [&str; 4] = ["channel-header", "thread-header", LIST, "thread-main"];

fn start(size: (f32, f32), zoom_steps: usize) -> Runtime<State> {
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    for _ in 0..zoom_steps {
        rt.key(KeyEvent {
            key: Key::Command('='),
            mods: Mods::CMD,
        });
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    rt
}

/// A press that does not settle first (`Runtime::click` does, and a list scrolled away from its
/// end then glides home).
fn press(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// Opens #general or a DM and replies in thread to its last message that shows.
fn open_thread(rt: &mut Runtime<State>, id: &str) -> String {
    rt.click(id);
    wait(rt, "the conversation", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
    settle(rt);
    let list = info(rt, LIST).expect("the list").rect;
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .map(|m| m.ts.clone())
        .find(|ts| {
            info(rt, ts).is_some_and(|e| {
                e.rect[1] > list[1] + 60.0 && e.rect[1] + e.rect[3] < list[1] + list[3]
            })
        })
        .expect("a message that shows");
    reply(rt, &ts);
    ts
}

fn reply(rt: &mut Runtime<State>, ts: &str) {
    hover(rt, ts);
    press(rt, &format!("reply-{ts}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
}

/// Each of `KEYS`: its rect, opacity and whether it is leaving; absent ones are left out.
type Marks = Vec<(String, [f32; 4], f32, bool)>;

fn marks(rt: &Runtime<State>) -> Marks {
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            let k = e.key?;
            KEYS.contains(&k.as_str())
                .then_some((k, e.rect, e.opacity, e.exiting))
        })
        .collect()
}

/// Whether the channel's header shows (beside the thread), else the thread has the area and the
/// channel waits hidden under it.
fn side_by_side(rt: &Runtime<State>) -> bool {
    info(rt, "thread-main").is_none()
}

/// The frames right after a change are what they settle into: nothing fades, leaves or glides.
fn assert_at_once(rt: &mut Runtime<State>, what: &str) {
    step(rt, 1.0 / 60.0);
    step(rt, 1.0 / 60.0);
    let first = marks(rt);
    settle(rt);
    let last = marks(rt);
    assert_eq!(
        first.len(),
        last.len(),
        "{what}: {first:?} against {last:?}"
    );
    for (a, b) in first.iter().zip(&last) {
        let same = a.0 == b.0
            && a.1.iter().zip(&b.1).all(|(x, y)| (x - y).abs() < 0.5)
            && (a.2 - b.2).abs() < 0.01
            && !a.3;
        assert!(same, "{what}: {a:?} has not settled into {b:?}");
    }
}

/// 1400 wide fits both, 1000 does not; a resize across it swaps the layouts at once, and a thread
/// opening or closing keeps its motion.
#[test]
fn resizing_across_the_threshold_swaps_at_once() {
    let mut rt = start((1400.0, 800.0), 0);
    open_thread(&mut rt, "DDEMO1");
    assert!(side_by_side(&rt));
    for (w, beside) in [
        (1000.0, false),
        (1400.0, true),
        (1000.0, false),
        (1400.0, true),
    ] {
        rt.set_viewport((w, 800.0), 1.0);
        assert_at_once(&mut rt, &format!("resized to {w}"));
        assert_eq!(side_by_side(&rt), beside, "{w} wide");
    }
}

/// Frames from now until `done` holds and for a second more, as core's answers wake the view: what
/// `KEYS` are in each.
fn play(rt: &mut Runtime<State>, done: impl Fn(&State) -> bool) -> Vec<Marks> {
    let mut frames = Vec::new();
    let mut after = 0;
    for _ in 0..600 {
        std::thread::sleep(Duration::from_millis(5));
        rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
        step(rt, 1.0 / 60.0);
        frames.push(marks(rt));
        if done(&rt.state) {
            after += 1;
        }
        if after > 40 {
            return frames;
        }
    }
    panic!("never done");
}

/// How many different looks the frames have.
fn looks(frames: &[Marks]) -> usize {
    let mut seen: Vec<&Marks> = Vec::new();
    for f in frames {
        if !seen.iter().any(|g| {
            g.len() == f.len()
                && g.iter().zip(f.iter()).all(|(a, b)| {
                    a.0 == b.0
                        && a.1.iter().zip(&b.1).all(|(x, y)| (x - y).abs() < 0.5)
                        && (a.2 - b.2).abs() < 0.02
                })
        }) {
            seen.push(f);
        }
    }
    seen.len()
}

/// The same thread opens and closes with motion where the layout is side by side, and fades
/// through where it takes the area.
#[test]
fn opening_and_closing_a_thread_keeps_its_motion() {
    for w in [1400.0, 1000.0] {
        let mut rt = start((w, 800.0), 0);
        rt.click("DDEMO1");
        wait(&mut rt, "the dm", |s| {
            s.view_state().selected.as_deref() == Some("DDEMO1")
        });
        settle(&mut rt);
        let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
        hover(&mut rt, &ts);
        press(&mut rt, &format!("reply-{ts}"));
        let opening = play(&mut rt, |s| s.view_state().thread.is_some());
        assert!(looks(&opening) > 4, "{w}: the thread opens with motion");
        press(&mut rt, "thread-close");
        let closing = play(&mut rt, |s| s.view_state().thread.is_none());
        assert!(looks(&closing) > 4, "{w}: the thread closes with motion");
    }
}

/// 1000 wide at 150% zoom is 667 points of layout: the thread has the whole message area.
#[test]
fn a_zoomed_window_gives_the_thread_the_area() {
    // The sidebar folds away at this size: pick the conversation first.
    let mut rt = start((1000.0, 800.0), 0);
    rt.click("DDEMO1");
    wait(&mut rt, "the dm", |s| {
        s.view_state().selected.as_deref() == Some("DDEMO1")
    });
    for _ in 0..3 {
        rt.key(KeyEvent {
            key: Key::Command('='),
            mods: Mods::CMD,
        });
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(rt.state.zoom_percent(), 150);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    reply(&mut rt, &ts);
    settle(&mut rt);
    assert!(!side_by_side(&rt), "the thread covers the channel");
    let thread = info(&rt, "thread-header").expect("the thread shows").rect[2];
    assert!(thread >= THREAD_MIN_W, "{thread}");
    assert!(!side_by_side(&rt), "no room for the channel beside it");
    // Close, and the channel is back whole.
    press(&mut rt, "thread-close");
    wait(&mut rt, "the thread closing", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    assert!(info(&rt, "channel-header").is_some_and(|h| h.rect[2] >= CHANNEL_MIN_W));
}

/// Drags the sidebar grip to `x` (held) and renders two frames.
fn drag_to(rt: &mut Runtime<State>, from: (f32, f32), x: f32) {
    rt.pointer_move(x, from.1);
    step(rt, 1.0 / 60.0);
    step(rt, 1.0 / 60.0);
}

/// Dragging the sidebar wider takes the channel's room: with a thread open the layouts swap at
/// the threshold, at once while the pointer is down, both ways.
#[test]
fn dragging_the_sidebar_across_the_threshold_swaps_at_once() {
    let mut rt = start((1400.0, 800.0), 0);
    open_thread(&mut rt, "DDEMO1");
    let grip = rt.find("sidebar-grip").expect("sidebar grip");
    // A window where the widest sidebar leaves no room for the channel and the narrowest does.
    let fits_at = |rt: &mut Runtime<State>, w: f32, x: f32| {
        rt.set_viewport((w, 800.0), 1.0);
        settle(rt);
        let g = rt.find("sidebar-grip").unwrap_or(grip);
        rt.pointer_move(g.0, g.1);
        rt.pointer_down(g.0, g.1);
        drag_to(rt, g, x);
        rt.pointer_up(g.0 + x, g.1);
        settle(rt);
        side_by_side(rt)
    };
    let width = (1000..1500)
        .step_by(10)
        .map(|w| w as f32)
        .find(|&w| fits_at(&mut rt, w, -2000.0) && !fits_at(&mut rt, w, 2000.0))
        .expect("a window width where the sidebar decides");
    let g = rt.find("sidebar-grip").unwrap_or(grip);
    rt.pointer_move(g.0, g.1);
    rt.pointer_down(g.0, g.1);
    let mut flips = 0;
    // The sidebar is at its widest: in to the narrowest and out again.
    let path = (0..=60)
        .map(|i| -(i as f32) * 8.0)
        .chain((0..=60).rev().map(|i| -(i as f32) * 8.0));
    for dx in path {
        let before = side_by_side(&rt);
        drag_to(&mut rt, g, g.0 + dx);
        if side_by_side(&rt) != before {
            flips += 1;
            assert_at_once(&mut rt, &format!("{width} wide, dragged by {dx}"));
        }
    }
    rt.pointer_up(g.0, g.1);
    assert!(flips >= 2, "the drag crossed the threshold {flips} times");
}

/// A thread that covers the channel and closes leaves the channel where it was scrolled to.
#[test]
fn the_channel_keeps_its_place_under_a_thread_that_covered_it() {
    let mut rt = start((1000.0, 800.0), 0);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    rt.settle_all();
    settle(&mut rt);
    let to = rt.scroll_max_f64(LIST).unwrap().1 - 700.0;
    rt.update(|_, tx| {
        tx.release_stick_bottom(LIST);
        tx.scroll_to_instant(LIST, 0.0, to as f32);
    });
    rt.settle_all();
    settle(&mut rt);
    let offset = rt.scroll_offset_f64(LIST).unwrap().1;
    assert!((offset - to).abs() < 1.0, "scrolled up: {offset} of {to}");
    let list = info(&rt, LIST).unwrap().rect;
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .map(|m| m.ts.clone())
        .find(|ts| {
            info(&rt, ts).is_some_and(|e| {
                e.rect[1] > list[1] + 60.0 && e.rect[1] + e.rect[3] < list[1] + list[3] - 100.0
            })
        })
        .expect("a message that shows");
    let y = info(&rt, &ts).unwrap().rect[1];
    reply(&mut rt, &ts);
    settle(&mut rt);
    assert!(!side_by_side(&rt), "the thread covers the channel");
    press(&mut rt, "thread-close");
    wait(&mut rt, "the thread closing", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    let after = rt.scroll_offset_f64(LIST).expect("the channel is back").1;
    assert!(
        (after - offset).abs() < 1.0,
        "scrolled to {offset} before, {after} after"
    );
    let y_after = info(&rt, &ts).expect("the message still shows").rect[1];
    assert!(
        (y_after - y).abs() < 1.0,
        "the row moved from {y} to {y_after}"
    );
}
