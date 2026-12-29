//! Previous and next in the large view. Headless, on the pictures of the demo's #design.

use std::sync::Arc;

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, ClipPhase, Pane, State};
use slack_core::{Command, ViewState};

use crate::clip_rig;
use crate::support;
use support::{demo_state, focused_key, has_key, has_text, info, press, settle, step, wait};

/// Three pictures in a row near the end of #design; `LAST` is its newest.
const FIRST: &str = "FDEMO291I";
const MIDDLE: &str = "FDEMO294I";
const LAST: &str = "FDEMO297I";

/// A window of `height`.
fn window(height: f32) -> Runtime<State> {
    let mut rt = Runtime::new(
        demo_state(),
        ui::view,
        (1200.0, height),
        Env::new(true, 1.0),
    );
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt
}

/// #design, scrolled to its newest message.
fn design() -> Runtime<State> {
    design_in(window(800.0))
}

fn design_in(mut rt: Runtime<State>) -> Runtime<State> {
    rt.click("CDEMODSN");
    wait(&mut rt, "#design", |s| {
        s.view_state().selected.as_deref() == Some("CDEMODSN")
            && (s.view_state().messages.iter()).any(|m| m.files.iter().any(|f| f.id == LAST))
    });
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle(&mut rt);
    rt
}

/// Wheels the message list until the middle of `k` is well inside it.
fn bring(rt: &mut Runtime<State>, k: &str) {
    for _ in 0..40 {
        let r = info(rt, k).unwrap_or_else(|| panic!("{k}")).rect;
        let off = r[1] + r[3] / 2.0 - 390.0;
        if off.abs() < 40.0 {
            return;
        }
        let mut ev = rune::WheelEvent::default();
        (ev.dy, ev.x, ev.y) = (-off, 700.0, 300.0);
        rt.wheel_event(ev);
        settle(rt);
    }
}

fn open(rt: &mut Runtime<State>, id: &str) {
    let preview = format!("preview-{id}");
    bring(rt, &preview);
    let r = info(rt, &preview).unwrap().rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
    assert_eq!(rt.state.viewer_file(), Some(id));
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

fn click(rt: &mut Runtime<State>, k: &str) {
    rt.click(k);
    settle(rt);
}

fn count(rt: &Runtime<State>) -> (usize, usize) {
    let text = info(rt, "viewer-count").expect("the count").text.unwrap();
    let (at, of) = text.split_once(" of ").unwrap();
    (at.parse().unwrap(), of.parse().unwrap())
}

fn disabled(rt: &Runtime<State>, k: &str) -> bool {
    info(rt, k).unwrap_or_else(|| panic!("{k}")).disabled
}

/// What core publishes, as the wake-up brings it.
fn publish(rt: &mut Runtime<State>, change: impl FnOnce(&mut ViewState)) {
    let mut view = rt.state.view_state().clone();
    change(&mut view);
    rt.update(move |s, tx| s.wake_with(view, tx));
    settle(rt);
}

/// Keeps only the messages with the files `ids`, and nothing older to load.
fn only(rt: &mut Runtime<State>, ids: &[&str]) {
    let ids: Vec<String> = ids.iter().map(|i| i.to_string()).collect();
    rt.state.edit_view(move |v| {
        v.messages
            .retain(|m| m.files.iter().any(|f| ids.contains(&f.id)));
        v.has_older = false;
    });
    rt.invalidate();
    settle(rt);
}

#[test]
fn the_keys_and_buttons_step_through_the_pictures() {
    let mut rt = design();
    open(&mut rt, MIDDLE);
    let (at, of) = count(&rt);
    assert_eq!(at, of - 1);
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.viewer_file(), Some(LAST));
    assert_eq!(count(&rt), (of, of));
    assert!(disabled(&rt, "viewer-next") && !disabled(&rt, "viewer-prev"));
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.viewer_file(), Some(LAST), "no wrap");
    key(&mut rt, Key::Left);
    key(&mut rt, Key::Left);
    assert_eq!(rt.state.viewer_file(), Some(FIRST));
    click(&mut rt, "viewer-next");
    assert_eq!(rt.state.viewer_file(), Some(MIDDLE));
    click(&mut rt, "viewer-prev");
    assert_eq!(rt.state.viewer_file(), Some(FIRST));
    // A press on a button that can do no more does not close the view.
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Right);
    let r = info(&rt, "viewer-next").unwrap().rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(LAST));
    // The buttons sit at the sides, halfway down.
    let panel = info(&rt, "viewer-panel").unwrap().rect;
    let prev = info(&rt, "viewer-prev").unwrap().rect;
    assert!((prev[1] + prev[3] / 2.0 - panel[1] - panel[3] / 2.0).abs() < 1.0);
    assert!(prev[0] - panel[0] < 20.0 && panel[0] + panel[2] - r[0] - r[2] < 20.0);
}

