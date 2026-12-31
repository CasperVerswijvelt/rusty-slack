//! The windows of the app, and whose turn it is. Rune runs one window at a time ([`enter_window`]):
//! for that turn an extra window's state stands where the main window's does, as `Model::enter`
//! does in core. So `self.view`, `self.open`, `self.menu` and `self.frame` are always those of the
//! window in turn, and only what keeps a [`Pane`] over turns has to name its window.
//! The whole picture: `docs/windows.md`.

use super::*;
use rune_kit::shell::PaneState;
use slack_core::{Win, WindowCommand, composer_key};

/// One of the app's windows. The numbers are never used again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WinId(u32);

impl WinId {
    pub const MAIN: WinId = WinId(0);
    /// The first extra window.
    pub(super) const FIRST: WinId = WinId(1);
    const KEY: &str = "conversation-";

    /// The key Rune knows an extra window by (`SharedWindowSpec::new`).
    pub fn key(self) -> String {
        format!("{}{}", WinId::KEY, self.0)
    }

    pub(super) fn of_key(key: &str) -> Option<WinId> {
        key.strip_prefix(WinId::KEY)?.parse().ok().map(WinId)
    }
}

/// What a window measures and holds, whichever workspace it shows.
pub(super) struct Frame {
    pub(super) sidebar: PaneState,
    /// The sidebar, then the thread pane: resized by the user and not saved yet.
    pub(super) pane_moved: [bool; 2],
    /// The width the card (sidebar, message pane and thread pane) laid out at.
    pub(super) card_w: f32,
    /// The window as last laid out, in view points.
    pub(super) view_size: [f32; 2],
    /// Its height in view points as last laid out: what the rail has.
    pub(super) window_h: f32,
    /// What the window folds for its height, and whether Aa brought the strip back meanwhile.
    pub(super) low: Cell<slack_core::LowWindow>,
    pub(super) low_strip_shown: bool,
    /// The last view's zoom and the device pixels per view point (screen scale times zoom):
    /// what a picture drawn at some points needs decoded (`State::image_sized`).
    pub(super) px_scale: Cell<[f32; 2]>,
    /// The primary pointer cannot hover, as the last build of the window saw.
    pub(super) hoverless: Cell<bool>,
    /// The window is the active one, as Rune reports it. Until it does the main window counts as
    /// focused.
    pub(super) focused: bool,
    /// Some element has the real keyboard focus (`message_focus.rs`).
    pub(super) real_focus: bool,
    /// The real focus is inside the focused message's row.
    pub(super) focus_in_row: bool,
    /// What gets the focus back when a dialog closes (`dialog_focus.rs`).
    pub(super) opener: super::dialog_focus::Opener,
    /// The pointer and the focus on the toast.
    pub(super) toast_hold: super::toast::Hold,
    pub(super) toast_said: std::cell::Cell<super::toast::Said>,
    /// The title last set.
    pub(super) title: String,
    /// The zoom and the screen area (None inside: unknown) the minimum size was last set for;
    /// None until the first time.
    pub(super) min_zoom: Option<f32>,
    pub(super) min_screen: Option<Option<(f32, f32)>>,
    pub(super) undersized: slack_core::Undersized,
    /// The video recordings whose cards are on screen here (`recorder.rs`).
    pub(super) posters: Vec<String>,
    /// How this window last drew the clip that plays in it (`clip_player.rs`).
    pub(super) clip: super::clip_player::Shown,
    /// The bar of that clip while its message is away.
    pub(super) bar: super::clip_player::BarState,
}

impl Frame {
    pub(super) fn main() -> Frame {
        Frame {
            // Dragging stops at the minimum: a sidebar dragged shut had no way back.
            sidebar: PaneState::new(theme::SIDEBAR_W)
                .range(theme::SIDEBAR_MIN_W, theme::SIDEBAR_MAX_W)
                .auto_collapse(false),
            pane_moved: [false; 2],
            card_w: 0.0,
            view_size: [0.0; 2],
            window_h: 0.0,
            low: Cell::default(),
            low_strip_shown: false,
            px_scale: Cell::new([1.0, 1.0]),
            hoverless: Cell::default(),
            focused: true,
            real_focus: false,
            focus_in_row: false,
            opener: Default::default(),
            toast_hold: Default::default(),
            toast_said: Default::default(),
            title: String::new(),
            min_zoom: None,
            min_screen: None,
            undersized: Default::default(),
            posters: Vec::new(),
            clip: Default::default(),
            bar: Default::default(),
        }
    }

