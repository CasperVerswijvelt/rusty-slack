//! The tray (menu bar) icon. The real sink exists only in a run a person started with an account,
//! or in a demo that asks for it: never in a snap, a test or under Claude Code. What it shows is `slack_core::TrayView`.

use crate::APP_ID;
use crate::lifecycle::{set_tray, tray_allowed, tray_is_live};
use crate::startup::RunMode;
use crate::tray_icon::tray_icon;
use crate::ui::State;
use rune::{AppHandle, Tray, TrayEvent, TrayItem, TraySpec};
use slack_core::{
    APP_NAME, TRAY_HOST_GRACE, TRAY_START_GRACE, TrayCommand, TrayEntry, TrayGlyph, TrayGrace,
    TrayView, tray_live,
};
use std::ffi::OsString;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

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
    /// What the menu shown offers.
    commands: Mutex<Vec<TrayCommand>>,
    grace: Arc<Mutex<TrayGrace>>,
    /// [`TRAY_HOST_GRACE`] and the platform, fields so a test can run the events.
    wait: Duration,
    macos: bool,
}

struct RealTray {
    shared: Arc<Shared>,
    live: Mutex<Option<Live>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The setters of a tray icon, so tests can watch them.
trait Parts {
    fn icon(&self, glyph: TrayGlyph);
    fn title(&self, title: String);
    fn tooltip(&self, tooltip: &str);
    fn accessibility_label(&self, label: &str);
    fn menu(&self, items: Vec<TrayItem>);
}

impl Parts for Tray {
    fn icon(&self, glyph: TrayGlyph) {
        let _ = self.set_icon(tray_icon(glyph));
    }
    fn title(&self, title: String) {
        self.set_title(title);
    }
    fn tooltip(&self, tooltip: &str) {
        self.set_tooltip(tooltip);
    }
    fn accessibility_label(&self, label: &str) {
        self.set_accessibility_label(label);
    }
    fn menu(&self, items: Vec<TrayItem>) {
        self.set_menu(items);
    }
}

/// Puts `view` on the icon: what differs from `shown`, or all of it on a new icon. `offered`
/// follows the menu. Only the menu bar has room for the count (`macos`).
fn show(
    parts: &impl Parts,
    offered: &Mutex<Vec<TrayCommand>>,
    shown: Option<&TrayView>,
    view: &TrayView,
    macos: bool,
) {
    if shown.is_none_or(|s| s.glyph != view.glyph) {
        parts.icon(view.glyph);
    }
    if macos && shown.is_none_or(|s| s.count != view.count) {
        parts.title(view.count.clone().unwrap_or_default());
    }
    if shown.is_none_or(|s| s.tooltip != view.tooltip) {
        parts.tooltip(&view.tooltip);
        parts.accessibility_label(&view.tooltip);
    }
    if shown.is_none_or(|s| s.entries != view.entries) {
        let (items, cmds) = menu(&view.entries);
        *lock(offered) = cmds;
        parts.menu(items);
    }
}

/// A command's menu id. A menu still open while the entries change sends the same id for the same
/// command.
fn menu_id(cmd: TrayCommand) -> String {
    format!("{cmd:?}")
}

/// The command behind a clicked id, if the menu still offers it.
fn picked(offered: &[TrayCommand], id: &str) -> Option<TrayCommand> {
    offered.iter().copied().find(|&c| menu_id(c) == id)
}

/// The menu for Rune, and the commands it offers (the enabled ones).
fn menu(entries: &[TrayEntry]) -> (Vec<TrayItem>, Vec<TrayCommand>) {
    let mut cmds = Vec::new();
    let mut id = |cmd, enabled: bool| {
        if enabled {
            cmds.push(cmd);
        }
        menu_id(cmd)
    };
    let items = entries
        .iter()
        .map(|e| match e {
            TrayEntry::Item {
                cmd,
                label,
                enabled,
            } => TrayItem::Action {
                id: id(*cmd, *enabled),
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
                    .map(|(cmd, label)| TrayItem::action(id(*cmd, *enabled), label.clone()))
                    .collect(),
            },
            TrayEntry::Separator => TrayItem::Separator,
        })
        .collect();
    (items, cmds)
}

/// The grace after the tray went is over: whether the window has to open now, going by the tray and
/// the window as they are at this moment. `current` is false for a timer a later event voided.
fn grace_over(s: &mut State, macos: bool, current: bool, tray: impl FnOnce() -> bool) -> bool {
    let reopen = current && s.tray_lost_window(macos, tray());
    if reopen {
        s.window_reopened();
    }
    reopen
}

/// A start in the background gave the tray its time: whether the window has to open now.
fn start_grace_over(s: &mut State, macos: bool, tray: impl FnOnce() -> bool) -> bool {
    s.tray_wait_over();
    grace_over(s, macos, true, tray)
}

/// Opens the window of a start in the background when no tray icon came.
pub(crate) fn await_tray(app: AppHandle<State>) {
    std::thread::spawn(move || {
        std::thread::sleep(TRAY_START_GRACE);
        let window = app.clone();
        app.update(move |s, _| {
            if start_grace_over(s, cfg!(target_os = "macos"), tray_is_live) {
                window.open();
            }
        });
    });
}

impl Shared {
    /// Runs on the tray's thread (the main thread on macOS): hands the work to the UI thread.
    /// A lost host returns the thread that waits out its grace.
    fn on_event(&self, event: TrayEvent) -> Option<JoinHandle<()>> {
        match event {
            TrayEvent::Activate { token } => {
                match token {
                    Some(token) => self.app.activate(token),
                    None => self.app.open(),
                }
                self.app.update(|s, _| s.window_reopened());
            }
            TrayEvent::Menu(id) => {
                let cmd = picked(&lock(&self.commands), &id);
                match cmd {
                    Some(TrayCommand::Quit) => self.app.request_quit(),
                    Some(cmd) => {
                        if cmd.shows_window() {
                            self.app.open();
                        }
                        self.app.update(move |s, tx| s.tray_command(cmd, tx));
                    }
                    None => {}
                }
            }
            TrayEvent::MenuOpened => self.app.update(|s, _| s.tray_menu_opened()),
            // The host that draws the icon came or went (Linux without a tray, Explorer).
            TrayEvent::HostChanged(shown) => {
                // Without a tray a closed window has no way back (Windows, Linux).
                let live = set_tray(|| tray_live(true, Some(shown)));
                if live {
                    lock(&self.grace).returned();
                } else {
                    return Some(self.reopen_after_grace());
                }
            }
            _ => {}
        }
        None
    }