#[test]
fn a_step_resets_the_zoom_and_the_turn() {
    let mut rt = design();
    open(&mut rt, MIDDLE);
    let size = (1200.0, 800.0);
    click(&mut rt, "viewer-rotate");
    click(&mut rt, "viewer-zoom-in");
    assert_eq!(rt.state.viewer_turns(), Some(1));
    let zoomed = rt.state.viewer_percent(size);
    key(&mut rt, Key::Left);
    assert_eq!(rt.state.viewer_file(), Some(MIDDLE), "zoomed: it pans");
    click(&mut rt, "viewer-prev");
    assert_eq!(rt.state.viewer_file(), Some(FIRST));
    click(&mut rt, "viewer-next");
    assert_eq!(rt.state.viewer_turns(), Some(0));
    assert_ne!(rt.state.viewer_percent(size), zoomed);
    assert!(disabled(&rt, "viewer-zoom-out"), "fitted");
}

/// What presses a focused button.
fn space() -> Key {
    Key::Text(" ".into())
}

#[test]
fn the_focus_stays_on_the_button_and_each_step_is_said() {
    let mut rt = design();
    open(&mut rt, MIDDLE);
    let (_, of) = count(&rt);
    assert_eq!(info(&rt, "viewer-next").unwrap().role, "button");
    assert_eq!(info(&rt, "viewer-next").unwrap().label.unwrap(), "Next");
    assert_eq!(info(&rt, "viewer-prev").unwrap().label.unwrap(), "Previous");
    rt.update(|_, tx| tx.focus("viewer-prev", true));
    settle(&mut rt);
    press(&mut rt, space(), Mods::NONE);
    let name = format!("wide-291.png, {} of {of}", of - 2);
    let said = rt.take_announcements();
    assert!(said.iter().any(|a| a.0 == name), "{name}: {said:?}");
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("viewer-prev"));
    rt.update(|_, tx| tx.focus("viewer-next", true));
    settle(&mut rt);
    press(&mut rt, space(), Mods::NONE);
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("viewer-next"));
    press(&mut rt, space(), Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(LAST));
    assert_eq!(focused_key(&rt).as_deref(), Some("viewer-panel"));
}

#[test]
fn one_picture_has_no_buttons_and_no_count() {
    let mut rt = design();
    only(&mut rt, &[LAST]);
    open(&mut rt, LAST);
    assert!(!has_key(&rt, "viewer-prev") && !has_key(&rt, "viewer-next"));
    assert!(!has_key(&rt, "viewer-count"));
    key(&mut rt, Key::Left);
    assert_eq!(rt.state.viewer_file(), Some(LAST));
}

