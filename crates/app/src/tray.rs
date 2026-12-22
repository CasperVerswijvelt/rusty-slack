//! The tray (menu bar) icon. The real sink exists only in a run a person started with an account:
//! never in the demo, a snap, a test or under Claude Code. What it shows is `slack_core::TrayView`.

use crate::APP_ID;
use crate::lifecycle::{real_shell_allowed, set_tray};
use crate::startup::RunMode;
use crate::tray_icon::tray_icon;
use crate::ui::State;
use rune::{AppHandle, Tray, TrayEvent, TrayItem, TraySpec};
use slack_core::{APP_NAME, TrayCommand, TrayEntry, TrayView, tray_live};
use std::ffi::OsString;
use std::sync::{Arc, Mutex, PoisonError};

/// Where the tray goes. Called on the UI thread, only when what it shows changed; `None` takes
/// the icon away.
pub trait TraySink: Send + Sync {
    fn apply(&self, view: Option<&TrayView>);
}

/// Shows nothing.
pub struct NoopTray;

impl TraySink for NoopTray {
    fn apply(&self, _: Option<&TrayView>) {}
}

/// Keeps what was applied, for tests. Clones share the record.
#[cfg(feature = "test-support")]
#[derive(Clone, Default)]
pub struct RecordingTray(Arc<Mutex<Vec<Option<TrayView>>>>);

#[cfg(feature = "test-support")]
impl RecordingTray {
    pub fn history(&self) -> Vec<Option<TrayView>> {
        self.0.lock().unwrap().clone()
    }
}

#[cfg(feature = "test-support")]
impl TraySink for RecordingTray {
    fn apply(&self, view: Option<&TrayView>) {
        self.0.lock().unwrap().push(view.cloned());
    }
}

/// A tray icon that exists, and what it shows.
struct Live {
    tray: Tray,
    shown: TrayView,
}

/// What the tray's event callback needs.
struct Shared {
    app: AppHandle<State>,
    /// The command behind each menu id of the menu shown (the id is the index).
    commands: Mutex<Vec<TrayCommand>>,
}

struct RealTray {
    shared: Arc<Shared>,
    live: Mutex<Option<Live>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The menu for Rune, and the command of each id in it.
fn menu(entries: &[TrayEntry]) -> (Vec<TrayItem>, Vec<TrayCommand>) {
    let mut cmds = Vec::new();
    let mut id = |cmd| {
        cmds.push(cmd);
        (cmds.len() - 1).to_string()
    };
    let items = entries
        .iter()
        .map(|e| match e {
            TrayEntry::Item {
                cmd,
                label,
                enabled,
            } => TrayItem::Action {
                id: id(*cmd),
                label: label.clone(),
                enabled: *enabled,
            },
            TrayEntry::Submenu {
                label,
                enabled,
                items,
            } => TrayItem::Submenu {
                label: label.clone(),
                enabled: *enabled,
                items: items
                    .iter()
                    .map(|(cmd, label)| TrayItem::action(id(*cmd), label.clone()))
                    .collect(),
            },
            TrayEntry::Separator => TrayItem::Separator,
        })
        .collect();
    (items, cmds)
}

impl Shared {
    /// Runs on the tray's thread (the main thread on macOS): hands the work to the UI thread.
    fn on_event(&self, event: TrayEvent) {
        match event {
            TrayEvent::Activate { token } => {
                match token {
                    Some(token) => self.app.activate(token),
                    None => self.app.open(),
                }
                self.app.update(|s, _| s.window_reopened());
            }
            TrayEvent::Menu(id) => {
                let cmd = id
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| lock(&self.commands).get(i).copied());
                match cmd {
                    Some(TrayCommand::Quit) => self.app.quit(),
                    Some(cmd) => {
                        if cmd.shows_window() {
                            self.app.open();
                        }
                        self.app.update(move |s, tx| s.tray_command(cmd, tx));
                    }
                    None => {}
                }
            }
            // The host that draws the icon came or went (Linux without a tray, Explorer).
            TrayEvent::HostChanged(shown) => set_tray(tray_live(true, Some(shown))),
            _ => {}
        }
    }
}

impl RealTray {
    fn create(&self, view: &TrayView) -> Option<Live> {
        let (items, cmds) = menu(&view.entries);
        *lock(&self.shared.commands) = cmds;
        let spec = TraySpec::new(APP_ID, APP_NAME, tray_icon(view.glyph))
            .tooltip(&view.tooltip)
            .menu(items)
            // macOS opens the menu on a click; elsewhere a click opens the window.
            .menu_on_primary_click(cfg!(target_os = "macos"));
        let shared = self.shared.clone();
        let tray = Tray::new(spec, move |e| shared.on_event(e))
            .inspect_err(|e| eprintln!("rusty-slack: no tray icon: {e}"))
            .ok()?;
        set_tray(tray_live(true, tray.host_shown()));
        Some(Live {
            tray,
            shown: view.clone(),
        })
    }
}

impl TraySink for RealTray {
    fn apply(&self, view: Option<&TrayView>) {
        let mut live = lock(&self.live);
        let Some(view) = view else {
            // Dropping the `Tray` takes the icon away.
            *live = None;
            set_tray(false);
            return;
        };
        let Some(l) = live.as_mut() else {
            *live = self.create(view);
            if live.is_none() {
                set_tray(false);
            }
            return;
        };
        let shown = &l.shown;
        if view.glyph != shown.glyph {
            let _ = l.tray.set_icon(tray_icon(view.glyph));
        }
        if cfg!(target_os = "macos") && view.count != shown.count {
            l.tray.set_title(view.count.clone().unwrap_or_default());
        }
        if view.tooltip != shown.tooltip {
            l.tray.set_tooltip(&view.tooltip);
            l.tray.set_accessibility_label(&view.tooltip);
        }
        if view.entries != shown.entries {
            let (items, cmds) = menu(&view.entries);
            *lock(&self.shared.commands) = cmds;
            l.tray.set_menu(items);
        }
        l.shown = view.clone();
    }
}

/// The sink for this run: real only when [`real_shell_allowed`] and there is a window handle to
/// deliver clicks to, otherwise a no-op.
pub fn sink_for(
    env: impl Fn(&str) -> Option<OsString>,
    mode: RunMode,
    app: Option<AppHandle<State>>,
) -> Arc<dyn TraySink> {
    match app {
        Some(app) if real_shell_allowed(env, mode) => Arc::new(RealTray {
            shared: Arc::new(Shared {
                app,
                commands: Mutex::default(),
            }),
            live: Mutex::new(None),
        }),
        _ => Arc::new(NoopTray),
    }
}