    /// Waits off the tray's and the UI's threads, then asks again.
    fn reopen_after_grace(&self) -> JoinHandle<()> {
        let app = self.app.clone();
        let grace = self.grace.clone();
        let ticket = lock(&grace).lost();
        let (wait, macos) = (self.wait, self.macos);
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let window = app.clone();
            app.update(move |s, _| {
                let current = lock(&grace).holds(ticket);
                if grace_over(s, macos, current, tray_is_live) {
                    window.open();
                }
            });
        })
    }
}

impl RealTray {
    fn create(&self, view: &TrayView) -> Option<Live> {
        let (items, _) = menu(&view.entries);
        let spec = TraySpec::new(APP_ID, APP_NAME, tray_icon(view.glyph))
            .tooltip(&view.tooltip)
            .menu(items)
            // macOS opens the menu on a click; elsewhere a click opens the window.
            .menu_on_primary_click(cfg!(target_os = "macos"));
        let shared = self.shared.clone();
        let tray = Tray::new(spec, move |e| {
            shared.on_event(e);
        })
        .inspect_err(|e| eprintln!("rusty-slack: no tray icon: {e}"))
        .ok()?;
        // The spec holds no count or accessibility label.
        show(
            &tray,
            &self.shared.commands,
            None,
            view,
            cfg!(target_os = "macos"),
        );
        set_tray(|| tray_live(true, tray.host_shown()));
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
            set_tray(|| false);
            return;
        };
        let Some(l) = live.as_mut() else {
            *live = self.create(view);
            if live.is_none() {
                set_tray(|| false);
            }
            return;
        };
        show(
            &l.tray,
            &self.shared.commands,
            Some(&l.shown),
            view,
            cfg!(target_os = "macos"),
        );
        l.shown = view.clone();
    }
}

