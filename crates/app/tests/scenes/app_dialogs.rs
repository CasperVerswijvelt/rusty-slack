//! Scenes for what had none: an app's dialogs, the schedule time, a plain toast and sign-in.
//! None of them settles after it opens, so the Reduce Motion check sees them arrive.

use super::support::{dialog, press, settle};
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::dialogs::view_data::Phase;
use std::time::{Duration, Instant};

/// The demo dialog `id`, as soon as its app is known.
fn app_dialog(rt: &mut Runtime<State>, id: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut asked = false;
    loop {
        rt.update(|s, tx| s.wake_refresh(tx, false));
        if !asked && rt.state.view_state().selected.is_some() {
            rt.state.open_channel(id);
            asked = true;
        }
        let ready = |d: &slack_core::dialogs::view_data::DialogView| {
            d.phase == Phase::Ready && d.app.is_some()
        };
        if dialog::dialog(&rt.state).is_some_and(ready) {
            break;
        }
        assert!(Instant::now() < deadline, "no dialog {id}");
        std::thread::sleep(Duration::from_millis(10));
    }
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

pub fn form(rt: &mut Runtime<State>) {
    app_dialog(rt, "dialog-form");
}

pub fn controls(rt: &mut Runtime<State>) {
    app_dialog(rt, "dialog-controls");
}

/// The custom time behind "Remind me" (scheduling a send is off, #70).
pub fn schedule(rt: &mut Runtime<State>) {
    super::wait(rt, "the channel", |s| s.view_state().selected.is_some());
    rt.on_key = Some(rusty_slack::ui::on_key);
    for (key, mods) in [(Key::Up, Mods::SHIFT), (Key::Text("m".into()), Mods::NONE)] {
        press(rt, key, mods);
    }
    settle(rt);
    rt.click("remind-custom");
    rt.frame(1.0 / 60.0);
}

/// A toast with nothing to undo.
pub fn toast(rt: &mut Runtime<State>) {
    super::wait(rt, "the channel", |s| s.view_state().selected.is_some());
    rt.state.edit_view(|v| {
        v.toast = Some(slack_core::Toast {
            text: "Link copied".into(),
            undo: None,
            label: "Undo".into(),
            seq: 1,
        })
    });
}

pub fn sign_in(rt: &mut Runtime<State>) {
    rt.state
        .edit_view(|v| v.status = slack_core::Status::SignedOut { by_user: false });
}
