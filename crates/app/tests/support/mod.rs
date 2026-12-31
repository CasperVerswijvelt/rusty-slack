//! Helpers shared by the headless UI tests (`mod support;`).
#![allow(dead_code)]

pub mod dialog;
pub mod folds;
pub mod title_bar;
pub mod windows;

use rune::text::TextSystem;
use rune::{Env, Key, KeyEvent, Mods, PresentedOutcome, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, DemoWorkspace, Doc, DocBlock, Inline, MessageRow, Source, Style};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Call before `set_var`: under `cargo test` the variable would reach every other test of the
/// program, which then fail for no reason they show.
pub fn own_process() {
    assert!(
        std::env::var_os("NEXTEST").is_some(),
        "this test sets a variable for its whole process: run it with `cargo nextest run`"
    );
}

/// A temp folder of this test's own, removed when the guard drops: keep it bound.
pub fn scratch() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    (tmp, dir)
}

/// `normal` as the limit of a wait for the core: longer for a core slowed on purpose.
pub fn scaled(normal: Duration) -> Duration {
    normal + slack_core::core_delay() * 200
}

/// How long a wait for the core lasts before the test fails.
fn wait_limit() -> Duration {
    scaled(Duration::from_secs(20))
}

/// The document of a field holding `text` and then emoji `name` as a pill.
pub fn emoji_doc(text: &str, name: &str) -> Doc {
    toned_emoji_doc(text, name, None)
}

/// [`emoji_doc`] in a skin tone.
pub fn toned_emoji_doc(text: &str, name: &str, skin_tone: Option<u8>) -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(vec![
            Inline::Text {
                text: text.into(),
                style: Style::default(),
            },
            Inline::Emoji {
                name: name.into(),
                skin_tone,
                style: Default::default(),
            },
        ])],
    }
}

/// `state` in the Compact layout when `LAYOUT=compact` is set, for the benchmarks.
pub fn in_layout(mut state: State) -> State {
    if std::env::var("LAYOUT").is_ok_and(|v| v == "compact") {
        // The benchmarks only read it, so it goes once loaded. One that changes a setting
        // would have to keep the folder.
        let (_tmp, dir) = scratch();
        std::fs::write(dir.join("settings.json"), r#"{"layout":"compact"}"#).unwrap();
        state.load_settings(&dir);
    }
    state
}

/// The primary modifier as the host reports it: Cmd on macOS, elsewhere Ctrl, which sets `cmd`
/// and `ctrl`.
pub fn primary() -> Mods {
    Mods {
        ctrl: cfg!(not(target_os = "macos")),
        ..Mods::CMD
    }
}

/// One frame of `dt` seconds, then what the host does once it presented: runs the
/// `after_presented` callbacks (the jump tint's fade waits for them).
pub fn step(rt: &mut Runtime<State>, dt: f64) {
    rt.frame(dt);
    for id in rt.core_mut().take_after_presented() {
        rt.core_mut()
            .answer_after_presented(id, PresentedOutcome::Presented(None));
    }
}

/// Lets the app come to rest: every core is idle, its view is taken as the window does, and a
/// second of frames ended the animations and fades. Again when a frame asked core for more. A
/// view a test made itself stays. See [`settle_frames`] for an in-between state.
pub fn settle(rt: &mut Runtime<State>) {
    for _ in 0..5 {
        rt.state.settle_cores(wait_limit());
        let sent = rt.state.commands_sent();
        if rt.state.has_news() {
            rt.update(|s, tx| s.take_news(tx));
            step_until_quiet(rt);
        }
        if rt.state.commands_sent() != sent {
            continue;
        }
        settle_frames(rt);
        if rt.state.commands_sent() == sent {
            return;
        }
    }
    let sent = rt.state.sent_commands();
    let last = &sent[sent.len().saturating_sub(5)..];
    let media = rt.state.media_requests();
    let media = &media[media.len().saturating_sub(5)..];
    panic!("the app keeps asking core for more, last: {last:?}, media: {media:?}");
}

/// Frames until one asks core for nothing more: a list that mounts a few rows each frame asks
/// for their pictures over several, which is one round of [`settle`], not one per frame.
fn step_until_quiet(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        let sent = rt.state.commands_sent();
        step(rt, 1.0 / 60.0);
        if rt.state.commands_sent() == sent {
            return;
        }
    }
}

/// One second of frames, with nothing new from core: animations and fades end.
pub fn settle_frames(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        step(rt, 0.05);
    }
}

