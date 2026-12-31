//! Search: the field in the title bar. The menu under it is `search_menu.rs`, the results page
//! `search_results.rs`. What Cmd+F prefills is `slack_core`; this draws the field, sends
//! `Command::Search` and keeps the field's text.

use super::edit_flow::Return;
use super::{
    Pane, Slot, State, list_counts, motion::Motion, nav_bar, search_controls::Controls,
    search_menu, search_results::Paging, theme::*,
};
use rune::{
    ChromeInsets, Color, El, Icon, InputPress, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col,
    edit_access_opt, icon, row, text, text_input,
};
use slack_core::shortcuts::{self, Action, Platform, WindowAction};
use slack_core::{Command, MenuOpen, SearchHint, SearchTab, Status, ViewKind, search_placeholder};
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Key of the field's text input: focused by Cmd+F and Cmd+G.
pub(super) const FIELD_KEY: &str = "search-field";
/// Key of the channel composer's input.
const COMPOSER_KEY: &str = "composer-input";
/// Key of the field's box: the bar, and the panel it grows into.
pub(super) const BOX_KEY: &str = "search-box";

/// What the field keeps, per workspace.
pub(super) struct SearchUi {
    pub(super) field: TextEdit,
    /// How the menu opened: Cmd+K preselects a conversation, a click the first row.
    pub(super) open: MenuOpen,
    /// The row the user chose with the arrows or the pointer; `None`: core's start selection.
    pub(super) sel: Option<usize>,
    /// The field that last had the focus: it gets it back when the menu closes.
    pub(super) from: Return,
    /// The input took the focus and we have not ended its menu: a focus loss inside the window
    /// ends it. Set by the focus change, whichever way the menu opened.
    live: bool,
    /// The input has the focus for a selection in the resting query: the menu stays shut.
    pub(super) resting: bool,
    /// The field holds what opening the menu put there, not something typed.
    prefilled: bool,
    /// The keys of the items the menu showed last, and whether the change to the ones it shows
    /// now keeps the items that stay in their order: only then do they glide.
    pub(super) shown: Vec<String>,
    pub(super) glide: bool,
    /// The menu as last built.
    pub(super) menus: search_menu::MenuCache,
    /// Whether the open menu came up with Reduce Motion, which draws it as another layer. Held
    /// until it closes: a change of the setting would swap the layer and lose the focus.
    pub(super) reduced: Cell<Option<bool>>,
    /// The menu closed where nothing could blur its input, which still holds Rune's focus: the
    /// next of the workspace's mark and the input to mount blurs it.
    closing: bool,
    /// The menu was open when sign-in took over this workspace: one that takes its place on the
    /// rail must not keep the input's focus. Forgotten once the session is back.
    pub(super) lost_menu: bool,
    /// Where the results list is in its paging, per tab.
    pub(super) paging: Paging,
    /// The open picker of the results page.
    pub(super) controls: Controls,
    /// Tells one workspace's field from another's, a replaced one included.
    id: u64,
}

/// The field's edit: one line, so a paste cannot add a line break to the query.
pub(super) fn single_line() -> TextEdit {
    let mut edit = TextEdit::default();
    edit.set_single_line(true);
    edit
}

impl SearchUi {
    /// For the window whose channel pane is `pane`.
    pub(super) fn new(pane: Pane) -> SearchUi {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        SearchUi {
            field: single_line(),
            open: MenuOpen::Click,
            menus: Default::default(),
            sel: None,
            from: Return::Composer(pane),
            live: false,
            resting: false,
            prefilled: false,
            shown: Vec::new(),
            glide: true,
            reduced: Cell::new(None),
            closing: false,
            lost_menu: false,
            paging: Paging::default(),
            controls: Controls::default(),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }
}

impl State {
    /// Cmd+F (`prefill`: `in:#channel ` for the open conversation), Cmd+G (empty) and Cmd+K (empty,
    /// `MenuOpen::Shortcut`): opens the menu with the field focused. Cmd+K on the open menu closes
    /// it. Not over a modal or the sign-in screen.
    pub(super) fn focus_search(&mut self, prefill: bool, open: MenuOpen, tx: &mut Tx) -> bool {
        let text = if prefill {
            self.view.search_prefill()
        } else {
            String::new()
        };
        self.focus_search_with(text, open, tx)
    }

