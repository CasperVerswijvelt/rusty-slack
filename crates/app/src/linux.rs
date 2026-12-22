//! Linux desktop integration: the app id and window icon, one running instance, the tray icon.

use crate::startup::RunMode;
use crate::ui::State;
use rune::{AppHandle, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use slack_core::APP_NAME;

/// The name of `packaging/linux/rusty-slack.desktop`, which compositors look up by this id.
const DESKTOP_ID: &str = "rusty-slack";
const ICON: &[u8] = include_bytes!("../assets/icon-512.png");
/// The tray icon's sizes in px: a panel at 100% and at 200% scale.
const TRAY_SIZES: [u32; 2] = [32, 64];

/// Before the window opens. False: the app already runs, and its window was brought forward.
pub fn start(mode: RunMode) -> bool {
    rune::set_app_id(DESKTOP_ID);
    if mode.headless {
        return true;
    }
    // Shown where no installed desktop entry has the app id.
    if let Err(e) = rune::set_app_icon(ICON) {
        eprintln!("rusty-slack: {e}");
    }
    // Closed to the tray the app has no window, so starting it again must reach that process.
    // A demo runs beside the real account.
    let first = mode.demo || rune::single_instance(crate::APP_ID);
    if !first {
        eprintln!("rusty-slack: already running; its window was brought forward");
    }
    first
}

/// Shows the window, with the compositor's leave to take the focus when there is a `token`.
pub fn open_window(app: &AppHandle<State>, token: Option<String>) {
    // An empty token opens without one.
    app.activate(token.unwrap_or_default());
}

/// The tray icon: a click opens the window, its menu opens or quits.
pub fn tray(app: AppHandle<State>) -> Option<Tray> {
    let build = || {
        let icon = TrayIcon::from_png_resized(ICON, TRAY_SIZES[0])?
            .with_representation(TrayIcon::from_png_resized(ICON, TRAY_SIZES[1])?);
        let item = |id: &str, label: &str| TrayItem::action(id, label);
        let spec = TraySpec::new(DESKTOP_ID, APP_NAME, icon)
            .tooltip(APP_NAME)
            .menu(vec![
                item("open", "Open Rusty Slack"),
                TrayItem::Separator,
                item("quit", "Quit"),
            ]);
        Tray::new(spec, move |event| match event {
            TrayEvent::Activate { token } => open_window(&app, token),
            TrayEvent::Menu(id) if id == "open" => app.open(),
            TrayEvent::Menu(id) if id == "quit" => app.quit(),
            _ => {}
        })
    };
    build()
        .inspect_err(|e| eprintln!("rusty-slack: no tray icon: {e}"))
        .ok()
}