#[test]
fn a_step_never_draws_a_blank_frame() {
    let mut rt = design();
    open(&mut rt, MIDDLE);
    let images = |rt: &Runtime<State>| -> Vec<(bool, f32, [f32; 4])> {
        (rt.elements().iter())
            .filter(|e| e.key.as_deref() == Some("viewer-image"))
            .map(|e| (e.exiting, e.opacity, e.rect))
            .collect()
    };
    rt.key(rune::KeyEvent {
        key: Key::Left,
        mods: Mods::NONE,
    });
    let mut both = 0;
    for _ in 0..20 {
        step(&mut rt, 1.0 / 60.0);
        let now = images(&rt);
        let drawn: f32 = now.iter().map(|i| i.1).sum();
        // The one fades in as the other fades out, on one curve.
        assert!(drawn > 0.95, "{now:?}");
        assert!(now.iter().all(|i| i.2[2] > 1.0 && i.2[3] > 1.0), "{now:?}");
        both += usize::from(now.len() == 2);
        assert!(!rt.elements().iter().any(|e| e.flying), "a step flies");
    }
    assert!(both > 3, "a cross-fade: {both}");
    assert_eq!(images(&rt).len(), 1);
}

#[test]
fn closing_on_another_picture_flies_to_its_thumbnail_and_focuses_it() {
    // Tall enough to have both pictures on screen.
    let mut rt = design_in(window(1600.0));
    open(&mut rt, MIDDLE);
    key(&mut rt, Key::Right);
    let home = format!("preview-image-{LAST}");
    press(&mut rt, Key::Escape, Mods::NONE);
    // The thumbnail comes back at the size of the view and shrinks into its place.
    let flew = (0..6).any(|_| {
        step(&mut rt, 1.0 / 60.0);
        info(&rt, &home).is_some_and(|e| !e.exiting && e.rect[2] > e.target[2] + 1.0)
    });
    assert!(flew);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), None);
    assert!(!has_key(&rt, "viewer"));
    assert!(has_key(&rt, &home) && has_key(&rt, &format!("preview-image-{MIDDLE}")));
    assert_eq!(focused_key(&rt), Some(format!("preview-open-{LAST}")));
}

#[test]
fn closing_on_a_picture_out_of_sight_fades_and_goes_back_to_what_opened_it() {
    let mut rt = design();
    open(&mut rt, LAST);
    let (at, _) = count(&rt);
    for _ in 1..at.min(15) {
        key(&mut rt, Key::Left);
    }
    let shown = rt.state.viewer_file().unwrap().to_string();
    assert!(!has_key(&rt, &format!("preview-{shown}")));
    press(&mut rt, Key::Escape, Mods::NONE);
    for _ in 0..3 {
        step(&mut rt, 1.0 / 60.0);
        assert!(!rt.elements().iter().any(|e| e.flying), "nothing flies");
    }
    settle(&mut rt);
    assert!(!has_key(&rt, "viewer"));
    assert_eq!(focused_key(&rt), Some(format!("preview-open-{LAST}")));
}

#[test]
fn the_start_of_the_list_asks_for_older_messages_and_goes_on() {
    let mut rt = design();
    let older: Vec<_> = (rt.state.view_state().messages.iter())
        .filter(|m| m.files.iter().any(|f| f.id == FIRST))
        .cloned()
        .collect();
    only(&mut rt, &[MIDDLE]);
    rt.state.edit_view(|v| v.has_older = true);
    open(&mut rt, MIDDLE);
    rt.state.record_commands();
    assert_eq!(count(&rt), (1, 1));
    click(&mut rt, "viewer-prev");
    assert!(
        (rt.state.sent_commands().iter()).any(|c| matches!(c, Command::LoadOlder)),
        "it asks"
    );
    assert_eq!(
        info(&rt, "viewer-prev").unwrap().label.unwrap(),
        "Previous, loading"
    );
    publish(&mut rt, |v| {
        v.messages.splice(0..0, older);
        v.older.answered += 1;
        v.has_older = false;
    });
    assert_eq!(rt.state.viewer_file(), Some(FIRST));
    assert_eq!(count(&rt), (1, 2));
}

