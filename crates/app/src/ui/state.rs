//! The UI state: its type and construction.

use super::shortcuts;
use super::state_launch::downloads_dir;
use super::workspace_menu::WhichMenu;
use super::*;

pub struct State {
    /// Every signed-in workspace, in the rail's order; only `active` is drawn.
    pub(super) workspaces: Vec<Workspace>,
    pub(super) active: usize,
    /// Stands in for the active workspace while there is none (the sign-in screen).
    pub(super) idle: WsUi,
    /// The decoder cache all workspaces share.
    pub(super) image_cache: media::SharedCache,
    /// The demo: no account behind it, so nothing is added, saved or signed out for real.
    pub(super) demo: bool,
    /// Where downloads are saved, shared with every workspace's core.
    pub(super) downloads: DownloadFolder,
    pub(super) login: super::login::Login,
    /// The rail menu that is open: the active tile's or your avatar's.
    pub(super) rail_menu: Option<WhichMenu>,
    /// The list of shortcuts, while open.
    pub(super) shortcut_list: Option<shortcuts::ShortcutsUi>,
    /// The title bar's Recent list is open.
    pub(super) recent_open: bool,
    /// Words from a hidden workspace's view, toasted in the one on screen.
    pub(super) late_toasts: Vec<String>,
    /// The team the sign-out confirm asks about.
    pub(super) confirm_sign_out: Option<String>,
    /// The question a held quit asks (`quit_confirm.rs`).
    pub(super) quit_ask: Option<super::quit_confirm::QuitAsk>,
    /// The sidebar rows held in sight (`sidebar_hold.rs`); a workspace switch drops them.
    pub(super) hold: super::sidebar_hold::Hold,
    /// The drags of the sidebar and its moved section (`arrange_drag.rs`).
    pub(super) arrange: super::arrange_drag::Arrange,
    /// The same for the DMs and Activity lists (`views/side_hold.rs`).
    pub(super) side_hold: super::views::SideHold,
    /// What "Find a DM" filters by; it clears when the list closes.
    pub(super) dm_query: TextEdit,
    /// A side list's Unreads switch as just pressed, until core's answer lands: the knob
    /// moves with the press.
    pub(super) side_flip: Option<bool>,
    /// `None` in headless tests: nothing wakes the UI, the test refreshes by hand.
    pub(super) app: Option<AppHandle<State>>,
    pub(super) sidebar: PaneState,
    /// Which sidebar rows are built (`sidebar_window.rs`).
    pub(super) sidebar_window: super::sidebar_window::SidebarWindow,
    /// The list shown over the messages (`list_over.rs`).
    pub(super) list_over: Option<super::list_over::ListOver>,
    /// The sidebar, then the thread pane: resized by the user and not saved yet.
    pub(super) pane_moved: [bool; 2],
    /// The width the card (sidebar, message pane and thread pane) laid out at: the window's, so
    /// one for every workspace.
    pub(super) card_w: f32,
    /// The window as last laid out, in view points.
    pub(super) view_size: [f32; 2],
    pub(super) signin: Signin,
    /// A helper run from the main view failed or was cancelled: a banner says so until dismissed.
    pub(super) signin_failed: bool,
    /// What that banner says.
    pub(super) signin_failed_text: &'static str,
    /// Every command sent to `Core`, when a test asked for the record.
    pub(super) sent: Option<Vec<Command>>,
    /// The `LoadMedia` keys sent, in order, when a test asked for the record (the view builds
    /// from `&State`, so these cannot go through `command`).
    pub(super) media_sent: RefCell<Option<Vec<MediaKey>>>,
    /// The channel [`State::open_channel`] asked core for last, until core shows it: a core
    /// that has not read the command yet has not counted its loads.
    pub(super) open_requested: RefCell<Option<String>>,
    /// The last view's zoom and the device pixels per view point (screen scale times zoom):
    /// what a picture drawn at some points needs decoded (`State::image_sized`).
    pub(super) px_scale: Cell<[f32; 2]>,
    /// The read-position reports (`ViewedLatest`, `ScrolledAway`), kept apart so a test of
    /// something else is not bothered by the list's own reports.
    pub(super) sent_reads: Vec<Command>,
    /// The `Typing` frames, kept apart for the same reason: every edit sends one.
    pub(super) sent_typing: Vec<Command>,
    pub(super) sent_seen: Vec<Command>,
    /// The sidebar's holds as told, kept apart: the pointer alone sends them.
    pub(super) sent_held: Vec<bool>,
    /// The `WindowFocus` values sent per workspace team, when a test asked for the record.
    pub(super) focus_sent: RefCell<Option<Vec<(String, bool)>>>,
    /// The window is the active one. Rune reports changes; until it does, it counts as focused.
    pub(super) window_focused: bool,
    /// The window is closed and the app runs on (see `background`).
    pub(super) closed: bool,
    pub(super) background: super::tray::Background,
    /// Where the app icon badge goes: a no-op until the app installs the real one.
    pub(super) badge_sink: Arc<dyn crate::badge::BadgeSink>,
    /// The badge last sent to the sink.
    pub(super) badge_shown: Option<slack_core::DockBadge>,
    /// Where the tray icon goes, whether the shell is up for it, and what it shows now.
    pub(super) tray_sink: Arc<dyn crate::tray::TraySink>,
    pub(super) tray_ready: bool,
    /// Whether the app menu's "Settings…" is enabled, as `main` installs it.
    #[cfg(target_os = "macos")]
    pub(super) app_menu_enabled: bool,
    pub(super) tray_shown: Option<slack_core::TrayView>,
    /// Draft flushes, for tests.
    #[cfg(feature = "test-support")]
    pub(super) flushes: std::cell::Cell<u32>,
    /// Quits the question made, for tests.
    #[cfg(feature = "test-support")]
    pub(super) quits: std::cell::Cell<u32>,
    /// The folder a quit removes instead of the demo's, which the tests of a process share.
    #[cfg(feature = "test-support")]
    pub demo_media: Option<std::path::PathBuf>,
    /// A hidden workspace is taking a view: it reports no read position.
    pub(super) taking_hidden: bool,
    /// Workspaces are being added and the active one is not picked yet: none is on screen.
    pub(super) placing_cores: bool,
    /// The teams told their New message pane is shown, since [`State::record_commands`].
    #[cfg(feature = "test-support")]
    pub(super) pane_shown_teams: Vec<String>,
    /// The teams told their message boxes are on screen, likewise.
    #[cfg(feature = "test-support")]
    pub(super) opened_teams: Vec<String>,
    /// [`State::launch`] told its cores no window is up yet. For tests.
    #[cfg(feature = "test-support")]
    pub(super) launched_no_window: bool,
    /// The Cmd+, Preferences, while open.
    pub(super) prefs: Option<prefs::Prefs>,
    /// The Preferences section shown last in this run.
    pub(super) prefs_last: Option<prefs::Section>,
    /// Zoom and theme: defaults until `launch` loads the file.
    pub(super) settings: Settings,
    /// Where `settings` are saved; `None` in the demo, snaps and tests.
    pub(super) settings_dir: Option<PathBuf>,
    /// The `SaveDraft` and `KeepEdit` commands sent, when a test asked for the record.
    pub(super) sent_drafts: Vec<Command>,
    /// Aa hid the formatting strip: for every composer, for the run.
    pub(super) strip_hidden: bool,
    /// What the window folds for its height, and whether Aa brought the strip back meanwhile.
    pub(super) low: Cell<slack_core::LowWindow>,
    /// The window's height in view points as last laid out: what the rail has.
    pub(super) window_h: f32,
    pub(super) low_strip_shown: bool,
    /// What the system and the settings say together, as the view last read them.
    pub(super) text_scale: Cell<f32>,
    pub(super) underline_links: Cell<bool>,
    pub(super) animations_play: Cell<bool>,
    /// What the pictures held and the window's minimum size were last set for.
    pub(super) animations_applied: Cell<bool>,
    pub(super) min_text_scale: f32,
    /// Where `Core`'s notifications go: a no-op until the app installs the real one.
    pub(super) notifier: Arc<dyn Notifier>,
    pub(super) sound_player: Arc<dyn crate::sound::SoundPlayer>,
    /// The window title last set.
    pub(super) window_title: String,
    /// The time zone Remind me times are made in.
    pub(super) tz: chrono_tz::Tz,
    /// Today in `tz`, as chips word their days: it moves at local midnight (`day_jump.rs`).
    pub(super) today: chrono::NaiveDate,
    /// The one clip that plays, whichever workspace it is in (`clip_player.rs`).
    pub(super) clips: super::clip_player::Clips,
    /// Recordings being made or waiting to be sent (`recorder.rs`).
    pub(super) recordings: super::recorder::Recordings,
    /// The primary pointer cannot hover, as the last build of the window saw.
    pub(super) hoverless: std::cell::Cell<bool>,
    /// The system's appearance as last drawn, for `/darkmode`.
    pub(super) system_dark: std::cell::Cell<bool>,
    /// A screen reader listens, as the last build of the window saw.
    pub(super) reader_on: std::cell::Cell<bool>,
    /// Draws as if a screen reader listened. Tests set it.
    pub reader_listening: bool,
    /// What gets the focus back when a dialog closes (`dialog_focus.rs`).
    pub(super) opener: super::dialog_focus::Opener,
    /// The pointer and the focus on the toast.
    pub(super) toast_hold: super::toast::Hold,
    /// Some element has the real keyboard focus (`message_focus.rs`).
    pub(super) real_focus: bool,
    /// The real focus is inside the focused message's row.
    pub(super) focus_in_row: bool,
    /// The daily release check: `None` in the demo, tests and with the check off.
    pub(super) updates: Option<UpdateChecker>,
    /// Demo only: draws as if Increase Contrast were on (snaps).
    pub(super) force_contrast: bool,
    /// A right-click on a message's text selects the word there: macOS only. Tests set it.
    pub right_click_picks_word: bool,
    /// The screen area the window minimum was last set for (None inside: unknown); None until the first sync.
    pub(super) min_screen: Option<Option<(f32, f32)>>,
    /// The window's place goes into the settings: the real app only.
    pub(super) keeps_window: bool,
    /// The window opened at a saved place and is not yet checked against its screen.
    pub(super) fit_window: bool,
    /// The place as last written.
    pub(super) saved_window: Option<slack_core::SavedWindow>,
    /// The picture "Copy image" is loading; a newer copy replaces it.
    pub(super) copying: Option<super::copy_image::Copying>,
}

