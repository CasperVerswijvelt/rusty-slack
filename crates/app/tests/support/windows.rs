//! The app with its windows, wired as `main.rs` wires it (`App::headless_runtime`).

use super::{settle, settle_frames, step, wait, wait_synced};
use rune::{App, AppSpec, Env, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, WindowCommand};

/// The main window on demo data, in front and past its first sync.
pub fn launch() -> Runtime<State> {
    super::clean_demo_media();
    let app = App::new(AppSpec {
        poll: Some(ui::poll),
        on_key: Some(ui::on_key),
        ..AppSpec::without_init("Test", (1200.0, 800.0), ui::view)
    })
    .keep_running()
    .on_close_request(ui::on_close_request)
    .on_close(ui::on_close)
    .turn_scope_with_key(ui::enter_window, ui::leave_window);
    let handle = app.handle();
    let mut rt = app
        .init(move || {
            let mut s = State::demo(Some(handle), false, chrono_tz::Tz::UTC, None);
            s.record_commands();
            s
        })
        .headless_runtime((1200.0, 800.0), Env::new(true, 1.0));
    rt.window_focus(true);
    wait_synced(&mut rt);
    rt
}

/// Opens conversation `id` in its own window, and returns that one's key.
pub fn open(rt: &mut Runtime<State>, id: &str) -> String {
    rt.state
        .send(Command::Window(WindowCommand::Open(id.into())));
    opened(rt, id)
}

/// Waits for the window of conversation `id`, which something opened, and returns its key.
pub fn opened(rt: &mut Runtime<State>, id: &str) -> String {
    wait(rt, "the conversation beside it", |s| {
        let extra = s.view_state().extra.get(id);
        extra.is_some_and(|c| !c.messages.is_empty())
    });
    let key = rt.state.window_of(id).expect("its state");
    // The system brings a new window to the front.
    to_front(rt, &key);
    key
}

/// The window keyed `key` comes to the front, as when it is clicked.
pub fn to_front(rt: &mut Runtime<State>, key: &str) {
    in_window(rt, key, |w| {
        w.window_focus(true);
        settle_frames(w);
    });
    settle(rt);
}

/// Whether an extra window keyed `key` is open.
pub fn is_open(rt: &Runtime<State>, key: &str) -> bool {
    rt.shared_window_keys().contains(&key)
}

/// Runs what the windows asked of the main one.
pub fn handed(rt: &mut Runtime<State>) {
    rt.drain_headless_handle_updates();
    step(rt, 0.05);
}

pub fn in_window<R>(
    rt: &mut Runtime<State>,
    key: &str,
    f: impl FnOnce(&mut Runtime<State>) -> R,
) -> R {
    rt.with_window(key, f).expect("the second window")
}

/// What `f` reads in the turn of the window of `rt`.
pub fn read<R>(rt: &mut Runtime<State>, f: impl FnOnce(&State) -> R) -> R {
    let mut out = None;
    rt.update(|s, _| out = Some(f(s)));
    out.unwrap()
}