#[test]
fn a_clip_stops_at_a_step_and_stepping_to_it_does_not_play() {
    let (mut rt, players) = clip_rig::tall();
    let video = clip_rig::play(&mut rt, clip_rig::VIDEO);
    clip_rig::run(&mut rt, 1.0);
    click(&mut rt, &format!("clip-large-{}", clip_rig::VIDEO));
    assert!(has_key(&rt, "viewer-next"), "the channel has pictures");
    let back = if disabled(&rt, "viewer-prev") {
        (Key::Right, Key::Left)
    } else {
        (Key::Left, Key::Right)
    };
    // The focus is on the clip's Play, which leaves Left and Right to the list.
    key(&mut rt, back.0);
    assert_ne!(rt.state.viewer_file(), Some(clip_rig::VIDEO));
    assert!(clip_rig::player(&players, 0).borrow().dropped);
    key(&mut rt, back.1);
    assert_eq!(rt.state.viewer_file(), Some(clip_rig::VIDEO));
    let phase = clip_rig::view(&rt, Pane::Channel, &video).phase;
    assert_eq!(phase, ClipPhase::Idle);
    assert_eq!(players.borrow().len(), 1);
}

#[test]
fn a_file_list_steps_and_closes_on_the_shown_row() {
    let mut rt = window(1600.0);
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", |s| {
        (s.view_state().view.as_ref()).is_some_and(|d| d.files().is_some_and(|f| f.len() > 3))
    });
    let pictures: Vec<String> = {
        let view = rt.state.view_state();
        let files = view.view.as_ref().unwrap().files().unwrap();
        (files.iter())
            .filter(|f| {
                slack_core::ImageViewer::for_item(f)
                    .is_some_and(|v| v.kind == slack_core::ViewerKind::Picture)
            })
            .map(|f| f.id.clone())
            .collect()
    };
    click(&mut rt, &format!("file-row-{}", pictures[0]));
    assert_eq!(rt.state.viewer_file(), Some(pictures[0].as_str()));
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.viewer_file(), Some(pictures[1].as_str()));
    key(&mut rt, Key::Escape);
    assert_eq!(rt.state.viewer_file(), None);
    assert_eq!(focused_key(&rt), Some(format!("file-row-{}", pictures[1])));
}

#[test]
fn a_deleted_picture_stays_and_is_stepped_over_afterwards() {
    let mut rt = design();
    open(&mut rt, MIDDLE);
    let (_, of) = count(&rt);
    publish(&mut rt, |v| {
        v.deleted_files = Arc::new([MIDDLE.to_string()].into());
    });
    assert_eq!(rt.state.viewer_file(), Some(MIDDLE));
    key(&mut rt, Key::Right);
    assert_eq!(rt.state.viewer_file(), Some(LAST));
    assert_eq!(count(&rt), (of - 1, of - 1));
    key(&mut rt, Key::Left);
    assert_eq!(rt.state.viewer_file(), Some(FIRST));
    assert!(!has_text(&rt, "Loading…"));
}

#[test]
fn a_page_arriving_behind_the_delete_confirm_does_not_step() {
    let mut rt = design();
    let older: Vec<_> = (rt.state.view_state().messages.iter())
        .filter(|m| m.files.iter().any(|f| f.id == FIRST))
        .cloned()
        .collect();
    // `LAST` is yours.
    only(&mut rt, &[LAST]);
    rt.state.edit_view(|v| v.has_older = true);
    open(&mut rt, LAST);
    rt.state.record_commands();
    click(&mut rt, "viewer-prev");
    click(&mut rt, "viewer-more");
    click(&mut rt, "viewer-menu-delete");
    publish(&mut rt, |v| {
        v.messages.splice(0..0, older);
        v.older.answered += 1;
        v.has_older = false;
    });
    assert_eq!(rt.state.viewer_file(), Some(LAST));
    assert!(has_key(&rt, "file-delete-confirm"));
    key(&mut rt, Key::Escape);
    assert_eq!(rt.state.viewer_file(), Some(LAST));
    assert_eq!(info(&rt, "viewer-prev").unwrap().label.unwrap(), "Previous");
}

