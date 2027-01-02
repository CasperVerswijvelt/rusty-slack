//! Linux desktop integration: the app id, the notifications' identity and the quit signals.

use crate::lifecycle::{QuitStep, Quits, signal_ignored};
use crate::ui::State;
use crate::ui::motion::Motion;
use rune::AppHandle;
use slack_core::APP_NAME;
use std::future::poll_fn;
use std::task::Poll;
use tokio::signal::unix::{SignalKind, signal};

/// The name of `packaging/linux/rusty-slack.desktop`, which compositors look up by this id.
const DESKTOP_ID: &str = "rusty-slack";

/// Before the window opens.
pub fn identify() {
    rune::set_app_id(DESKTOP_ID);
}

/// Gives notifications the app's name, and its desktop entry, which the icon comes from.
pub fn name_notifications() {
    let identity = rune_notify::Identity::new(DESKTOP_ID, APP_NAME);
    if let Err(e) = rune_notify::register(&identity) {
        eprintln!("rusty-slack: notifications: {e}");
    }
}

/// SIGTERM, SIGINT and SIGHUP (a logout, `kill`, Ctrl+C, a closed terminal) run the quit cleanup,
/// so drafts and a recording are kept. An ignored SIGINT or SIGHUP stays ignored. Not for a
/// tooling run.
pub fn quit_on_signals(app: AppHandle<State>) {
    if let Err(e) = listen(app) {
        eprintln!("rusty-slack: quit signals: {e}");
    }
}

fn listen(app: AppHandle<State>) -> std::io::Result<()> {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()?;
    // Registered before this returns, on the runtime that will read them.
    let mut streams = {
        let _inside = runtime.enter();
        let kinds = [
            (SignalKind::terminate(), false),
            (SignalKind::interrupt(), false),
            (SignalKind::hangup(), true),
        ];
        // Listening would undo `nohup`, or a shell's `&`.
        kinds
            .into_iter()
            .filter(|(kind, _)| {
                *kind == SignalKind::terminate() || !signal_ignored(&status, kind.as_raw_value())
            })
            .map(|(kind, hangup)| Ok((signal(kind)?, kind, hangup)))
            .collect::<std::io::Result<Vec<_>>>()?
    };
    let wait = async move {
        let mut quits = Quits::default();
        loop {
            let (number, hangup) = poll_fn(|cx| {
                for (stream, kind, hangup) in &mut streams {
                    if stream.poll_recv(cx).is_ready() {
                        return Poll::Ready((kind.as_raw_value(), *hangup));
                    }
                }
                Poll::Pending
            })
            .await;
            // As a shell reports a process the signal killed.
            let status = 128 + number;
            match quits.signal(hangup) {
                QuitStep::Quit => {
                    app.quit();
                    // Says which step hangs. Its message panics its thread when the terminal is
                    // gone, so ours, a little later, ends the process without a word.
                    rune::exit_deadline(Motion::QUIT_DEADLINE);
                    std::thread::spawn(move || {
                        std::thread::sleep(Motion::QUIT_DEADLINE + Motion::QUIT_DEADLINE_GRACE);
                        end_now(status);
                    });
                }
                QuitStep::End => end_now(status),
                QuitStep::Wait => {}
            }
        }
    };
    std::thread::Builder::new()
        .name("signals".into())
        .spawn(move || runtime.block_on(wait))?;
    Ok(())
}

/// Ends the process here: no `atexit` handlers, which can hang with the UI and GPU threads alive.
fn end_now(status: i32) -> ! {
    // SAFETY: `_exit` runs nothing of this process's and does not return.
    unsafe { libc::_exit(status) }
}
