//! How the dialog an app opens moves: what is there at opening comes with the panel, later
//! content fades through while the height eases, and the scrim of a stack stays.

use crate::support;

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::dialogs::view_data::{DialogView, Phase};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::dialog::{dialog, field, open_on, wake};
use support::{demo_state, focused_key, info, press, settle, step, type_text};

const FRAME: f64 = 1.0 / 60.0;

/// The surface's drawn height, frame by frame, until a second has passed.
fn heights(rt: &mut Runtime<State>) -> Vec<f32> {
    (0..60)
        .map(|_| {
            step(rt, FRAME);
            info(rt, "app-dialog").expect("the dialog").rect[3]
        })
        .collect()
}

/// Eased from `from`: no jump at the start, and still moving well into it.
fn eases(from: f32, all: &[f32]) {
    let to = *all.last().unwrap();
    let d = to - from;
    assert!(d.abs() > 20.0, "nothing to see: {from} to {to}");
    assert!(
        (all[0] - from).abs() < d.abs() * 0.5,
        "jumped: {from} {all:?}"
    );
    let mid = all[5];
    assert!(
        (mid - from).abs() > 1.0 && (mid - to).abs() > 1.0,
        "{all:?}"
    );
    // `MEDIUM` is 15 frames.
    assert!((all[20] - to).abs() < 0.5, "too long: {all:?}");
    let steps = all.windows(2).map(|w| (w[1] - w[0]).abs());
    assert!(steps.fold(0.0, f32::max) < d.abs() * 0.5, "{all:?}");
}

/// Publishes the dialog changed, as a wake-up does: in a commit no input caused.
fn lands(rt: &mut Runtime<State>, change: impl FnOnce(&mut DialogView)) -> f32 {
    let from = info(rt, "app-dialog").expect("the dialog").rect[3];
    let mut v = rt.state.view_state().clone();
    change(Arc::make_mut(v.dialog.as_mut().expect("a dialog")));
    rt.update(|s, tx| {
        let before = s.view_state().clone();
        s.publish_view(Arc::new(v));
        if s.dialog_moved_from(&before, tx) {
            tx.animated();
        }
    });
    from
}

fn opacity(rt: &Runtime<State>, key: &str) -> f32 {
    info(rt, key).unwrap_or_else(|| panic!("no {key}")).opacity
}

#[test]
fn content_there_at_opening_comes_with_the_panel() {
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0);
    rt.state.open_channel("dialog-message");
    let deadline = Instant::now() + Duration::from_secs(20);
    while dialog(&rt.state).is_none_or(|d| d.rows.is_empty()) {
        assert!(Instant::now() < deadline, "no dialog");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    step(&mut rt, FRAME);
    let panel = info(&rt, "app-dialog").unwrap();
    assert!(panel.opacity < 0.9, "the panel fades in: {}", panel.opacity);
    let body = format!(
        "app-dialog-content-{}-false-0",
        dialog(&rt.state).unwrap().key
    );
    assert_eq!(opacity(&rt, &body), panel.opacity, "the content waits");
}

#[test]
fn a_late_load_fades_to_the_form_as_the_height_eases() {
    let mut rt = open_on(demo_state(), "dialog-form");
    let ready = dialog(&rt.state).unwrap().clone();
    lands(&mut rt, |d| {
        d.rows.clear();
        d.phase = Phase::Loading;
    });
    settle(&mut rt);
    let from = lands(&mut rt, |d| *d = ready);
    step(&mut rt, FRAME);
    let body = format!(
        "app-dialog-content-{}-false-0",
        dialog(&rt.state).unwrap().key
    );
    assert!(opacity(&rt, &body) < 0.1, "the form popped in");
    let all = heights(&mut rt);
    eases(from, &all);
    assert_eq!(opacity(&rt, &body), 1.0);
}

#[test]
fn an_update_and_an_error_line_ease() {
    let mut rt = open_on(demo_state(), "dialog-form");
    // The caret is in the title: an update leaves it there.
    let title = field(&rt, "title");
    assert_eq!(focused_key(&rt), Some(title.clone()));
    let from = lands(&mut rt, |d| {
        d.rev += 1;
        d.rows.truncate(2);
    });
    step(&mut rt, FRAME);
    let body = format!(
        "app-dialog-content-{}-false-1",
        dialog(&rt.state).unwrap().key
    );
    assert!(opacity(&rt, &body) < 0.1, "the update popped in");
    let all = heights(&mut rt);
    eases(from, &all);
    assert_eq!(focused_key(&rt), Some(title.clone()), "focus lost");
    type_text(&mut rt, "!");
    assert!(rt.state.dialog_field("title").unwrap().0.ends_with('!'));

    let from = lands(&mut rt, |d| {
        d.phase = Phase::Failed("The app did not answer. Try again in a moment.".into());
    });
    let all = heights(&mut rt);
    eases(from, &all);
}

#[test]
fn a_push_and_back_swap_the_content_under_a_scrim_that_stays() {
    let mut rt = open_on(demo_state(), "dialog-controls");
    settle(&mut rt);
    let key = dialog(&rt.state).unwrap().key;
    let add = format!("app-dialog-{key}-buttons-dialog-second");
    rt.click(&add);
    let from = info(&rt, "app-dialog").unwrap().rect[3];
    let deadline = Instant::now() + Duration::from_secs(20);
    while dialog(&rt.state).is_some_and(|d| d.depth == 1) {
        assert!(Instant::now() < deadline, "no second dialog");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    step(&mut rt, FRAME);
    assert_eq!(opacity(&rt, "app-dialog-scrim"), 1.0);
    assert_eq!(opacity(&rt, "app-dialog"), 1.0, "the panel stays");
    let all = heights(&mut rt);
    eases(from, &all);
    wake(&mut rt, "the second", |s| {
        dialog(s).is_some_and(|d| d.app.is_some())
    });

    press(&mut rt, Key::Escape, Mods::NONE);
    wake(&mut rt, "the first", |s| {
        dialog(s).is_some_and(|d| d.depth == 1)
    });
    assert_eq!(opacity(&rt, "app-dialog-scrim"), 1.0);
}

/// Typing that grows a field and a window resize move nothing over time.
#[test]
fn typing_and_resizing_land_at_once() {
    let mut rt = open_on(demo_state(), "dialog-form");
    let rect = |rt: &Runtime<State>| info(rt, "app-dialog").expect("the dialog").rect;
    let notes = field(&rt, "notes");
    rt.update(|_, tx| tx.focus(notes, true));
    settle(&mut rt);
    let before = rect(&rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    let at_once = rect(&rt);
    assert!(at_once[3] > before[3], "the field did not grow");
    settle(&mut rt);
    assert_eq!(rect(&rt), at_once, "the panel eased behind the field");

    rt.set_viewport((900.0, 560.0), 1.0);
    step(&mut rt, FRAME);
    let at_once = rect(&rt);
    settle(&mut rt);
    assert_eq!(rect(&rt), at_once, "the panel eased behind the window");
}