/// The sink for this run: real only when [`tray_allowed`] and there is a window handle to
/// deliver clicks to, otherwise a no-op.
pub fn sink_for(
    env: impl Fn(&str) -> Option<OsString>,
    mode: RunMode,
    app: Option<AppHandle<State>>,
) -> Arc<dyn TraySink> {
    match app {
        Some(app) if tray_allowed(env, mode) => Arc::new(RealTray {
            shared: Arc::new(Shared {
                app,
                commands: Mutex::default(),
                grace: Arc::default(),
                wait: TRAY_HOST_GRACE,
                macos: cfg!(target_os = "macos"),
            }),
            live: Mutex::new(None),
        }),
        _ => Arc::new(NoopTray),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_core::{DockBadge, PauseFor, PauseOption, TrayGrace, TrayInput, tray_view};
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct Fake(RefCell<Vec<String>>);

    impl Fake {
        fn note(&self, s: String) {
            self.0.borrow_mut().push(s);
        }
    }

    impl Parts for Fake {
        fn icon(&self, g: TrayGlyph) {
            self.note(format!("icon {g:?}"));
        }
        fn title(&self, t: String) {
            self.note(format!("title {t}"));
        }
        fn tooltip(&self, t: &str) {
            self.note(format!("tooltip {t}"));
        }
        fn accessibility_label(&self, t: &str) {
            self.note(format!("label {t}"));
        }
        fn menu(&self, _: Vec<TrayItem>) {
            self.note("menu".into());
        }
    }

    fn view(badge: DockBadge, snoozed: bool) -> TrayView {
        let options = [30, 60].map(|m| PauseOption {
            label: format!("{m} minutes"),
            kind: Some(PauseFor::Minutes(m)),
        });
        tray_view(&TrayInput {
            signed_in: true,
            connected: true,
            badge,
            held: false,
            snoozed,
            pause_options: &options,
        })
    }

    #[test]
    fn a_new_icon_shows_the_count_and_label_already_there() {
        let fake = Fake::default();
        let offered = Mutex::default();
        show(
            &fake,
            &offered,
            None,
            &view(DockBadge::Count(3), false),
            true,
        );
        let got = fake.0.into_inner();
        for want in [
            "icon Mentions",
            "title 3",
            "label Rusty Slack: 3 mentions, direct messages and reminders",
            "tooltip Rusty Slack: 3 mentions, direct messages and reminders",
            "menu",
        ] {
            assert!(got.iter().any(|g| g == want), "{want} in {got:?}");
        }
    }

    fn id_of(entries: &[TrayEntry], want: TrayCommand) -> String {
        let (items, _) = menu(entries);
        let at = entries
            .iter()
            .position(|e| matches!(e, TrayEntry::Item { cmd, .. } if *cmd == want))
            .unwrap();
        match &items[at] {
            TrayItem::Action { id, .. } => id.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_open_menus_ids_keep_their_meaning_when_the_entries_change() {
        let before = view(DockBadge::None, false);
        let (_, now) = menu(&view(DockBadge::None, true).entries);
        let status = id_of(&before.entries, TrayCommand::SetStatus);
        assert_eq!(picked(&now, &status), Some(TrayCommand::SetStatus));
        let quit = id_of(&before.entries, TrayCommand::Quit);
        assert_eq!(picked(&now, &quit), Some(TrayCommand::Quit));
        // Signed out: what is gone does nothing.
        let (_, out) = menu(&[TrayEntry::Item {
            cmd: TrayCommand::Quit,
            label: "Quit".into(),
            enabled: true,
        }]);
        assert_eq!(picked(&out, &status), None);
    }

    /// A closed window in a demo state, and a tray flag that lost its host.
    fn closed_without_tray() -> (State, Cell<bool>) {
        let mut s = State::demo(None, false, chrono_tz::Tz::UTC, None);
        s.window_closed();
        (s, Cell::new(false))
    }

    #[test]
    fn a_host_back_within_the_grace_leaves_the_window_closed() {
        let (mut s, tray) = closed_without_tray();
        // The read is made after the host returned, not when it went.
        let read = || tray.get();
        tray.set(true);
        assert!(!grace_over(&mut s, false, true, read));
        assert!(s.is_window_closed());
    }

    #[test]
    fn a_host_that_stays_away_reopens_the_window() {
        let (mut s, tray) = closed_without_tray();
        assert!(grace_over(&mut s, false, true, || tray.get()));
        assert!(!s.is_window_closed());
    }

    #[test]
    fn a_second_loss_gets_its_own_full_grace() {
        let (mut s, tray) = closed_without_tray();
        let mut grace = TrayGrace::default();
        let first = grace.lost();
        grace.returned();
        let second = grace.lost();
        // The first timer ends while the second loss is still within its grace.
        let current = grace.holds(first);
        assert!(!grace_over(&mut s, false, current, || tray.get()));
        assert!(s.is_window_closed());
        let current = grace.holds(second);
        assert!(grace_over(&mut s, false, current, || tray.get()));
    }

    /// The events as the tray sends them, on a headless app: no icon, no window.
    #[test]
    fn a_host_that_returned_voids_the_timer_its_loss_started() {
        let app = rune::App::new(rune::AppSpec::new(
            "tray",
            (1200.0, 800.0),
            || closed_without_tray().0,
            crate::ui::view,
        ));
        let shared = Shared {
            app: app.handle(),
            commands: Mutex::default(),
            grace: Arc::default(),
            wait: Duration::ZERO,
            macos: false,
        };
        let mut rt = app.headless_runtime((1200.0, 800.0), rune::Env::new(true, 1.0));
        let lose = || shared.on_event(TrayEvent::HostChanged(false)).unwrap();

        let first = lose();
        assert!(shared.on_event(TrayEvent::HostChanged(true)).is_none());
        // The icon goes without a new report, so only the return stops the first timer.
        set_tray(|| false);
        first.join().unwrap();
        rt.frame(0.0);
        assert!(rt.state.is_window_closed());

        lose().join().unwrap();
        rt.frame(0.1);
        assert!(!rt.state.is_window_closed());
    }

    fn started_hidden() -> State {
        let mut s = State::demo(None, false, chrono_tz::Tz::UTC, None);
        s.start_in_background();
        s
    }

    #[test]
    fn a_background_start_waits_for_the_tray() {
        let mut s = started_hidden();
        assert!(s.is_window_closed());
        assert!(!s.tray_lost_window(false, false), "a late tray host");
        assert!(!start_grace_over(&mut s, false, || true));
        assert!(s.is_window_closed());
        assert!(s.tray_lost_window(false, false), "lost from now on");

        let mut s = started_hidden();
        assert!(start_grace_over(&mut s, false, || false));
        assert!(!s.is_window_closed());
    }

    #[test]
    fn a_background_start_opens_without_a_tray_icon_or_an_account() {
        let mut s = State::new(None, None, chrono_tz::Tz::UTC);
        s.start_in_background();
        assert!(!s.is_window_closed(), "nobody signed in");
        let mut s = started_hidden();
        s.set_tray_icon_for_test(false);
        assert!(!s.is_window_closed(), "the tray is off");
    }

    #[test]
    fn a_window_the_person_already_reopened_is_left_alone() {
        let (mut s, tray) = closed_without_tray();
        s.window_reopened();
        assert!(!grace_over(&mut s, false, true, || tray.get()));
    }
}