    /// The same with `text` in the field, in the main window.
    fn focus_search_with(&mut self, text: String, open: MenuOpen, tx: &mut Tx) -> bool {
        if !self.in_main() {
            self.hand_to_main(move |s, tx| {
                s.focus_search_with(text, open, tx);
            });
            return true;
        }
        if open == MenuOpen::Shortcut && self.search_menu_open() {
            self.close_menu(tx);
            return true;
        }
        let was_open = self.search_menu_open();
        let was_live = self.search.live;
        // The list would take the focus back; closed first, the field it came from is known.
        if !self.modal_open() {
            self.close_list();
        }
        let Some(from) = self.begin_modal() else {
            return false;
        };
        if !was_open {
            self.search.from = from;
        }
        self.menu_opened(open, text);
        // An open menu keeps the focus, so no focus change sets this again.
        self.search.live = was_live;
        // The start selection may sit below the fold: in view as the panel opens, no glide.
        self.menu_show_selected(tx);
        tx.animated();
        tx.focus(FIELD_KEY, false);
        true
    }

    /// A menu starts: with `text` in the field, a new list for the panel, the focus on the input.
    /// The other half is [`State::menu_closed`]; the menu is open while the field has the focus,
    /// unless `resting`, so a click on the bar's input opens it too and needs no call here.
    fn menu_opened(&mut self, open: MenuOpen, text: String) {
        self.search.open = open;
        self.set_search_text(text);
        self.search.prefilled = true;
        // A new menu: its first list comes in with the panel.
        self.search.shown.clear();
        self.raise_menu();
    }

    /// The menu is over, whichever way it was opened or closed: mode, selection and list go, and
    /// so does the text it was editing. An open results page keeps its query in the bar: that
    /// belongs to the page, not the menu. Returns whether a menu was open. The only place that
    /// ends one; the callers add the focus (Rune's blur, the composer it came from).
    pub(super) fn menu_closed(&mut self) -> bool {
        self.end_menu(true)
    }

    /// [`State::menu_closed`]; without `restore` an open results page keeps the text being
    /// typed, so its filter chips change that.
    fn end_menu(&mut self, restore: bool) -> bool {
        let was_open = std::mem::take(&mut self.search.live) || self.search.field.focused;
        self.search.field.focused = false;
        self.search.resting = false;
        self.search.sel = None;
        self.search.shown.clear();
        self.search.open = MenuOpen::Click;
        if was_open {
            match self.view.search.as_ref().map(|page| page.query.clone()) {
                Some(query) if restore => self.put_text(query),
                Some(_) => {}
                None => self.search.field.clear(),
            }
        }
        was_open
    }

    /// The field takes the focus, which opens the menu.
    fn raise_menu(&mut self) {
        self.search.field.focused = true;
        self.search.resting = false;
    }

    /// Replaces the field's text, the caret at its end, and opens the menu.
    pub(super) fn set_search_text(&mut self, text: String) {
        self.put_text(text);
        self.search.prefilled = false;
        self.search.sel = None;
        self.menu_changed();
    }

    /// Replaces the field's text, the caret at its end.
    pub(super) fn put_text(&mut self, text: String) {
        let f = &mut self.search.field;
        f.text = text;
        f.set_caret(f.text.len());
    }

    /// The resting bar was pressed: the input takes the focus with the caret `at` that byte,
    /// which opens the menu (the mode is `Click` unless a shortcut set it).
    pub(super) fn bar_pressed(&mut self, at: usize, tx: &mut Tx) {
        tx.animated();
        self.search.field.set_caret(at);
        self.raise_menu();
        tx.focus(FIELD_KEY, false);
    }

    /// A hint was picked: its text goes into the field, the caret after the hint, and the
    /// field keeps the focus.
    pub(super) fn pick_hint(&mut self, h: &SearchHint) {
        self.set_search_text(h.insert.clone());
        self.search.field.set_caret(h.caret);
        self.raise_menu();
    }

    /// Closes the menu (Esc, Cmd+K): the input gives up Rune's focus, and the field it came
    /// from gets it back, the channel's when that pane is gone.
    pub(super) fn close_menu(&mut self, tx: &mut Tx) {
        self.menu_closed();
        self.search.closing = false;
        tx.animated();
        tx.blur();
        self.restore_from_pane();
    }

