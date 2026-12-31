//! Where an open thread sits: beside the channel when both fit, over the whole message area when
//! not. Opening and closing a thread keeps its motion; a window resize or a sidebar drag that
//! crosses the threshold swaps the layouts at once ("live resizing never animates"). The channel
//! keeps its place under a thread that covered it.

use crate::support;
use rune::Tx;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{
    self, State,
    theme::{CHANNEL_MIN_W, THREAD_MIN_W},
};
use slack_core::{Command, composer_key};
use std::time::Duration;
use support::{demo_state, hover, info, settle, step, wait};

const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};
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

/// One sidebar step from beside to covering closes the split's own thread pane. It is back with
/// the room, also when core has nothing new to publish.
#[test]
fn a_thread_is_beside_again_after_a_wide_sidebar_step() {
    let mut rt = start((1070.0, 800.0), 0);
    open_thread(&mut rt, "DDEMO1");
    rt.state.core_held = true;
    // The narrowest sidebar leaves room beside the thread, the widest does not.
    for (x, beside) in [(-2000.0, true), (2000.0, false), (-2000.0, true)] {
        let g = rt.find("sidebar-grip").expect("sidebar grip");
        rt.pointer_move(g.0, g.1);
        rt.pointer_down(g.0, g.1);
        drag_to(&mut rt, g, g.0 + x);
        rt.pointer_up(g.0 + x, g.1);
        settle(&mut rt);
        assert_eq!(side_by_side(&rt), beside, "dragged by {x}");
    }
    let pane = info(&rt, "inspector-pane").expect("the thread pane").rect[2];
    assert!(pane >= THREAD_MIN_W, "{pane}");
}

