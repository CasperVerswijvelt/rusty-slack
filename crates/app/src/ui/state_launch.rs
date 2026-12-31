//! How the state starts: the demo, a launch and each workspace's core.

use super::*;

impl State {
    /// The demo: both demo workspaces, the main one active. `downloads` as in
    /// [`State::with_downloads`].
    pub fn demo(
        app: Option<AppHandle<State>>,
        live: bool,
        tz: chrono_tz::Tz,
        downloads: Option<PathBuf>,
    ) -> State {
        let mut s = State::new(app, None, tz);
        s.demo = true;
        s.set_devices(Box::new(super::FakeDevices::default()));
        s.set_recording_supported(cfg!(target_os = "macos"));
        s.downloads = DownloadFolder::new(downloads);
        let prefs = s.settings.prefs();
        let cores = Core::demo_workspaces(live, tz, s.downloads.clone(), prefs, s.core_wake());
        s.add_cores(cores, None, true);
        s
    }

    /// Demo only: files that count as looked at, so "Recently viewed" has rows. Not part of
    /// [`State::demo`]: the Files view of a test opens on all files.
    pub fn demo_looked_files(&mut self) {
        for id in slack_core::DEMO_LOOKED_FILES {
            self.looked_at(id);
        }
    }

    /// Puts file `id` on top of "Recently viewed". Core ignores what is no file's id.
    pub(super) fn looked_at(&mut self, id: &str) {
        let id = id.to_string();
        self.command(Command::Files(slack_core::FilesCommand::Looked { id }));
    }

    /// The signed-in start: returns at once in the loading state. One workspace per team in
    /// `sessions.json`; reading each secret (which may wait on a Keychain prompt) and the cache
    /// run on that `Core`'s thread. With no session the sign-in screen shows. The workspace of
    /// the saved `active_team` is the active one, else the first. `background`: no window yet
    /// ([`State::start_in_background`] follows).
    pub fn launch(
        app: Option<AppHandle<State>>,
        data_dir: PathBuf,
        sessions: impl SessionStore + Clone + Send + 'static,
        tz: chrono_tz::Tz,
        background: bool,
    ) -> State {
        let mut s = State::new(app, None, tz);
        // Only a real-account run gets here: a headless run is demo only (`startup::run_mode`),
        // so it never reads the saved settings.
        s.load_settings(&data_dir);
        // The record buttons stay disabled until `main` gives it the real devices.
        s.set_recording_supported(cfg!(target_os = "macos"));
        s.apply_color_scheme();
        s.downloads = DownloadFolder::new(downloads_dir());
        s.downloads.set_chosen(s.settings.download_dir.clone());
        let (downloads, mut prefs) = (s.downloads.clone(), s.settings.prefs());
        // Restored files wait until their workspace is on screen (`workspace_shown`).
        prefs.no_window = true;
        #[cfg(feature = "test-support")]
        {
            s.launched_no_window = prefs.no_window;
        }
        let cores = Core::launch_all(data_dir, sessions, tz, downloads, prefs, s.core_wake());
        let active = s.settings.active_team.clone();
        s.add_cores(cores, active.as_deref(), !background);
        s
    }

    /// Whether [`State::launch`] started its cores as having no window yet. For tests.
    #[cfg(feature = "test-support")]
    pub fn launched_no_window(&self) -> bool {
        self.launched_no_window
    }

    /// The active workspace's view as its core has it, taken or not. For tests.
    #[cfg(feature = "test-support")]
    pub fn core_view(&self) -> Option<Arc<ViewState>> {
        self.ws().map(|w| w.core.view())
    }

    /// Starts `Core`, which wakes the UI after each publish. The workspace is appended, or
    /// replaces the one of the same team, and becomes the active one.
    pub(super) fn start_core(&mut self, source: Source, tz: chrono_tz::Tz) {
        self.demo |= matches!(source, Source::Demo { .. });
        let dir = match (&source, data_dir()) {
            (Source::Demo { .. }, _) => PathBuf::new(),
            (_, Ok(d)) => d,
            (_, Err(_)) => {
                self.signin = Signin::Failed(slack_auth::SIGNIN_FAILED_TEXT.to_string());
                return;
            }
        };
        self.stop_clip();
        let prefs = self.settings.prefs();
        let downloads = self.downloads.clone();
        let core = Core::start(dir, source, tz, downloads, prefs, self.core_wake());
        let team = core.view().team_id.clone();
        self.active = self.add_or_replace_core(core, &team);
        self.sync_focus();
    }

    /// Runs `f` for the main window, with workspace `i` as the active one, then restores.
    pub(super) fn at<R>(&mut self, i: usize, f: impl FnOnce(&mut State) -> R) -> R {
        let turn = self.turn_to(WinId::MAIN);
        let before = std::mem::replace(&mut self.active, i);
        let out = f(self);
        self.active = before;
        self.turn_to(turn);
        out
    }

    /// The workspace of the window in turn: the active one for the main window.
    pub(super) fn ws(&self) -> Option<&Workspace> {
        self.workspaces.get(self.active)
    }

    /// What the rail does with the workspaces' statuses (`slack_core::rail_policy`).
    pub(super) fn rail_policy(&self) -> RailPolicy {
        let statuses: Vec<Status> = self
            .workspaces
            .iter()
            .map(|w| w.view.status.clone())
            .collect();
        rail_policy(&statuses)
    }
}

/// Where the demo saves files: the Downloads folder when a person runs it, none under Claude Code
/// or in a headless run (`--snap` and the like). Tests never reach it.
pub fn demo_downloads(mode: RunMode) -> Option<PathBuf> {
    let agent = std::env::var_os("CLAUDECODE").is_some();
    (!agent && !mode.headless).then(downloads_dir).flatten()
}

/// The user's Downloads folder.
pub(super) fn downloads_dir() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    Some(
        dirs.download_dir()
            .map_or_else(|| dirs.home_dir().join("Downloads"), PathBuf::from),
    )
}