    /// The field the menu came from gets the focus back, the channel's composer when it is gone.
    fn restore_from_pane(&mut self) {
        let channel = Return::Composer(self.pane(Slot::Channel));
        let mut from = std::mem::replace(&mut self.search.from, channel);
        if let Return::Composer(pane) = from
            && self.pane_info(pane).is_none()
        {
            from = channel;
        }
        self.restore_focus(from);
    }

    /// The menu's input lost the focus inside the window (a click elsewhere, a shortcut that
    /// moved it): the menu is over. A close of ours has ended it already, so it is a no-op then.
    /// Not called when the window deactivates.
    fn field_focus_changed(&mut self, focused: bool) {
        if focused {
            self.search.live = true;
        } else if self.search.live {
            // A press elsewhere: what was typed stays in the field, a prefill does not.
            self.end_menu(self.search.prefilled);
        }
    }

    /// A composer is being edited: its pane gets the focus back when a menu opened later closes.
    pub(super) fn composer_pane_focused(&mut self, id: &str) {
        let pane = self
            .box_panes()
            .into_iter()
            .find(|p| self.pane_info(*p).is_some_and(|i| i.id == id));
        self.search.from = Return::Composer(pane.unwrap_or_else(|| self.pane(Slot::Channel)));
    }

    /// Enter in the field: searches for its text, replacing the message pane (and closing the
    /// thread). The field gives up its focus, so Esc closes the results.
    pub(super) fn run_search(&mut self, tx: &mut Tx) {
        let query = self.search.field.text.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.close_right_pane();
        // Enter again on the open search searches again on the tab shown.
        let tab = self
            .view
            .search
            .as_ref()
            .map_or(SearchTab::Messages, |v| v.tab);
        self.search.paging.reset();
        self.menu_closed();
        // The query stays in the bar: it is the results page's now.
        self.put_text(query.clone());
        // The input still holds Rune's focus.
        tx.animated();
        tx.blur();
        self.open.msg_focus = None;
        self.command(Command::Search {
            query,
            tab,
            page: 1,
        });
    }

    /// Esc in the field closes the menu.
    fn field_esc(&mut self, tx: &mut Tx) {
        self.close_menu(tx);
    }

    /// The channel's messages and composer are on screen: nothing covers the main pane.
    pub(super) fn channel_drawn(&self) -> bool {
        !self.pane_full()
            && self.new_msg.is_none()
            && self.view.search.is_none()
            && !self.view_shown()
    }

    /// A field that is on screen is marked focused: a composer, the reply field, an inline edit
    /// (a message's or a scheduled one's) or New message. Each by what covers its own pane: a
    /// view or the results leave the thread beside them.
    fn field_marked(&self) -> bool {
        let channel = self.channel_drawn();
        let drawn = |pane: Pane| match pane.slot {
            Slot::Channel => channel,
            Slot::Thread => self.view.thread.is_some(),
            Slot::Card(_) => self.has_box(pane),
        };
        let composer = |pane| drawn(pane) && self.composer_of(pane).is_some_and(|c| c.focused);
        // A covering thread hides whatever the main pane holds.
        let main = !self.pane_full();
        let new_msg = self.new_msg.as_ref();
        let scheduled = new_msg.is_none()
            && self.view.search.is_none()
            && (self.view.view.as_ref()).is_some_and(|d| d.kind == ViewKind::Scheduled);
        self.box_panes().into_iter().any(composer)
            || (self.editing.as_ref()).is_some_and(|e| e.edit.focused && drawn(e.pane))
            || main && new_msg.is_some_and(|n| n.focused())
            || main && scheduled && self.scheduled_edit.as_ref().is_some_and(|e| e.edit.focused)
    }

    /// The menu closed where no handler could blur its input.
    pub(super) fn blur_if_search_closed(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.search.closing) {
            // Rune gives the focus it holds by key to whichever field draws next.
            self.search.field.focused = false;
            tx.blur();
        }
    }

    /// A search page that core brought back (Back, Forward) shows its query in the field, as one
    /// typed there does.
    pub(super) fn search_field_follows(&mut self, next: &slack_core::ViewState) {
        let Some(found) = next.search.as_ref().filter(|_| self.view.search.is_none()) else {
            return;
        };
        if self.search.field.text.trim() != found.query {
            self.search.field.replace_text(found.query.clone());
            self.search.field.focused = false;
        }
    }

    /// A menu of another or a dropped workspace was open, and nothing here can blur: the input
    /// that mounts in its place does.
    pub(super) fn blur_on_mount(&mut self, menu_was_open: bool) {
        self.search.closing |= menu_was_open;
    }

