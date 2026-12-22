//! Search: the field in the title bar and the hint dropdown under it. The results page is
//! `search_results.rs`. What the hints are and what Cmd+F prefills is `slack_core`; this
//! draws them, sends `Command::Search` and keeps the field's text.

use super::{
    State, avatar, clickable::clickable, fit, icons, nav_bar, search_results::Paging,
    switcher::appear_now, theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row, text_input,
};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{
    Command, HINT_LIMIT, HintKind, SearchHint, SearchTab, search_hints, search_placeholder,
};

/// Key of the field's text input: focused by Cmd+F and Cmd+G.
pub(super) const FIELD_KEY: &str = "search-field";
/// Key of the field's box, which the dropdown hangs under.
const BOX_KEY: &str = "search-box";

/// What the field keeps, per workspace.
pub(super) struct SearchUi {
    pub(super) field: TextEdit,
    /// The dropdown was closed by Esc or Enter; the next edit or focus command opens it again.
    dismissed: bool,
    /// Where the results list is in its paging, per tab.
    pub(super) paging: Paging,
}

impl SearchUi {
    pub(super) fn new() -> SearchUi {
        SearchUi {
            field: TextEdit::default(),
            dismissed: false,
            paging: Paging::default(),
        }
    }
}

impl State {
    /// Cmd+F (`prefill`: `in:#channel ` for the open conversation) and Cmd+G (empty): focuses the
    /// field. Not over a modal or the sign-in screen.
    pub(super) fn focus_search(&mut self, prefill: bool) -> bool {
        if self.shows_signin() || self.modal_open() {
            return false;
        }
        self.menu = None;
        self.picker = None;
        self.msg_focus = None;
        for c in self.composers.values_mut() {
            c.focused = false;
        }
        let text = if prefill {
            self.view.search_prefill()
        } else {
            String::new()
        };
        self.set_search_text(text);
        self.search.field.focused = true;
        true
    }

    /// Replaces the field's text, the caret at its end, and opens the dropdown.
    fn set_search_text(&mut self, text: String) {
        let f = &mut self.search.field;
        f.text = text;
        f.set_caret(f.text.len());
        self.search.dismissed = false;
    }

    /// The hints for the word at the field's caret.
    fn hints(&self) -> Vec<SearchHint> {
        let f = &self.search.field;
        search_hints(&f.text, f.range().1, &self.view.jump_items())
    }

    /// A hint was picked: its text goes into the field, the caret after the hint, and the
    /// field keeps the focus.
    fn pick_hint(&mut self, h: &SearchHint) {
        self.set_search_text(h.insert.clone());
        self.search.field.set_caret(h.caret);
        self.search.field.focused = true;
    }

    /// The hints the dropdown shows: none while the field lacks focus or it was dismissed.
    fn open_hints(&self) -> Vec<SearchHint> {
        if self.search.field.focused && !self.search.dismissed {
            self.hints()
        } else {
            Vec::new()
        }
    }

    /// The dropdown shows while the field has focus, unless dismissed, and has hints.
    fn dropdown_open(&self) -> bool {
        !self.open_hints().is_empty()
    }

    /// Enter in the field: searches for its text, replacing the message pane (and closing the
    /// thread). The field gives up its focus, so Esc closes the results.
    fn run_search(&mut self) {
        let query = self.search.field.text.trim().to_string();
        if query.is_empty() {
            return;
        }
        if self.view.thread.is_some() {
            self.command(Command::CloseThread);
        }
        // Enter again on the open search searches again on the tab shown.
        let tab = self
            .view
            .search
            .as_ref()
            .map_or(SearchTab::Messages, |v| v.tab);
        self.search.paging.reset();
        self.search.dismissed = true;
        self.search.field.focused = false;
        self.msg_focus = None;
        self.command(Command::Search {
            query,
            tab,
            page: 1,
        });
    }

