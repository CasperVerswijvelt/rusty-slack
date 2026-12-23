//! Opening a demo dialog headless (`support::dialog`).

use super::settle;
use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::dialogs::view_data::{DialogView, Phase};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn runtime(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

/// As the app's wake-up does, until `done`.
pub fn wake(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        rt.update(|s, tx| s.wake_refresh(tx, false));
        if done(&rt.state) {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(rt);
}

pub fn dialog(s: &State) -> Option<&DialogView> {
    s.view_state().dialog.as_deref()
}

/// A runtime on `state` with demo dialog `id` open, its app known.
pub fn open_on(state: State, id: &str) -> Runtime<State> {
    let mut rt = runtime(state);
    wake(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    open(&mut rt, id);
    rt
}

pub fn open(rt: &mut Runtime<State>, id: &str) {
    rt.state.open_channel(id);
    wake(rt, "the dialog", |s| {
        dialog(s).is_some_and(|d| d.phase == Phase::Ready && d.app.is_some())
    });
}

/// The element key of the field or control of block `block`.
pub fn field(rt: &Runtime<State>, block: &str) -> String {
    let key = dialog(&rt.state).expect("a dialog").key;
    format!("app-dialog-{key}-{block}-{block}")
}

/// Publishes the view with its dialog changed.
pub fn publish(rt: &mut Runtime<State>, change: impl FnOnce(&mut DialogView)) {
    let mut v = rt.state.view_state().clone();
    change(Arc::make_mut(v.dialog.as_mut().expect("a dialog")));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}