    /// An extra window's: no sidebar, and not in front until it is told so.
    pub(super) fn extra() -> Frame {
        let main = Frame::main();
        Frame {
            sidebar: main.sidebar.collapsed(),
            focused: false,
            ..main
        }
    }
}

/// `App::turn_scope_with_key`: the window keyed `key` has its turn.
pub fn enter_window(s: &mut State, key: Option<&str>) {
    s.turn_to(key.and_then(WinId::of_key).unwrap_or(WinId::MAIN));
}

/// The turn is over. Between turns the main window's state is in place.
pub fn leave_window(s: &mut State, _: Option<&str>) {
    s.turn_to(WinId::MAIN);
}

impl WsUi {
    /// Trades the window in place for `others[i]`, with the focus of the composers they share.
    fn swap_window(&mut self, i: usize) {
        for (id, c) in &mut self.composers {
            if std::mem::take(&mut c.focused) {
                self.win.focused_boxes.push(id.clone());
            }
        }
        std::mem::swap(&mut self.win, &mut self.others[i]);
        for id in std::mem::take(&mut self.win.focused_boxes) {
            if let Some(c) = self.composers.get_mut(&id) {
                c.focused = true;
            }
        }
    }
}

impl State {
    /// The main window has its turn.
    pub(super) fn in_main(&self) -> bool {
        self.turn.is_none()
    }

    /// The window in turn.
    pub(super) fn win_id(&self) -> WinId {
        self.turn.map_or(WinId::MAIN, |(win, _)| win)
    }

    /// The workspace the main window shows.
    pub(super) fn main_active(&self) -> usize {
        self.turn.map_or(self.active, |(_, active)| active)
    }

    /// Runs `f` in the turn of window `id`.
    pub(super) fn in_turn_of<R>(&mut self, id: WinId, f: impl FnOnce(&mut State) -> R) -> R {
        let turn = self.turn_to(id);
        let out = f(self);
        self.turn_to(turn);
        out
    }

    /// Every extra window there is, in turn or not, with the index of its workspace.
    pub(super) fn extras(&self) -> impl Iterator<Item = (usize, &WinUi)> {
        let all = self.workspaces.iter().enumerate();
        all.flat_map(|(i, w)| {
            w.ui.others
                .iter()
                .chain([&w.ui.win])
                .map(move |w| (i, &**w))
        })
        .filter(|(_, w)| w.id != WinId::MAIN)
    }

    /// Another window than the one in turn shows composer `id`, whose text they share. So does
    /// the main one's Threads view, whose reply line shows the draft of a listed thread.
    pub(super) fn composer_beside(&self, id: &str) -> bool {
        let here = self.win_id();
        let shows = |win| {
            [Slot::Channel, Slot::Thread].into_iter().any(|slot| {
                let pane = self.pane_info(Pane { win, slot });
                pane.is_some_and(|p| p.id == id)
            })
        };
        let listed = || {
            let view = self.win_ui(WinId::MAIN).view.view.as_ref();
            let mut items = view.and_then(|d| d.threads()).into_iter();
            items.any(|l| {
                let mut ids = l.items.iter();
                ids.any(|i| composer_key(&i.channel, Some(&i.thread_ts)) == id)
            })
        };
        let extras = self.extras().map(|(_, w)| w.id);
        (extras.chain([WinId::MAIN])).any(|win| win != here && shows(win))
            || (here != WinId::MAIN && listed())
    }

    pub(super) fn has_window(&self, id: WinId) -> bool {
        id == WinId::MAIN || self.extras().any(|(_, w)| w.id == id)
    }

    /// Gives window `to` its turn and says whose it was. A window that is gone shows nothing.
    pub(super) fn turn_to(&mut self, to: WinId) -> WinId {
        let was = self.turn.map_or(WinId::MAIN, |(win, _)| win);
        if to == was {
            return was;
        }
        if let Some((_, active)) = self.turn.take() {
            let ws = self.workspaces.get_mut(self.active);
            let ui = ws.map_or(&mut self.idle, |w| &mut w.ui);
            std::mem::swap(&mut self.frame, &mut ui.win.frame);
            if let Some(main) = ui.others.iter().position(|w| w.id == WinId::MAIN) {
                ui.swap_window(main);
            }
            self.active = active;
        }
        if to != WinId::MAIN {
            self.turn = Some((to, self.active));
            let at = self.workspaces.iter().enumerate().find_map(|(ws, w)| {
                let i = w.ui.others.iter().position(|w| w.id == to)?;
                Some((ws, i))
            });
            self.active = at.map_or(usize::MAX, |(ws, _)| ws);
            let ui = match at {
                Some((ws, i)) => {
                    let ui = &mut self.workspaces[ws].ui;
                    ui.swap_window(i);
                    ui
                }
                // Its size and focus are not the main window's.
                None => &mut self.idle,
            };
            std::mem::swap(&mut self.frame, &mut ui.win.frame);
        }
        was
    }