    /// Esc in the field: closes the dropdown, else clears the text, else gives up the focus.
    fn field_esc(&mut self) {
        if self.dropdown_open() {
            self.search.dismissed = true;
        } else if !self.search.field.text.is_empty() {
            // The dropdown stays closed until the next edit.
            self.search.field.clear();
        } else {
            self.search.field.focused = false;
            self.focus_composer(super::Pane::Channel);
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

    /// A view opened: the field gives up its focus and text; core closes the results.
    pub(super) fn search_closed_by_view(&mut self) {
        self.search.field.focused = false;
        self.search.field.clear();
        self.search.paging.reset();
    }

    /// Esc with the results open and the field not focused closes them.
    pub(super) fn esc_closes_results(&mut self) -> bool {
        if self.view.search.is_none() || self.search.field.focused {
            return false;
        }
        self.close_search();
        true
    }

    /// Closes the results (the X, Esc): back to the conversation, its composer focused.
    pub(super) fn close_search(&mut self) {
        if self.view.search.is_some() {
            self.command(Command::CloseSearch);
        }
        self.search.paging.reset();
        self.focus_composer(super::Pane::Channel);
    }

    /// The view changed: a closed search forgets its paging.
    pub(super) fn search_view_taken(&mut self) {
        if self.view.search.is_none() {
            self.search.paging.reset();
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

/// The field with its magnifier, in the title bar. At rest it is the frame's translucent pill;
/// focused it turns the pane colour, as Slack's.
pub(super) fn title_field(s: &State, t: &Theme) -> El {
    let focused = s.search.field.focused;
    let (fill, ink, hint) = if focused {
        (t.pane_bg, t.text_body, t.text_tertiary)
    } else {
        (t.title_search_bg, t.title_search_text, t.title_search_hint)
    };
    let placeholder = search_placeholder(&s.view.workspace_name);
    let field = text_input(&s.search.field, TextStyle::new(SIDEBAR_FONT, 400.0))
        .key(FIELD_KEY)
        .single_line()
        .grow(1.0)
        .single_line()
        .color(ink)
        .placeholder(&placeholder, hint)
        .no_focus_ring()
        .label("Search")
        .on_edit_opt(edit_access_opt(|s: &mut State| Some(&mut s.search.field)))
        .on_input_change(|s: &mut State, _: &mut Tx| s.search.dismissed = false)
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let esc = ev.key == Key::Escape && ev.mods == Mods::NONE;
            if esc {
                s.field_esc();
            }
            esc
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.run_search());
    row()
        .key(BOX_KEY)
        .role("search")
        .label("Search")
        .focus_visible_within_ring(z(2.0), 0.0, t.accent_blue)
        .w_full()
        .h(TITLE_SEARCH_H)
        .radius(TITLE_SEARCH_H / 2.0)
        .fill(fill)
        .px(TITLE_SEARCH_PAD)
        .gap(SEARCH_FIELD_GAP)
        .center_y()
        .child(icon(&icons::SEARCH, TITLE_SEARCH_ICON).color(hint))
        .child(field)
}

/// The title bar's content: drag stretches around the history buttons, and the field at its
/// measured place.
pub(super) fn title_bar_content(s: &State, t: &Theme) -> [El; 4] {
    [
        nav_bar::drag("title-drag-start", NAV_X),
        nav_bar::buttons(s, t),
        nav_bar::drag(
            "title-drag",
            TITLE_SEARCH_X - NAV_X - 3.0 * NAV_BTN - 2.0 * z(2.0),
        ),
        // A window narrower than the field shrinks it, leaving the frame's width at the right.
        col()
            .w(TITLE_SEARCH_W)
            .pt(TITLE_SEARCH_TOP)
            .mr(CHROME_FRAME)
            .shrink()
            .min_w(0.0)
            .child(title_field(s, t)),
    ]
}

/// The hint dropdown under the field, while it is open.
pub(super) fn dropdown(s: &State, t: &Theme) -> Option<El> {
    let hints = s.open_hints();
    if hints.is_empty() {
        return None;
    }
    let mut surface = col()
        .key("search-dropdown")
        .role("listbox")
        .label("Search hints")
        .w(TITLE_SEARCH_W)
        .padding(MENU_PAD)
        .radius(SEARCH_DROPDOWN_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(6.0, 18.0, t.modal_shadow);
    for h in hints.into_iter().take(HINT_LIMIT) {
        surface = surface.child(hint_row(s, h, t));
    }
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(SEARCH_DROPDOWN_GAP)
        .apply(surface, BOX_KEY);
    Some(appear_now(placed))
}

fn hint_row(s: &State, h: SearchHint, t: &Theme) -> El {
    let key = format!("search-hint-{}", h.label);
    let label = h.label.clone();
    let mut line = row()
        .key(key)
        .role("option")
        .label(label)
        .w_full()
        .h(MENU_ITEM_H)
        .px(MENU_ITEM_PAD_X)
        .gap(SEARCH_HINT_GAP)
        .radius(MENU_ITEM_RADIUS)
        .center_y();
    if h.kind == HintKind::Person {
        line = line.child(avatar::tile(
            s,
            h.avatar.as_ref(),
            h.tile.clone(),
            SEARCH_HINT_AVATAR,
            SEARCH_HINT_AVATAR_RADIUS,
            SECONDARY_FONT,
            (t.badge_text, t.badge_bg),
        ));
    }
    line = line.child(fit::name(
        h.label.clone(),
        TextStyle::new(SIDEBAR_FONT, 700.0),
        t.text_strong,
    ));
    if !h.detail.is_empty() {
        line = line.child(fit::name(
            h.detail.clone(),
            TextStyle::new(SIDEBAR_FONT, 400.0),
            t.text_tertiary,
        ));
    }
    // Not focusable: a press must not take the focus from the field, which would close the
    // dropdown before the press lands.
    clickable(
        line,
        t.hover_pane,
        Some(move |s: &mut State| s.pick_hint(&h)),
    )
    .focusable(false)
}
