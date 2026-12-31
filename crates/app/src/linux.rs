//! Linux desktop integration: the app id, the window icon, the notifications' identity and the
//! quit signals.

use crate::lifecycle::{QuitStep, Quits, hangup_ignored};
use crate::startup::RunMode;
use crate::ui::State;
use rune::AppHandle;
use slack_core::APP_NAME;
use std::future::poll_fn;
use std::task::Poll;
use std::time::Duration;
use tokio::signal::unix::{SignalKind, signal};

/// A quit that hangs ends here: on a display server that is gone, say. Longer than the bounded
/// waits of `ui::on_quit`.
const QUIT_DEADLINE: Duration = Duration::from_secs(20);

/// The name of `packaging/linux/rusty-slack.desktop`, which compositors look up by this id.
const DESKTOP_ID: &str = "rusty-slack";
const ICON: &[u8] = include_bytes!("../assets/icon-512.png");

/// Before the window opens.
pub fn identify(mode: RunMode) {
    rune::set_app_id(DESKTOP_ID);
    // Shown where no installed desktop entry has the app id.
    if !mode.headless
        && let Err(e) = rune::set_app_icon(ICON)
    {
        eprintln!("rusty-slack: {e}");
    }
}

/// Gives notifications the app's name, and its desktop entry, which the icon comes from.
pub fn name_notifications() {
    let identity = rune_notify::Identity::new(DESKTOP_ID, APP_NAME);
    if let Err(e) = rune_notify::register(&identity) {
        eprintln!("rusty-slack: notifications: {e}");
    }
}

/// SIGTERM, SIGINT and SIGHUP (a logout, `kill`, Ctrl+C, a closed terminal) run the quit cleanup,
/// so drafts and a recording are kept. Not for a tooling run.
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
        let mut kinds = vec![
            (SignalKind::terminate(), false),
            (SignalKind::interrupt(), false),
        ];
        // Listening would undo `nohup`.
        if !hangup_ignored(&status) {
            kinds.push((SignalKind::hangup(), true));
        }
        kinds
            .into_iter()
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
                    std::thread::spawn(move || {
                        std::thread::sleep(QUIT_DEADLINE);
                        std::process::exit(status);
                    });
                }
                QuitStep::End => std::process::exit(status),
                QuitStep::Wait => {}
            }
        }
    };
    std::thread::Builder::new()
        .name("signals".into())
        .spawn(move || runtime.block_on(wait))?;
    Ok(())
}
