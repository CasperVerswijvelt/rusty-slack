//! The window: workspace rail, sidebar and message pane. Draws `slack-core` view data.

pub mod theme;

use rune::{AppHandle, Cx, El, TextStyle, col, el, row, text};
use rune_kit::Kit;
use rune_kit::shell::{PaneState, SplitView};
use slack_auth::{
    KeychainStore, SessionStore, StoredSession, data_dir, helper_path, run_signin_helper,
};
use slack_core::{Core, Source};
use theme::{
    CHANNEL_HEADER_H, CHANNEL_TITLE_FONT, CHANNEL_TITLE_INSET, HAIRLINE, RAIL_W,
    SECTION_HEADER_GAP, SECTION_HEADER_H, SIDEBAR_FONT, SIDEBAR_MARGIN, SIDEBAR_ROW_H, SIDEBAR_W,
    TITLE_BAR_H, Theme, WORKSPACE_HEADER_H, WORKSPACE_NAME_FONT, WORKSPACE_NAME_INSET,
};

#[derive(Clone, Debug, PartialEq)]
enum Signin {
    Idle,
    Running,
    Failed(String),
}

pub struct State {
    core: Option<Core>,
    app: AppHandle<State>,
    sidebar: PaneState,
    signin: Signin,
}

impl State {
    /// `source` is `None` when there is no session: the sign-in screen shows.
    pub fn new(app: AppHandle<State>, source: Option<Source>, tz: chrono_tz::Tz) -> State {
        let mut s = State {
            core: None,
            app,
            sidebar: PaneState::new(SIDEBAR_W),
            signin: Signin::Idle,
        };
        if let Some(source) = source {
            s.start_core(source, tz);
        }
        s
    }

    /// Starts `Core`, which wakes the UI through `AppHandle` (callable from any thread) after each publish.
    fn start_core(&mut self, source: Source, tz: chrono_tz::Tz) {
        let dir = match data_dir() {
            Ok(d) => d,
            Err(e) => {
                self.signin = Signin::Failed(e.to_string());
                return;
            }
        };
        let app = self.app.clone();
        self.core = Some(Core::start(dir, source, tz, move || {
            app.update(|_, _| {});
        }));
    }

    /// Runs the helper off the UI thread, saves the sessions, then starts `Core` on the first team.
    fn sign_in(&mut self) {
        self.signin = Signin::Running;
        let app = self.app.clone();
        std::thread::spawn(move || {
            let result = run_signin_helper(&helper_path()).and_then(save_sessions);
            app.update(move |s, _| match result {
                Ok(first) => s.start_core(Source::Session(first), crate::system_tz()),
                Err(e) => s.signin = Signin::Failed(e.to_string()),
            });
        });
    }
}

/// Saves every session and returns the first. Errors never contain a token or cookie.
fn save_sessions(sessions: Vec<StoredSession>) -> slack_auth::Result<StoredSession> {
    let store = KeychainStore::new()?;
    for s in &sessions {
        store.save(s)?;
    }
    sessions
        .into_iter()
        .next()
        .ok_or(slack_auth::Error::Cancelled)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Follows the macOS appearance; Rune re-runs the view when it changes.
    let dark = cx.system_dark();
    let t = Theme::new(dark);
    match &s.core {
        Some(core) => main_window(s, &core.view(), &t, dark),
        None => signin_screen(s, &t),
    }
}

fn title_bar(t: &Theme) -> El {
    row()
        .key("title-bar")
        .w_full()
        .h(TITLE_BAR_H)
        .fill(t.frame)
        .window_drag()
}

fn rail(t: &Theme) -> El {
    col().key("rail").w(RAIL_W).h_full().fill(t.frame)
}

fn main_window(s: &State, v: &slack_core::ViewState, t: &Theme, dark: bool) -> El {
    let kit = Kit::neutral(dark);
    let sidebar = col()
        .key("sidebar")
        .w_full()
        .h_full()
        .fill(t.sidebar_bg)
        .px(SIDEBAR_MARGIN)
        .child(
            row()
                .key("workspace-header")
                .w_full()
                .h(WORKSPACE_HEADER_H)
                .center_y()
                .pl(WORKSPACE_NAME_INSET - SIDEBAR_MARGIN)
                .child(
                    text(v.workspace_name.clone())
                        .font(TextStyle::new(WORKSPACE_NAME_FONT, 700.0))
                        .color(t.sidebar_text_unread),
                ),
        )
        .children(v.sections.iter().map(|sec| {
            // Placeholder rows: T6b draws the real ones.
            col()
                .key(sec.title.clone())
                .w_full()
                .child(
                    row()
                        .w_full()
                        .h(SECTION_HEADER_H)
                        .mt(SECTION_HEADER_GAP)
                        .center_y()
                        .child(
                            text(sec.title.clone())
                                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                                .color(t.sidebar_text),
                        ),
                )
                .children(sec.rows.iter().map(|r| {
                    row()
                        .key(r.id.clone())
                        .w_full()
                        .h(SIDEBAR_ROW_H)
                        .center_y()
                        .child(
                            text(r.name.clone())
                                .font(TextStyle::new(
                                    SIDEBAR_FONT,
                                    if r.unread { 700.0 } else { 400.0 },
                                ))
                                .color(if r.unread {
                                    t.sidebar_text_unread
                                } else {
                                    t.sidebar_text
                                }),
                        )
                }))
        }));

    let pane = col()
        .key("pane")
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .child(
            row()
                .key("channel-header")
                .w_full()
                .h(CHANNEL_HEADER_H)
                .center_y()
                .pl(CHANNEL_TITLE_INSET)
                .child(
                    text(v.channel_title.clone())
                        .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
                        .color(t.text_strong),
                ),
        )
        .child(el().w_full().h(HAIRLINE).fill(t.divider));

    let split = SplitView::new(pane)
        .sidebar(&s.sidebar, |s: &mut State| &mut s.sidebar, sidebar)
        .titlebar(false)
        .flat_main(true)
        .background(Some(t.sidebar_bg))
        .build(&kit)
        .grow(1.0);

    col()
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .child(title_bar(t))
        .child(row().w_full().grow(1.0).child(rail(t)).child(split))
}

fn signin_screen(s: &State, t: &Theme) -> El {
    // Stub: T6b finishes the states.
    let button = row()
        .key("sign-in")
        .role("button")
        .px(24.0)
        .py(10.0)
        .radius(6.0)
        .fill(t.accent_blue)
        .focusable(true)
        .on_press(|s: &mut State| {
            if s.signin != Signin::Running {
                s.sign_in();
            }
        })
        .child(
            text(if s.signin == Signin::Running {
                "Signing in..."
            } else {
                "Sign in to Slack"
            })
            .font(TextStyle::new(13.0, 600.0))
            .color(t.sidebar_selected_text),
        );
    let mut c = col()
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .center()
        .gap(12.0)
        .child(button);
    if let Signin::Failed(e) = &s.signin {
        c = c.child(text(format!("Sign-in failed: {e}")).color(t.danger));
    }
    c
}