    /// A conversation window of this workspace is in front: what was just asked was asked there.
    pub(super) fn asked_beside(&self) -> bool {
        self.in_main() && self.others.iter().any(|w| Some(w.id) == self.front)
    }

    /// Core opened something only the main window has, asked for in another: it comes forward.
    pub(super) fn come_forward(&self) {
        if self.asked_beside() {
            self.hand_to_main(|_, _| {});
        }
    }

    /// The window the news of the active workspace goes to: the one in front, else the main one
    /// while it shows the workspace (`main`), else any open one. Ask in the main window's turn.
    pub(super) fn news_window(&self, main: bool) -> WinId {
        let front = self.others.iter().find(|w| Some(w.id) == self.front);
        let any = || self.others.iter().find(|w| w.native.is_open());
        match front.or_else(|| any().filter(|_| !main || self.closed)) {
            Some(w) => w.id,
            None => WinId::MAIN,
        }
    }

    /// Has a screen reader say `text` from window `win`. Another than the one in turn says it at
    /// its next poll.
    pub(super) fn say_in(&mut self, win: WinId, text: String, tx: &mut Tx) {
        if win == self.win_id() {
            tx.announce(text, rune::LiveRegion::Polite);
        } else {
            self.win_ui_mut(win).says.push(text);
        }
    }

    /// The window in turn, as core names it.
    pub(super) fn core_win(&self) -> Win {
        match &self.channel {
            Some(channel) => Win::Conv(channel.clone()),
            None => Win::Main,
        }
    }

    /// What the UI keeps of window `id`, in turn or not. The main window's is the one of the
    /// workspace it shows, or in the turn of an extra window that one's workspace.
    pub(super) fn win_ui(&self, id: WinId) -> &WinUi {
        if self.win.id == id {
            return &self.win;
        }
        let here = self.ws().into_iter().chain(&self.workspaces);
        let mut all = here
            .flat_map(|w| w.ui.others.iter().chain([&w.ui.win]))
            .map(|w| &**w);
        all.find(|w| w.id == id).unwrap_or(&self.idle.win)
    }

    pub(super) fn win_ui_mut(&mut self, id: WinId) -> &mut WinUi {
        if self.win.id == id {
            return &mut self.win;
        }
        let has = |w: &Workspace| w.ui.win.id == id || w.ui.others.iter().any(|w| w.id == id);
        let here = self.ws().is_some_and(has).then_some(self.active);
        let Some(at) = here.or_else(|| self.workspaces.iter().position(has)) else {
            return &mut self.idle.win;
        };
        let ui = &mut self.workspaces[at].ui;
        match ui.others.iter().position(|w| w.id == id) {
            Some(i) => &mut ui.others[i],
            None => &mut ui.win,
        }
    }

