//! The app with its windows, wired as `main.rs` wires it (`App::headless_runtime`).

use super::{click, info, primary, settle, settle_frames, step, wait, wait_synced};
use rune::{App, AppSpec, CloseResponse, Env, Mods, PhysicalInput, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, WindowCommand};

/// The main window on demo data, in front and past its first sync.
pub fn launch() -> Runtime<State> {
    launch_with(&[], true)
}

/// [`launch`], with `fonts` and in the dark theme when `dark`.
pub fn launch_with(fonts: &'static [&'static [u8]], dark: bool) -> Runtime<State> {
    super::clean_demo_media();
    let app = App::new(AppSpec {
        poll: Some(ui::poll),
        on_key: Some(ui::on_key),
        fonts,
        ..AppSpec::without_init("Test", (1200.0, 800.0), ui::view)
    })
    .keep_running()
    .on_close_request(ui::on_close_request)
    .on_close(ui::on_close)
    .on_quit_request_with_reason(ui::on_quit_request)
    .on_reopen(ui::on_reopen)
    .turn_scope_with_key(ui::enter_window, ui::leave_window);
    let handle = app.handle();
    let mut rt = app
        .init(move || {
            let mut s = State::demo(Some(handle), false, chrono_tz::Tz::UTC, None);
            s.record_commands();
            s
        })
        .headless_runtime((1200.0, 800.0), Env::new(dark, 1.0));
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
    // What opens it is a wake while the main window is closed.
    rt.update(|s, tx| s.wake_refresh(tx, false));
    rt.drain_headless_handle_updates();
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

/// Clicks `key` with Cmd held, Ctrl off macOS.
pub fn modifier_click(rt: &mut Runtime<State>, key: &str) {
    rt.physical_input(PhysicalInput::Modifiers(primary()));
    click(rt, key);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
}

/// Clicks `key`, a thing in the messages above what is on screen.
pub fn click_above(w: &mut Runtime<State>, key: &str) {
    for _ in 0..100 {
        if info(w, key).is_some_and(|i| i.rect[1] >= 200.0) {
            break;
        }
        w.wheel(400.0, 300.0, 100.0);
        settle_frames(w);
    }
    click(w, key);
}

/// Closes the main window with the hooks by hand: headless, one that closed for real opens nothing
/// more.
pub fn close_main(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        assert_eq!(ui::on_close_request(s, tx), CloseResponse::Close);
        ui::on_close(s, tx);
    });
    settle(rt);
    assert!(rt.state.is_window_closed() && !rt.quitted());
}

/// Nothing the demo's core answers from here on is seen.
pub fn hold_core(rt: &mut Runtime<State>) {
    rt.state.core_held = true;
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