/// A thread that covers the channel and closes leaves the channel where it was scrolled to.
#[test]
fn the_channel_keeps_its_place_under_a_thread_that_covered_it() {
    let mut rt = start((1000.0, 800.0), 0);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    // The bookmarks bar pushes the list down by its height when it arrives.
    wait(&mut rt, "the bookmarks", |s| {
        !s.view_state().bookmarks.is_empty()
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

/// A narrow window with a thread open over the channel: opened wide, then resized.
fn narrow_with_thread() -> Runtime<State> {
    let mut rt = start((1400.0, 800.0), 0);
    rt.on_key = Some(ui::on_key);
    open_thread(&mut rt, "DDEMO1");
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(!side_by_side(&rt), "the thread covers the channel");
    rt
}

/// New message, Unreads and Threads show when opened under a covering thread: the thread stops
/// covering, and the focus lands in what opened.
#[test]
fn opening_a_view_under_a_covering_thread_shows_it() {
    let cases: [(&str, Key, Mods, &str); 3] = [
        (
            "new message",
            Key::Command('n'),
            Mods::CMD,
            "new-message-to",
        ),
        ("unreads", Key::Command('a'), CMD_SHIFT, "view-header"),
        ("threads", Key::Command('t'), CMD_SHIFT, "view-header"),
    ];
    for (what, key, mods, shown) in cases {
        let mut rt = narrow_with_thread();
        support::press(&mut rt, key, mods);
        wait(&mut rt, "the thread closing", |s| {
            s.view_state().thread.is_none()
        });
        settle(&mut rt);
        assert!(support::has_key(&rt, shown), "{what}: it shows");
        assert!(
            !support::has_key(&rt, "thread-main"),
            "{what}: no thread over it"
        );
        if what == "new message" {
            assert_eq!(
                support::focused_key(&rt).as_deref(),
                Some(shown),
                "{what}: focus"
            );
        } else {
            assert!(
                !rt.state.composer_focused(),
                "{what}: no composer keeps the focus"
            );
        }
    }
}

/// A channel at its bottom under a covering thread is not seen: a message arriving is not marked
/// read, Esc in the thread does not mark it, and closing the thread resumes reading.
#[test]
fn a_channel_hidden_by_the_thread_is_not_read() {
    let mut rt = start((1400.0, 800.0), 0);
    rt.click("DDEMO1");
    wait(&mut rt, "the dm", |s| {
        s.view_state().selected.as_deref() == Some("DDEMO1")
    });
    settle(&mut rt);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    reply(&mut rt, &ts);
    settle(&mut rt);
    assert!(!side_by_side(&rt));
    let last = |rt: &Runtime<State>| rt.state.sent_reads().last().cloned();
    assert!(
        matches!(last(&rt), Some(Command::ScrolledAway { .. })),
        "covered: not viewing, {:?}",
        last(&rt)
    );
    let n = rt.state.sent_reads().len();
    // Esc in the reply composer.
    support::press(&mut rt, Key::Escape, Mods::NONE);
    assert!(
        rt.state.sent_reads()[n..]
            .iter()
            .all(|c| !matches!(c, Command::MarkRead { .. })),
        "Esc does not mark the hidden channel: {:?}",
        &rt.state.sent_reads()[n..]
    );
    // Back in the open: reading resumes.
    press(&mut rt, "thread-close");
    wait(&mut rt, "the thread closing", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    assert!(
        matches!(last(&rt), Some(Command::ViewedLatest { .. })),
        "visible at its bottom again: {:?}",
        last(&rt)
    );
}

/// Crossing the threshold with the reply composer focused keeps typing going, caret and all.
#[test]
fn typing_continues_across_the_threshold() {
    let mut rt = start((1400.0, 800.0), 0);
    open_thread(&mut rt, "DDEMO1");
    support::type_text(&mut rt, "abc");
    support::press(&mut rt, Key::Left, Mods::NONE);
    for (w, beside) in [(1000.0, false), (1400.0, true)] {
        rt.set_viewport((w, 800.0), 1.0);
        settle(&mut rt);
        assert_eq!(side_by_side(&rt), beside);
        support::type_text(&mut rt, if beside { "Y" } else { "X" });
        support::press(&mut rt, Key::Left, Mods::NONE);
        support::press(&mut rt, Key::Left, Mods::NONE);
    }
    assert_eq!(rt.state.thread_composer_text(), "aYbXc");
}

/// Cmd+O and Cmd+J with the channel hidden by the thread do not act on the channel: Cmd+O attaches
/// to the reply composer, Cmd+J does nothing.
#[test]
fn channel_keys_leave_the_hidden_channel_alone() {
    let mut rt = narrow_with_thread();
    // Focus leaves the reply composer: the default target would be the channel's.
    press(&mut rt, "thread-header");
    rt.state.record_commands();
    support::press(&mut rt, Key::Command('j'), Mods::CMD);
    assert!(rt.state.sent_commands().is_empty());
    support::press(&mut rt, Key::Command('o'), Mods::CMD);
    rt.resolve_file_dialog_files(Some(vec![std::path::PathBuf::from("/no/such/dir/a.pdf")]))
        .unwrap();
    rt.frame(1.0 / 60.0);
    let thread = rt.state.view_state().thread.as_ref().unwrap();
    let want = composer_key(&thread.channel, Some(&thread.root_ts));
    let attached: Vec<String> = rt
        .state
        .sent_commands()
        .iter()
        .filter_map(|c| match c {
            Command::AttachFiles { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(attached, vec![want]);
}

/// Cmd+Shift+D, then one frame of `dt` seconds.
fn toggle_sidebar(rt: &mut Runtime<State>, dt: f64) {
    rt.key(KeyEvent {
        key: Key::Command('d'),
        mods: CMD_SHIFT,
    });
    step(rt, dt);
    settle(rt);
}

/// A thread open beside the channel in a window where the shown sidebar would leave the channel
/// no room: the sidebar is hidden, and Cmd+Shift+D makes the thread cover the channel.
fn sidebar_decides() -> Runtime<State> {
    let mut rt = start((1400.0, 800.0), 0);
    rt.on_key = Some(ui::on_key);
    open_thread(&mut rt, "DDEMO1");
    toggle_sidebar(&mut rt, 1.0 / 60.0);
    for w in (1000..1500).step_by(10) {
        rt.set_viewport((w as f32, 800.0), 1.0);
        settle(&mut rt);
        if !side_by_side(&rt) {
            continue;
        }
        toggle_sidebar(&mut rt, 1.0 / 60.0);
        let covers = !side_by_side(&rt);
        toggle_sidebar(&mut rt, 1.0 / 60.0);
        if covers {
            assert!(side_by_side(&rt));
            // The probing toggles may have cost the focus: start from the reply composer.
            press(&mut rt, "thread-composer-input");
            assert!(thread_composer_focused(&rt));
            return rt;
        }
    }
    panic!("no window width where the sidebar decides");
}

fn thread_composer_focused(rt: &Runtime<State>) -> bool {
    support::focused_key(rt)
        .is_some_and(|k| k.starts_with("thread-") && k.ends_with("composer-input"))
}

/// Back to a view opens it uncovered, as opening it does.
#[test]
fn back_to_a_pane_view_uncovers_it() {
    let mut rt = start((1400.0, 800.0), 0);
    rt.on_key = Some(ui::on_key);
    support::press(&mut rt, Key::Command('a'), CMD_SHIFT);
    wait(&mut rt, "unreads", |s| s.view_state().view.is_some());
    open_thread(&mut rt, "DDEMO1");
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(&mut rt);
    assert!(!side_by_side(&rt), "the thread covers the channel");
    support::press(&mut rt, Key::Command('['), Mods::CMD);
    wait(&mut rt, "unreads again", |s| s.view_state().view.is_some());
    wait(&mut rt, "the thread closing", |s| {
        s.view_state().thread.is_none()
    });
    assert!(support::has_key(&rt, "view-header"));
    assert!(!support::has_key(&rt, "thread-main"));
}

/// A side list replaces the sidebar only: the thread being read stays open.
#[test]
fn a_side_list_keeps_the_thread_open() {
    for key in ['m', 'k'] {
        let mut rt = narrow_with_thread();
        support::press(&mut rt, Key::Command(key), CMD_SHIFT);
        wait(&mut rt, "the side list", |s| s.view_state().side.is_some());
        settle(&mut rt);
        assert!(rt.state.view_state().thread.is_some(), "the thread is open");
        assert!(
            support::has_key(&rt, "thread-main"),
            "and covers the channel"
        );
    }
}

/// A sidebar toggle that makes the thread cover the channel tells core the channel is not seen.
#[test]
fn a_sidebar_toggle_that_covers_the_channel_reports_it_unseen() {
    let mut rt = sidebar_decides();
    let last = |rt: &Runtime<State>| rt.state.sent_reads().last().cloned();
    assert!(
        matches!(last(&rt), Some(Command::ViewedLatest { .. })),
        "seen beside the thread: {:?}",
        last(&rt)
    );
    toggle_sidebar(&mut rt, 1.0 / 60.0);
    assert!(!side_by_side(&rt));
    assert!(
        matches!(last(&rt), Some(Command::ScrolledAway { .. })),
        "covered: {:?}",
        last(&rt)
    );
}

/// The reply composer keeps the focus when the sidebar toggle swaps the layouts, on a normal
/// frame and on a slow one.
#[test]
fn the_reply_composer_keeps_focus_on_a_sidebar_toggle() {
    for dt in [1.0 / 60.0, 0.5] {
        let mut rt = sidebar_decides();
        assert!(thread_composer_focused(&rt), "before");
        toggle_sidebar(&mut rt, dt);
        assert!(!side_by_side(&rt));
        assert!(thread_composer_focused(&rt), "covered, frame {dt}");
        toggle_sidebar(&mut rt, dt);
        assert!(side_by_side(&rt));
        assert!(thread_composer_focused(&rt), "beside again, frame {dt}");
    }
}

/// A swap never moves the focus into the thread: with the channel composer focused, the reply
/// composer stays out of it (the covered channel cannot hold the focus itself).
#[test]
fn the_channel_composer_keeps_focus_across_a_swap() {
    let mut rt = sidebar_decides();
    press(&mut rt, "composer-input");
    settle(&mut rt);
    assert_eq!(support::focused_key(&rt).as_deref(), Some("composer-input"));
    toggle_sidebar(&mut rt, 1.0 / 60.0);
    assert!(!thread_composer_focused(&rt), "covered");
    toggle_sidebar(&mut rt, 1.0 / 60.0);
    assert!(!thread_composer_focused(&rt), "beside again");
}

/// A thread open beside the channel, its reply composer focused.
fn reply_focused() -> Runtime<State> {
    let mut rt = start((1400.0, 800.0), 0);
    rt.on_key = Some(ui::on_key);
    open_thread(&mut rt, "DDEMO1");
    press(&mut rt, "thread-composer-input");
    settle(&mut rt);
    assert!(thread_composer_focused(&rt));
    rt
}

/// Narrows the window so the thread covers the channel, and widens it again, with no input
/// between; then reports whether the reply composer has the focus.
fn swap_there_and_back(rt: &mut Runtime<State>) -> bool {
    rt.set_viewport((1000.0, 800.0), 1.0);
    settle(rt);
    assert!(!side_by_side(rt), "covered");
    rt.set_viewport((1400.0, 800.0), 1.0);
    settle(rt);
    assert!(side_by_side(rt), "beside again");
    thread_composer_focused(rt)
}

/// A press that took the focus away is the user's: a later swap never pulls it back.
#[test]
fn a_click_away_from_the_reply_composer_is_not_undone_by_a_swap() {
    let mut rt = reply_focused();
    press(&mut rt, "thread-header");
    settle(&mut rt);
    assert!(!thread_composer_focused(&rt), "the click moved the focus");
    assert!(!swap_there_and_back(&mut rt), "focus stays away");
}

#[test]
fn tabbing_away_from_the_reply_composer_is_not_undone_by_a_swap() {
    let mut rt = reply_focused();
    support::press(&mut rt, Key::Tab, Mods::NONE);
    settle(&mut rt);
    assert!(!thread_composer_focused(&rt), "Tab moved the focus");
    assert!(!swap_there_and_back(&mut rt), "focus stays away");
}

#[test]
fn losing_the_window_focus_is_not_undone_by_a_swap() {
    let mut rt = reply_focused();
    rt.window_focus(false);
    settle(&mut rt);
    rt.window_focus(true);
    settle(&mut rt);
    let before = thread_composer_focused(&rt);
    // Whatever Rune restored on its own stays; a swap adds nothing to it.
    assert_eq!(swap_there_and_back(&mut rt), before);
}

/// A thread closed from its composer (the X, Cmd+.) leaves no memory of the focus for the next.
#[test]
fn a_closed_thread_leaves_no_focus_for_the_next() {
    for by_key in [false, true] {
        let mut rt = reply_focused();
        if by_key {
            support::press(&mut rt, Key::Command('.'), Mods::CMD);
        } else {
            press(&mut rt, "thread-close");
        }
        wait(&mut rt, "the thread closing", |s| {
            s.view_state().thread.is_none()
        });
        settle(&mut rt);
        open_thread(&mut rt, "DDEMO1");
        press(&mut rt, "thread-header");
        settle(&mut rt);
        assert!(!thread_composer_focused(&rt), "the header has the focus");
        assert!(!swap_there_and_back(&mut rt), "no stale focus");
    }
}

/// Where the row the channel holds on to is drawn: the newest at the end, else the top one.
fn held(rt: &Runtime<State>, ts: &str) -> f32 {
    info(rt, ts).expect("the held row").rect[1]
}

/// Opening and closing a thread narrows and widens the channel, and messages wrap anew. The
/// row the list holds on to stays where it is in every frame, at the end and scrolled up.
#[test]
fn a_thread_leaves_the_channel_in_its_place() {
    for up in [false, true] {
        let mut rt = start((1200.0, 800.0), 0);
        rt.click("CDEMOGEN");
        // The bookmarks bar pushes the list down by its height when it arrives.
        wait(&mut rt, "the channel", |s| {
            s.view_state().selected.as_deref() == Some("CDEMOGEN")
                && !s.view_state().bookmarks.is_empty()
        });
        rt.settle_all();
        settle(&mut rt);
        if up {
            let to = rt.scroll_max_f64(LIST).unwrap().1 - 700.0;
            rt.update(|_, tx| {
                tx.release_stick_bottom(LIST);
                tx.scroll_to_instant(LIST, 0.0, to as f32);
            });
            rt.settle_all();
            settle(&mut rt);
        }
        let list = info(&rt, LIST).expect("the list").rect;
        let mut shown: Vec<_> = support::message_rows(&rt)
            .into_iter()
            .filter(|(_, r)| r[1] > list[1] && r[1] + r[3] < list[1] + list[3] - 60.0)
            .collect();
        shown.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
        let top = shown.first().expect("a row in sight").0.clone();
        let reply_to = shown.last().expect("a row in sight").0.clone();
        let anchor = match up {
            true => top,
            false => rt.state.view_state().messages.last().unwrap().ts.clone(),
        };
        let at = held(&rt, &anchor);
        for open in [true, false] {
            if open {
                hover(&mut rt, &reply_to);
                press(&mut rt, &format!("reply-{reply_to}"));
            } else {
                press(&mut rt, "thread-close");
            }
            let mut after = 0;
            for frame in 0..600 {
                std::thread::sleep(Duration::from_millis(5));
                rt.update(|s, tx: &mut Tx| s.wake_refresh(tx, false));
                step(&mut rt, 1.0 / 60.0);
                let y = held(&rt, &anchor);
                assert!(
                    (y - at).abs() < 0.5,
                    "up {up}, open {open}, frame {frame}: {at} to {y}"
                );
                after += usize::from(rt.state.view_state().thread.is_some() == open);
                if after > 40 {
                    break;
                }
            }
            assert!(after > 40, "the thread never {open}");
        }
    }
}