#[test]
fn a_step_that_removes_the_focused_control_focuses_the_side_button() {
    let (mut rt, _players) = clip_rig::tall();
    clip_rig::play(&mut rt, clip_rig::VIDEO);
    clip_rig::run(&mut rt, 1.0);
    click(&mut rt, &format!("clip-large-{}", clip_rig::VIDEO));
    let (away, back) = if disabled(&rt, "viewer-prev") {
        (Key::Right, Key::Left)
    } else {
        (Key::Left, Key::Right)
    };
    let side = |rt: &Runtime<State>, toward: &Key| {
        let (to, other) = match toward {
            Key::Left => ("viewer-prev", "viewer-next"),
            _ => ("viewer-next", "viewer-prev"),
        };
        let to = if disabled(rt, to) { other } else { to };
        Some(to.to_string())
    };
    // The clip's Play has the focus, and goes with the video.
    key(&mut rt, away.clone());
    assert_ne!(rt.state.viewer_file(), Some(clip_rig::VIDEO));
    assert_eq!(focused_key(&rt), side(&rt, &away));
    rt.update(|_, tx| tx.focus("viewer-rotate", true));
    settle(&mut rt);
    key(&mut rt, back.clone());
    assert_eq!(rt.state.viewer_file(), Some(clip_rig::VIDEO));
    assert_eq!(focused_key(&rt), side(&rt, &back));
}

#[test]
fn closing_on_a_playing_video_whose_message_is_out_of_sight_plays_on_in_the_bar() {
    let (mut rt, players) = clip_rig::tall();
    let video = clip_rig::play(&mut rt, clip_rig::VIDEO);
    clip_rig::run(&mut rt, 1.0);
    click(&mut rt, &format!("clip-large-{}", clip_rig::VIDEO));
    // New messages push it away while it is watched.
    publish(&mut rt, |v| {
        let last = v.messages.last().unwrap().clone();
        v.messages.extend((0..60).map(|i| {
            let mut row = (*last).clone();
            row.ts = format!("2000000000.{i:06}");
            row.files.clear();
            Arc::new(row)
        }));
    });
    let newest = rt.state.view_state().messages.last().unwrap().ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(newest));
    settle(&mut rt);
    let preview = format!("preview-{}", clip_rig::VIDEO);
    let seen = info(&rt, &preview).is_some_and(|e| e.visible[3] > 0.0);
    assert!(!seen, "out of sight");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), None);
    let made = clip_rig::player(&players, 0);
    assert!(!made.borrow().calls.contains(&"pause".to_string()));
    let phase = clip_rig::view(&rt, Pane::Channel, &video).phase;
    assert_eq!(phase, ClipPhase::Playing);
    assert!(rt.state.clip_bar().is_some());
}

#[test]
fn at_the_smallest_width_a_long_name_is_cut_before_the_count_and_close() {
    let mut rt = design_in({
        let mut rt = Runtime::new(demo_state(), ui::view, (732.0, 700.0), Env::new(true, 1.0));
        rt.on_key = Some(ui::on_key);
        rt.frame(0.0);
        rt
    });
    let long = format!("{}.png", "a-very-long-file-name-".repeat(12));
    rt.state.edit_view(move |v| {
        for m in &mut v.messages {
            for f in &mut Arc::make_mut(m).files {
                if f.id == LAST {
                    f.name = long.clone();
                }
            }
        }
    });
    rt.invalidate();
    settle(&mut rt);
    open(&mut rt, LAST);
    let count = info(&rt, "viewer-count").expect("the count").rect;
    let close = info(&rt, "viewer-close").expect("close").rect;
    assert!(count[2] > 20.0, "{count:?}");
    assert!(count[0] + count[2] <= close[0], "{count:?} {close:?}");
}
