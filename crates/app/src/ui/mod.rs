//! The window: workspace rail, sidebar and message pane. Draws `slack-core` view data.

mod icons;
mod messages;
pub mod motion;
mod rail;
mod sidebar;
mod signin;
mod switcher;
pub mod theme;

use rune::{AppHandle, Cx, El, col, row};
use rune_kit::Kit;
use rune_kit::shell::{PaneState, SplitView};
use slack_auth::data_dir;
use slack_core::{Command, Core, Source, Status, ViewState};
use std::path::PathBuf;
use std::sync::Arc;
use theme::{TITLE_BAR_H, Theme};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Signin {
    Idle,
    Running,
    Cancelled,
    Failed(String),
}

pub struct State {
    core: Option<Core>,
    /// The last view published by `core`: rows borrow from it while the UI draws.
    view: Arc<ViewState>,
    /// `None` in headless tests: nothing wakes the UI, the test refreshes by hand.
    app: Option<AppHandle<State>>,
    sidebar: PaneState,
    signin: Signin,
}

impl State {
    /// `source` is `None` when there is no session: the sign-in screen shows.
    pub fn new(app: Option<AppHandle<State>>, source: Option<Source>, tz: chrono_tz::Tz) -> State {
        let mut s = State {
            core: None,
            view: Arc::new(ViewState::default()),
            app,
            sidebar: PaneState::new(theme::SIDEBAR_W),
            signin: Signin::Idle,
        };
        if let Some(source) = source {
            s.start_core(source, tz);
        }
        s
    }

    /// Starts `Core`, which wakes the UI through `AppHandle` (callable from any thread) after each publish.
    fn start_core(&mut self, source: Source, tz: chrono_tz::Tz) {
        let dir = match (&source, data_dir()) {
            (Source::Demo, _) => PathBuf::new(),
            (_, Ok(d)) => d,
            (_, Err(e)) => {
                self.signin = Signin::Failed(e.to_string());
                return;
            }
        };
        let app = self.app.clone();
        let core = Core::start(dir, source, tz, move || {
            if let Some(app) = &app {
                app.update(|s, tx| {
                    let before = std::mem::discriminant(&s.view.status);
                    s.refresh();
                    // Data arrives unprompted and would land at once. A change of status
                    // (loading to ready, offline, error) is a swap: let it fade through.
                    if std::mem::discriminant(&s.view.status) != before {
                        tx.animated();
                    }
                });
            }
        });
        self.view = core.view();
        self.core = Some(core);
    }

    /// Takes the latest published view from `Core`.
    pub fn refresh(&mut self) {
        if let Some(core) = &self.core {
            self.view = core.view();
        }
    }

    /// The view the UI draws.
    pub fn view_state(&self) -> &ViewState {
        &self.view
    }

    /// Asks `Core` to sync again (the "Try again" buttons).
    pub fn retry(&self) {
        if let Some(core) = &self.core {
            core.send(Command::Refresh);
        }
    }

    /// Asks `Core` to open a channel; the result arrives through the wake-up.
    pub fn open_channel(&self, id: &str) {
        if let Some(core) = &self.core {
            core.send(Command::OpenChannel(id.to_string()));
        }
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Follows the macOS appearance; Rune re-runs the view when it changes.
    let dark = cx.system_dark();
    motion::Motion::sync(cx);
    let t = Theme::new(dark);
    if s.core.is_none() || s.view.status == Status::SignedOut {
        return signin::screen(s, &t);
    }
    main_window(s, &t, dark)
}

fn main_window(s: &State, t: &Theme, dark: bool) -> El {
    let v = &s.view;
    let kit = Kit::neutral(dark);
    let split = SplitView::new(messages::pane(v, t))
        .sidebar(
            &s.sidebar,
            |s: &mut State| &mut s.sidebar,
            sidebar::view(v, t),
        )
        .titlebar(false)
        .flat_main(true)
        .background(Some(t.sidebar_bg))
        .build(&kit)
        .grow(1.0)
        .min_h(0.0);

    col()
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .child(
            row()
                .key("title-bar")
                .w_full()
                .h(TITLE_BAR_H)
                .fill(t.frame)
                .window_drag(),
        )
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(rail::view(v, t))
                .child(split),
        )
}