    /// The extra windows follow the view the main window just took: a conversation new in
    /// [`ViewState::extra`] gets its state, one gone from there loses it, and each takes the view
    /// in its next turn ([`State::take_next`]).
    pub(super) fn windows_taken(&mut self) {
        let view = self.view.clone();
        if view.extra.is_empty() && self.others.is_empty() {
            return;
        }
        // Signed out: they close, and stay closed when the session is back.
        let over = matches!(view.status, Status::SignedOut { .. } | Status::NoSession);
        if over {
            for channel in view.extra.keys() {
                self.command(Command::Window(WindowCommand::Close(channel.clone())));
            }
        }
        let gone =
            |w: &WinUi| over || !(w.channel.as_ref()).is_some_and(|c| view.extra.contains_key(c));
        let gone: Vec<WinId> = (self.others.iter().filter(|w| gone(w)))
            .map(|w| w.id)
            .collect();
        for id in &gone {
            self.in_turn_of(*id, State::close_document_viewer);
            self.drop_clips(&view.team_id, Some(*id));
        }
        let made = &mut self.windows_made;
        self.beside_moved |= !gone.is_empty();
        let Some(ws) = self.workspaces.get_mut(self.active) else {
            return;
        };
        let (mut held, mut again, mut dropped) = (Vec::new(), Vec::new(), false);
        for mut w in ws.ui.others.extract_if(.., |w| gone.contains(&w.id)) {
            held.extend(w.frame.toast_hold.release());
            dropped |= !w.native.is_closing();
            ws.ui.media.window_gone(w.id);
            again.extend(w.channel.clone().filter(|_| w.native.again && !over));
            // Its open edit is kept, as when a conversation is left.
            if let Some((key, e)) = w.take_edit(true) {
                ws.ui.parked_edits.insert(key, e);
            }
            // What is filled in for a snippet waits in the main window, as after leaving.
            (ws.ui.win.snippet).keep(&mut w.snippet, &view.snippets);
            if ws.ui.toast_in == w.id {
                ws.ui.toast_in = WinId::MAIN;
            }
        }
        for channel in view.extra.keys().filter(|_| !over) {
            if !ws
                .ui
                .others
                .iter()
                .any(|w| w.channel.as_ref() == Some(channel))
            {
                *made += 1;
                let mut w = Box::new(WinUi::new(WinId(*made), Some(channel.clone())));
                w.view = Arc::new(view.for_window(ConvView::default()));
                // A thread's window opens with the keys in its reply box.
                w.open.thread_input_focus = slack_core::window_parts(channel).1.is_some();
                // What came before it opened is not news to it.
                w.folds_eased = ws.ui.folds.seq();
                w.gif_seq = ws.ui.gif_seq;
                w.failed_edit_seen = ws.ui.failed_edit_seen;
                ws.ui.others.push(w);
            }
        }
        for w in &mut ws.ui.others {
            self.beside_moved |= w.published(&view);
        }
        for seq in held {
            self.command(Command::ToastOver { seq, over: false });
        }
        for channel in again {
            self.command(Command::Window(WindowCommand::Open(channel)));
        }
        if dropped {
            self.keep_a_window();
        }
    }

    /// The wake-up of a core, by `take`. It redraws another window only when something that one
    /// draws moved.
    pub(super) fn wake_core(&mut self, tx: &mut Tx, take: impl FnOnce(&mut State)) {
        self.beside_moved = false;
        self.wake_taking(tx, false, take);
        let says = self.extras().any(|(_, w)| !w.says.is_empty());
        if self.in_main() && !self.beside_moved && !says {
            tx.local_only();
        }
    }

    /// The extra window in turn takes the last view its workspace published, if it has not. Its
    /// `poll` calls this. True when there was one.
    pub(super) fn take_next(&mut self, tx: &mut Tx) -> bool {
        let Some(next) = self.next.take() else {
            return false;
        };
        let Some(conv) = self.channel.as_ref().and_then(|c| next.extra.get(c)) else {
            return false;
        };
        let view = Arc::new(next.for_window(ConvView::clone(conv)));
        // The Preferences are the main window's, which may show another workspace.
        let prefs = self.prefs.take();
        self.wake_taking(tx, false, |s| s.take_view(view));
        self.prefs = prefs;
        true
    }
}

impl WinUi {
    /// Its workspace published `view`. True when this window draws something else from it, which
    /// it takes in its next turn. Else it just holds what is new.
    fn published(&mut self, view: &Arc<ViewState>) -> bool {
        let own = |v: &ViewState| {
            let conv = v.extra.get(self.channel.as_ref()?)?;
            Some(v.for_window(ConvView::clone(conv)))
        };
        // A composer list that is open draws from more of the view.
        let lists = !self.ac.is_empty();
        let Some(mut new) = own(view) else {
            self.next = Some(view.clone());
            return true;
        };
        let same = match &self.next {
            Some(next) => own(next).is_some_and(|mut old| old.draws_beside_as(&mut new, lists)),
            None => Arc::make_mut(&mut self.view).draws_beside_as(&mut new, lists),
        };
        if same && self.next.is_none() {
            self.view = Arc::new(new);
        } else {
            self.next = Some(view.clone());
        }
        !same
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_is_gone_leaves_the_main_ones_measures_alone() {
        let mut s = State::new(None, None, chrono_tz::Tz::UTC);
        s.frame.window_h = 800.0;
        enter_window(&mut s, Some(&WinId(9).key()));
        s.frame.window_h = 300.0;
        s.window_focus(false);
        leave_window(&mut s, None);
        assert_eq!((s.frame.window_h, s.frame.focused), (800.0, true));
    }
}