    /// A view opened: the field gives up its focus and text; core closes the results. The input
    /// of an open menu still holds Rune's focus: the next key or mount blurs it.
    pub(super) fn search_closed_by_view(&mut self) {
        self.search.closing = self.search_ended();
    }

    /// The sign-in screen takes over: its input is gone with the panel, so nothing is left to
    /// blur, and the composer the menu came from gets the focus for the way back.
    pub(super) fn search_closed_by_sign_in(&mut self) {
        if self.search_ended() {
            self.search.lost_menu = true;
            self.restore_from_pane();
        }
    }

    /// The menu and the results are over: no text stays, the paging starts again.
    fn search_ended(&mut self) -> bool {
        let was_open = self.menu_closed();
        self.search.field.clear();
        self.search.paging.reset();
        self.search.controls.close();
        was_open
    }

    /// Esc with the results open and the field not focused closes them.
    pub(super) fn esc_closes_results(&mut self) -> bool {
        if self.view.search.is_none() || self.search.field.focused {
            return false;
        }
        // An open picker goes first.
        if !self.search.controls.close() {
            self.close_search();
        }
        true
    }

    /// Closes the results (the X, Esc): back to the conversation, its composer focused.
    pub(super) fn close_search(&mut self) {
        if self.view.search.is_some() {
            self.command(Command::CloseSearch);
        }
        self.search.paging.reset();
        self.focus_composer(self.pane(Slot::Channel));
        self.ask_uncovering_bar(self.pane(Slot::Channel));
    }

    /// The view changed: a closed search forgets its paging, a session that is back the menu it
    /// lost to the sign-in screen.
    pub(super) fn search_view_taken(&mut self) {
        if !matches!(
            self.view.status,
            Status::SignedOut { .. } | Status::NoSession
        ) {
            self.search.lost_menu = false;
        }
        self.search_controls_view_taken();
        if let Some(key) = self.view.search.as_ref().map(|v| v.left_out.key()) {
            self.search.paging.left_out_taken(key);
        }
        self.search_page_if_needed();
    }

    /// The text in the search field. For tests.
    #[cfg(feature = "test-support")]
    pub fn search_text(&self) -> &str {
        &self.search.field.text
    }

    /// The search field has the focus. For tests.
    #[cfg(feature = "test-support")]
    pub fn search_focused(&self) -> bool {
        self.search.field.focused
    }
}

/// The text input of the search field: one element in the surface, remounted on opening and
/// closing only with Reduce Motion.
pub(super) fn field_input(s: &State, font: f32, ink: Color, hint: Color) -> El {
    let placeholder = search_placeholder(&s.view.workspace_name);
    let in_menu = s.search_menu_open();
    let input = text_input(&s.search.field, TextStyle::new(font, 400.0))
        .key(FIELD_KEY)
        .single_line()
        .grow(1.0)
        .color(ink)
        .no_focus_ring()
        // The drawn placeholder is hidden from readers: the field says its text.
        .label(placeholder.clone())
        .on_edit_opt(edit_access_opt(|s: &mut State| Some(&mut s.search.field)))
        .on_mount(|s: &mut State, tx: &mut Tx| s.blur_if_search_closed(tx))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            if let Some(down) = search_menu::is_arrow(&ev.key) {
                if s.search_menu_open() {
                    s.menu_move(down, tx);
                    return true;
                }
                return false;
            }
            let esc = ev.key == Key::Escape;
            if esc {
                s.field_esc(tx);
            }
            esc
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.menu_enter(tx))
        // A press on the resting query is left to Rune, so a drag selects. The menu waits for
        // the release, and opens then only with nothing selected.
        .on_input_press(|s: &mut State, _: &InputPress, _: &mut Tx| {
            s.search.resting = !s.search_menu_open();
            false
        })
        .on_pressing_change(|s: &mut State, down: bool, tx: &mut Tx| {
            if down || !s.search.resting {
                return;
            }
            // A frame later: Rune places the caret in an instant commit, which would take this
            // one's motion with it when the press and the release come in one frame.
            tx.after_presented(|s: &mut State, _, tx: &mut Tx| {
                let (from, to) = s.search.field.range();
                if s.search.resting && from == to {
                    s.bar_pressed(to, tx);
                }
            });
        })
        .on_focus_change(move |s: &mut State, focused: bool, tx: &mut Tx| {
            // A click into a text field commits at once: the growth needs this.
            tx.animated();
            // With Reduce Motion the bar's input is replaced by the panel's: what it loses
            // then ends no menu.
            if focused || in_menu || s.search.resting {
                s.field_focus_changed(focused);
            }
        });
    // Chained after the handler above: the menu is open by the time its rows are counted.
    let input = list_counts::counted(input, |s, tx| {
        tx.animated();
        s.search.prefilled = false;
        s.search.resting = false;
        s.search.sel = None;
        s.menu_changed();
        s.menu_show_selected(tx);
    });
    // The placeholder is its own text under the field, as a field's cannot end in an ellipsis.
    let empty = s.search.field.text.is_empty() && s.search.field.preedit().is_none();
    let under = empty.then(|| {
        text(placeholder)
            .key("search-placeholder")
            .font(TextStyle::new(font, 400.0))
            .color(hint)
            .truncate()
            .a11y_hidden()
            .pin(Some(0.0), Some(0.0), Some(0.0), None)
    });
    row().grow(1.0).min_w(0.0).children(under).child(input)
}