impl Deref for State {
    type Target = WsUi;
    fn deref(&self) -> &WsUi {
        self.workspaces
            .get(self.active)
            .map_or(&self.idle, |w| &w.ui)
    }
}

impl DerefMut for State {
    fn deref_mut(&mut self) -> &mut WsUi {
        match self.workspaces.get_mut(self.active) {
            Some(w) => &mut w.ui,
            None => &mut self.idle,
        }
    }
}

impl State {
    /// `source` is `None` when there is no session: the sign-in screen shows.
    pub fn new(app: Option<AppHandle<State>>, source: Option<Source>, tz: chrono_tz::Tz) -> State {
        State::with_downloads(app, source, tz, None)
    }

    /// As [`State::new`]; `downloads` is where the demo saves files (`None`: Download is
    /// disabled). A session uses the user's Downloads folder.
    pub fn with_downloads(
        app: Option<AppHandle<State>>,
        source: Option<Source>,
        tz: chrono_tz::Tz,
        downloads: Option<PathBuf>,
    ) -> State {
        let image_cache = media::SharedCache::default();
        let mut s = State {
            workspaces: Vec::new(),
            active: 0,
            idle: WsUi::new(image_cache.clone()),
            image_cache,
            demo: false,
            downloads: DownloadFolder::new(match &source {
                Some(Source::Demo { .. }) | None => downloads,
                Some(_) => downloads_dir(),
            }),
            login: Default::default(),
            rail_menu: None,
            shortcut_list: None,
            recent_open: false,
            late_toasts: Vec::new(),
            confirm_sign_out: None,
            quit_ask: None,
            hold: Default::default(),
            arrange: Default::default(),
            side_hold: Default::default(),
            dm_query: super::search::single_line(),
            side_flip: None,
            app,
            // Dragging stops at the minimum: a sidebar dragged shut had no way back.
            card_w: 0.0,
            view_size: [0.0; 2],
            pane_moved: [false; 2],
            sidebar_window: Default::default(),
            list_over: None,
            sidebar: PaneState::new(theme::SIDEBAR_W)
                .range(theme::SIDEBAR_MIN_W, theme::SIDEBAR_MAX_W)
                .auto_collapse(false),
            signin: Signin::Idle,
            signin_failed: false,
            signin_failed_text: slack_auth::SIGNIN_FAILED_TEXT,
            sent: None,
            media_sent: RefCell::new(None),
            open_requested: RefCell::new(None),
            px_scale: Cell::new([1.0, 1.0]),
            sent_reads: Vec::new(),
            sent_typing: Vec::new(),
            sent_seen: Vec::new(),
            sent_held: Vec::new(),
            focus_sent: RefCell::new(None),
            window_focused: true,
            closed: false,
            background: Default::default(),
            badge_sink: Arc::new(crate::badge::NoopBadge),
            badge_shown: None,
            tray_sink: Arc::new(crate::tray::NoopTray),
            tray_ready: false,
            #[cfg(target_os = "macos")]
            app_menu_enabled: true,
            tray_shown: None,
            #[cfg(feature = "test-support")]
            flushes: std::cell::Cell::new(0),
            #[cfg(feature = "test-support")]
            quits: Default::default(),
            #[cfg(feature = "test-support")]
            demo_media: None,
            taking_hidden: false,
            placing_cores: false,
            #[cfg(feature = "test-support")]
            pane_shown_teams: Vec::new(),
            #[cfg(feature = "test-support")]
            opened_teams: Vec::new(),
            #[cfg(feature = "test-support")]
            launched_no_window: false,
            prefs: None,
            prefs_last: None,
            settings: Settings::default(),
            settings_dir: None,
            sent_drafts: Vec::new(),
            strip_hidden: false,
            window_h: 0.0,
            low: Cell::default(),
            low_strip_shown: false,
            text_scale: Cell::new(1.0),
            underline_links: Cell::new(false),
            animations_play: Cell::new(true),
            animations_applied: Cell::new(true),
            min_text_scale: 1.0,
            notifier: Arc::new(NoopNotifier),
            sound_player: Arc::new(crate::sound::SilentPlayer),
            window_title: String::new(),
            tz,
            today: slack_core::today_in(tz),
            clips: Default::default(),
            recordings: Default::default(),
            hoverless: Default::default(),
            system_dark: Default::default(),
            reader_on: Default::default(),
            reader_listening: false,
            opener: Default::default(),
            toast_hold: Default::default(),
            real_focus: false,
            focus_in_row: false,
            updates: None,
            force_contrast: false,
            right_click_picks_word: cfg!(target_os = "macos"),
            min_screen: None,
            keeps_window: false,
            fit_window: false,
            saved_window: None,
            copying: None,
        };
        if let Some(source) = source {
            s.start_core(source, tz);
        }
        s
    }
}