/// A key press and one frame.
pub fn press(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

/// Space, down and up: what presses a focused button. Return presses only rows and links.
pub fn space(rt: &mut Runtime<State>) {
    let ev = KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::NONE,
    };
    rt.key(ev.clone());
    rt.frame(1.0 / 60.0);
    rt.key_up(ev);
    rt.frame(1.0 / 60.0);
}

pub fn type_text(rt: &mut Runtime<State>, s: &str) {
    press(rt, Key::Text(s.into()), Mods::NONE);
}

/// An element with `k` as its key is on screen (not leaving).
pub fn has_key(rt: &Runtime<State>, k: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

pub fn focused_key(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Tab into the list whose path holds `list` ("/rail/" or "/sidebar-rows/"), then arrows to
/// the item `key`.
pub fn arrow_to(rt: &mut Runtime<State>, list: &str, key: &str) {
    let inside = |rt: &Runtime<State>| {
        let all = rt.elements();
        all.iter().any(|e| e.focused && e.path.contains(list))
    };
    for _ in 0..200 {
        if inside(rt) {
            break;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    press(rt, Key::Home, Mods::NONE);
    for _ in 0..200 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Down, Mods::NONE);
    }
    panic!("{key} never focused");
}

/// Polls `state` (the core's updates) until `done`, failing after [`wait_limit`].
pub fn wait_state(state: &mut State, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + wait_limit();
    while !done(state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
        state.refresh();
    }
}

/// [`wait_state`] on the runtime's state, then a redraw and a second of frames.
pub fn wait(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    wait_state(&mut rt.state, what, done);
    rt.invalidate();
    settle(rt);
}

/// Waits for the demo's first sync. The first view comes from the cache, and what a test writes
/// before the sync lands can be overwritten by it. The muted list is not cached, so the muted
/// #random shows the sync is in.
pub fn wait_synced(rt: &mut Runtime<State>) {
    wait(rt, "the first sync", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
        rows.any(|r| r.id == "CDEMORND" && r.muted)
    });
}

/// Waits for the message just sent, ending in `text`, to be the last of `rows` as Slack took it,
/// and returns its ts. Until then it is a local row: `last_own_ts` skips it (Cmd+Up would edit
/// an older message) and its ts is not the one it keeps.
pub fn wait_sent(
    rt: &mut Runtime<State>,
    text: &str,
    rows: fn(&State) -> &[Arc<MessageRow>],
) -> String {
    let sent = |m: &Arc<MessageRow>| {
        m.local_id.is_none() && (m.edit_doc.as_ref()).is_some_and(|d| d.to_draft().ends_with(text))
    };
    wait(rt, "the sent message", |s| rows(s).last().is_some_and(sent));
    rows(&rt.state).last().unwrap().ts.clone()
}

/// Removes the clips the demo played, when the test's thread ends. Each test has a process of
/// its own under nextest, and with it a clip folder of its own.
struct DemoMedia;

impl Drop for DemoMedia {
    fn drop(&mut self) {
        slack_core::remove_demo_media();
    }
}

thread_local!(static DEMO_MEDIA: DemoMedia = const { DemoMedia });

/// Arms that removal, for a demo state not made by [`demo_state`].
pub fn clean_demo_media() {
    DEMO_MEDIA.with(|_| ());
}

/// A demo state (Main workspace, UTC) that records the commands it sends.
pub fn demo_state() -> State {
    clean_demo_media();
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.record_commands();
    state
}

/// A 1200x800 runtime on `state`, past its first frames. `on_key` wires the app's key handler,
/// as Rune's host does for every key nothing focused handled.
pub fn launch(state: State, on_key: bool) -> Runtime<State> {
    clean_demo_media();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    if on_key {
        rt.on_key = Some(ui::on_key);
    }
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

/// As [`launch`] with the app's own fonts (Lato first, as `main.rs` sets them), so text measures
/// as it does in the window.
pub fn launch_lato(state: State, on_key: bool) -> Runtime<State> {
    let mut text = TextSystem::default();
    text.set_respect_user_font_smoothing(false);
    for font in rusty_slack::FONTS {
        text.add_font_bytes(*font);
    }
    text.set_families("Lato, Inter", "ui-monospace");
    let mut rt = Runtime::with_text(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0), text);
    if on_key {
        rt.on_key = Some(ui::on_key);
    }
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

pub fn demo_runtime() -> Runtime<State> {
    launch(demo_state(), false)
}

/// [`demo_runtime`] with the app's `on_key` wired.
pub fn demo_runtime_keys() -> Runtime<State> {
    launch(demo_state(), true)
}

/// The node a screen reader is on.
pub fn reader(rt: &Runtime<State>) -> rune::a11y::Node {
    let tree = rt.accessibility_tree();
    let found = tree.nodes.into_iter().find(|(id, _)| *id == tree.focus);
    found.expect("the reader focus").1
}

/// The on-screen (not leaving) element with key `k`.
pub fn info(rt: &Runtime<State>, k: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

/// An element with text `t` is on screen (not leaving).
pub fn has_text(rt: &Runtime<State>, t: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.text.as_deref() == Some(t) && !e.exiting)
}

/// Moves the pointer onto the element with key `k` and renders a frame.
pub fn hover(rt: &mut Runtime<State>, k: &str) {
    let r = info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
}

/// Opens rail tab `name` ("DMs"): its item, or in a low window its row under More.
pub fn open_tab(rt: &mut Runtime<State>, name: &str) {
    let tile = format!("rail-tile-{name}");
    if has_key(rt, &tile) {
        rt.click(&tile);
    } else {
        rt.click("rail-tile-More");
        settle(rt);
        rt.click(&format!("more-{}", name.to_lowercase()));
    }
}

/// A press and release on the middle of element `k`, and one frame.
pub fn click(rt: &mut Runtime<State>, k: &str) {
    let r = info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(folds::FRAME);
}

/// The pointer in the message area, off the side column.
pub fn pointer_away(rt: &mut Runtime<State>) {
    rt.pointer_move(700.0, 400.0);
    step(rt, folds::FRAME);
}

/// The open conversation's id.
pub fn channel(rt: &Runtime<State>) -> String {
    rt.state.view_state().selected.clone().unwrap()
}

/// How many recorded sent commands match `f`.
pub fn count(rt: &Runtime<State>, f: impl Fn(&Command) -> bool) -> usize {
    rt.state.sent_commands().iter().filter(|c| f(c)).count()
}

/// Clicks the title bar's drag area at its right end, clear of the search bar and its panel.
pub fn click_title_bar(rt: &mut Runtime<State>) {
    let r = info(rt, "title-drag").expect("the title bar").rect;
    let (x, y) = (r[0] + r[2] - 20.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// The message rows drawn (their key is the ts), as (ts, rect).
pub fn message_rows(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let k = e.key?;
            (k.contains('.') && k.chars().all(|c| c.is_ascii_digit() || c == '.'))
                .then_some((k, e.rect))
        })
        .collect()
}

/// The topmost element at (`x`, `y`), but for the window's frame overlay, is the element keyed
/// `host` or inside it.
pub fn topmost_in(rt: &Runtime<State>, x: f32, y: f32, host: &str) -> bool {
    let Some(h) = info(rt, host) else {
        return false;
    };
    let top = rt
        .elements_at(x, y)
        .into_iter()
        .find(|p| p.key.as_deref() != Some("chrome-border"));
    top.is_some_and(|p| {
        let path = p.path.as_str();
        path == h.path || path.starts_with(&format!("{}/", h.path))
    })
}

/// Points over the overlap of two rects, a grid of at most 6 by 6, none when they do not meet.
pub fn overlap_points(a: [f32; 4], b: [f32; 4]) -> Vec<(f32, f32)> {
    let (x0, x1) = (a[0].max(b[0]), (a[0] + a[2]).min(b[0] + b[2]));
    let (y0, y1) = (a[1].max(b[1]), (a[1] + a[3]).min(b[1] + b[3]));
    if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
        return Vec::new();
    }
    let at = |lo: f32, hi: f32, i: usize| lo + (hi - lo) * (i as f32 + 0.5) / 6.0;
    (0..6)
        .flat_map(|i| (0..6).map(move |j| (at(x0, x1, i), at(y0, y1, j))))
        .collect()
}

/// Shows the VIPs as on a real account, where they cannot be changed yet. Until the next view
/// from core.
pub fn lock_vips(state: &mut State) {
    let can = slack_core::vip_writable(false);
    state.edit_view(|view| {
        view.vip.writable = can;
        if let Some(p) = &mut view.profile {
            p.vip_can_change &= can;
        }
        if let Some(p) = &mut view.full_profile {
            p.vip_can_change &= can;
        }
        for row in view.sections.iter_mut().flat_map(|s| &mut s.rows) {
            row.vip_can_change &= can;
        }
    });
}