/// Draws nothing. It mounts anew whenever another workspace's field takes the bar, which is the
/// one place with a transaction after a switch that had none (a notification, a sign-in, a
/// sign-out): the input need not mount then. Ahead of the field, to run first. Unmarking the
/// field is enough to hand Rune's focus to the one the workspace has marked focused; a blur
/// would unmark that one instead. With none marked the channel composer gets it.
pub(super) fn workspace_mark(s: &State) -> El {
    col()
        .absolute(0.0, 0.0)
        .key(format!("search-workspace-{}", s.search.id))
        .on_mount(|s: &mut State, tx: &mut Tx| {
            if std::mem::take(&mut s.search.closing) {
                s.search.field.focused = false;
                // The dialog or the marked field has the focus.
                if s.modal_open() || s.field_marked() {
                    return;
                }
                tx.blur();
                // A request for a composer that is not there would replace the blur.
                if s.channel_drawn() && s.pane_info(s.pane(Slot::Channel)).is_some() {
                    tx.focus(COMPOSER_KEY, false);
                }
            }
        })
}

/// The command key: Lato has no glyph for it, and a fallback font costs the first frame a second.
static CMD_KEY: Icon = Icon {
    name: "rs-cmd-key",
    view: 24.0,
    body: r#"<path d="M9 9h6v6H9zM9 9V6.5A2.5 2.5 0 1 0 6.5 9zm6 0V6.5A2.5 2.5 0 1 1 17.5 9zm0 6v2.5a2.5 2.5 0 1 0 2.5-2.5zM9 15v2.5A2.5 2.5 0 1 1 6.5 15z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>"#,
};

/// The shortcut the bar shows at its right end: "⌘K" on macOS, "Ctrl K" elsewhere. Muted, regular
/// weight, fading out as the menu opens, and not read out: the bar's own name says what it is.
pub(super) fn shortcut_hint(hint: Color, open: bool) -> El {
    let keys = row().role("presentation").center_y();
    let caps = shortcuts::keycaps(Platform::here(), Action::Window(WindowAction::SearchMenu));
    let word = |t: String| {
        text(t)
            .font(TextStyle::new(SIDEBAR_FONT, 400.0))
            .color(hint)
    };
    // macOS draws its Cmd glyph as an icon; elsewhere the names are words.
    let keys = if cfg!(target_os = "macos") {
        keys.child(icon(&CMD_KEY, TITLE_SEARCH_ICON).color(hint))
            .children(caps.into_iter().skip(1).map(word))
    } else {
        keys.child(word(caps.join(" ")))
    };
    keys.opacity(if open { 0.0 } else { 1.0 })
        .opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO))
}

/// The title bar's content: drag stretches around the history buttons. The search bar itself is
/// `search_menu::surface`, drawn over the window.
pub(super) fn title_bar_content(s: &State, t: &Theme, ends: ChromeInsets) -> [El; 3] {
    [
        nav_bar::drag("title-drag-start", bar_start(s.os, ends.leading)),
        nav_bar::buttons(s, t),
        col()
            .key("title-drag")
            .grow(1.0)
            .mr(ends.trailing + CHROME_FRAME)
            .h_full()
            .window_drag(),
    ]
}
