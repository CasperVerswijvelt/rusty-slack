//! Search: the field in the title bar, the hint dropdown under it, and the results view that
//! replaces the message pane. What the hints are and what Cmd+F prefills is `slack_core`; this
//! draws them, sends `Command::Search` and keeps the field's text.

use super::{
    State, avatar,
    clickable::clickable,
    icons, messages,
    motion::Motion,
    switcher::{appear_now, fade_through},
    theme::*,
};
use rune::{
    El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Spring, TextEdit, TextStyle, Tx, col,
    edit_access_opt, el, icon, row, spacer, text, text_input,
};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{
    Command, HINT_LIMIT, SearchHint, SearchRow, SearchStatus, SearchView, initial, search_hints,
};
use std::borrow::Cow;

/// Key of the field's text input: focused by Cmd+F and Cmd+G.
pub(super) const FIELD_KEY: &str = "search-field";
/// Key of the field's box, which the dropdown hangs under.
const BOX_KEY: &str = "search-box";
/// Key of the results list's scroll viewport.
pub(super) const LIST_KEY: &str = "search-list";

/// What the field keeps, per workspace.
pub(super) struct SearchUi {
    pub(super) field: TextEdit,
    /// The dropdown was closed by Esc or Enter; the next edit or focus command opens it again.
    dismissed: bool,
    /// The results list shows its end, as the list last reported it.
    at_end: bool,
    /// The page last asked for: one request per page.
    asked: Option<u32>,
}

impl SearchUi {
    pub(super) fn new() -> SearchUi {
        SearchUi {
            field: TextEdit::default(),
            dismissed: false,
            at_end: false,
            asked: None,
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

    /// The hints for what the field holds.
    fn hints(&self) -> Vec<SearchHint> {
        search_hints(&self.search.field.text, &self.view.jump_items())
    }

    /// A hint was picked: its text goes into the field, which keeps the focus.
    fn pick_hint(&mut self, insert: String) {
        self.set_search_text(insert);
        self.search.field.focused = true;
    }

    /// The dropdown shows while the field has focus, unless dismissed, and has hints.
    fn dropdown_open(&self) -> bool {
        self.search.field.focused && !self.search.dismissed && !self.hints().is_empty()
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
        self.search.asked = None;
        self.search.at_end = false;
        self.search.dismissed = true;
        self.search.field.focused = false;
        self.command(Command::Search { query, page: 1 });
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

    /// Esc with the results open and the field not focused closes them.
    pub(super) fn esc_closes_results(&mut self) -> bool {
        if self.view.search.is_none() || self.search.field.focused {
            return false;
        }
        self.close_search();
        true
    }

    /// Closes the results (the X, Esc): back to the conversation, its composer focused.
    fn close_search(&mut self) {
        if self.view.search.is_some() {
            self.command(Command::CloseSearch);
        }
        self.search.asked = None;
        self.focus_composer(super::Pane::Channel);
    }

    /// Asks for page `page + 1` of the open search: the next page, or the retry of a failed one.
    fn search_next(&mut self) {
        if let Some(v) = &self.view.search {
            let (query, page) = (v.query.clone(), v.page + 1);
            self.search.asked = Some(page);
            self.command(Command::Search { query, page });
        }
    }

    /// The list shows its end with more results out there: asks for the next page, once.
    pub(super) fn search_page_if_needed(&mut self) {
        let Some(v) = &self.view.search else {
            return;
        };
        let next = v.page + 1;
        if self.search.at_end
            && v.status == SearchStatus::Done
            && v.has_more
            && self.search.asked != Some(next)
        {
            self.search_next();
        }
    }

    /// The view changed: a closed search forgets its paging.
    pub(super) fn search_view_taken(&mut self) {
        if self.view.search.is_none() {
            self.search.asked = None;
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
    let placeholder = format!("Search {}", s.view.workspace_name);
    let field = text_input(&s.search.field, TextStyle::new(SIDEBAR_FONT, 400.0))
        .key(FIELD_KEY)
        .grow(1.0)
        .color(ink)
        .placeholder(placeholder.trim_end(), hint)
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
        .w(TITLE_SEARCH_W)
        .h(TITLE_SEARCH_H)
        .radius(TITLE_SEARCH_H / 2.0)
        .fill(fill)
        .px(TITLE_SEARCH_PAD)
        .gap(TITLE_SEARCH_PAD - z(2.0))
        .center_y()
        .child(icon(&icons::SEARCH, TITLE_SEARCH_ICON).color(hint))
        .child(field)
}

/// The title bar's content: an empty stretch (drag area) and the field at its measured place.
pub(super) fn title_bar_content(s: &State, t: &Theme) -> [El; 2] {
    [
        el().key("title-drag").w(TITLE_SEARCH_X).h_full(),
        col().pt(TITLE_SEARCH_TOP).child(title_field(s, t)),
    ]
}

/// The hint dropdown under the field, while it is open.
pub(super) fn dropdown(s: &State, t: &Theme) -> Option<El> {
    if !s.dropdown_open() {
        return None;
    }
    let hints = s.hints();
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
        surface = surface.child(hint_row(h, t));
    }
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(SEARCH_DROPDOWN_GAP)
        .apply(surface, BOX_KEY);
    Some(appear_now(placed))
}

fn hint_row(h: SearchHint, t: &Theme) -> El {
    let key = format!("search-hint-{}", h.label);
    let mut line = row()
        .key(key)
        .role("option")
        .label(h.label.clone())
        .w_full()
        .h(MENU_ITEM_H)
        .px(MENU_ITEM_PAD_X)
        .gap(z(8.0))
        .radius(MENU_ITEM_RADIUS)
        .center_y()
        .child(
            text(h.label.clone())
                .font(TextStyle::new(SIDEBAR_FONT, 700.0))
                .color(t.text_strong),
        );
    if !h.detail.is_empty() {
        line = line.child(
            text(h.detail.clone())
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(t.text_tertiary),
        );
    }
    let insert = h.insert;
    // Not focusable: a press must not take the focus from the field, which would close the
    // dropdown before the press lands.
    clickable(
        line,
        t.hover_pane,
        Some(move |s: &mut State| s.pick_hint(insert.clone())),
    )
    .focusable(false)
}

/// The results view, in place of the message pane; `None` while no search is open.
pub(super) fn pane(s: &State, t: &Theme) -> Option<El> {
    let v = s.view.search.as_ref()?;
    let close = clickable(
        row()
            .key("search-close")
            .role("button")
            .label("Close search")
            .size(z(28.0), z(28.0))
            .radius(z(6.0))
            .center()
            .child(icon(&icons::CLOSE, z(16.0)).color(t.text_secondary)),
        t.hover_pane,
        Some(|s: &mut State| s.close_search()),
    );
    let count = match &v.status {
        SearchStatus::Done => v.count_label(),
        SearchStatus::Loading => "Searching...".to_string(),
        SearchStatus::Error(_) => String::new(),
    };
    let header = row()
        .key("search-header")
        .w_full()
        .h(CHANNEL_HEADER_H)
        .center_y()
        .px(CHANNEL_TITLE_INSET)
        .gap(z(10.0))
        .child(
            text(format!("Search results for \"{}\"", v.query))
                .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
                .color(t.text_strong)
                .truncate()
                .shrink(),
        )
        .child(
            text(count)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        )
        .child(spacer())
        .child(close);
    let (id, content) = body(v, t);
    Some(
        col()
            .key("search-pane")
            .w_full()
            .h_full()
            .fill(t.pane_bg)
            .child(header)
            .child(el().w_full().h(HAIRLINE).fill(t.divider))
            .child(
                fade_through(id, content)
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .frame_motion(Motion::size(Motion::MEDIUM)),
            ),
    )
}

fn message_line(text_: &'static str, t: &Theme) -> El {
    col().w_full().grow(1.0).center().child(
        text(text_)
            .font(TextStyle::new(BODY_FONT, 400.0))
            .color(t.text_tertiary),
    )
}

fn body(v: &SearchView, t: &Theme) -> (&'static str, El) {
    if v.rows.is_empty() {
        return match &v.status {
            SearchStatus::Loading => ("loading", messages::placeholders(t)),
            SearchStatus::Done => ("empty", message_line("No results", t)),
            SearchStatus::Error(msg) => (
                "error",
                col()
                    .w_full()
                    .grow(1.0)
                    .center()
                    .gap(z(10.0))
                    .child(
                        text(msg.clone())
                            .font(TextStyle::new(BODY_FONT, 400.0))
                            .color(t.text_tertiary),
                    )
                    .child(retry_button(t)),
            ),
        };
    }
    let t = *t;
    // As the message list: Rune wants a growth stack under a virtual list.
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let list = col()
        .w_full()
        .grow(1.0)
        .key(LIST_KEY)
        .scroll(ScrollSpec::default())
        // Reports on a change only; the next page is asked for when the end shows.
        .on_at_bottom_if(|s: &mut State, at| {
            s.search.at_end = at;
            s.search_page_if_needed();
            false
        })
        .child(
            col()
                .key("search-rows")
                .w_full()
                .growth(growth)
                .selection_group(true)
                .virtual_rows(
                    v.rows.len(),
                    SEARCH_ROW_H,
                    |s: &State, i| match &s.view.search {
                        Some(v) => Cow::Owned(format!("{}-{}", v.rows[i].channel_id, v.rows[i].ts)),
                        None => Cow::Borrowed(""),
                    },
                    move |s: &State, i| match &s.view.search {
                        Some(v) => result(s, &v.rows[i], &t),
                        None => el(),
                    },
                ),
        )
        .child(footer(v, &t));
    ("results", list)
}

/// Under the last result: loading more, or the page that failed with a retry.
fn footer(v: &SearchView, t: &Theme) -> El {
    let line = row().w_full().h(z(40.0)).center();
    match &v.status {
        SearchStatus::Loading => line.child(
            text("Loading more...")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        ),
        SearchStatus::Error(msg) => line
            .gap(z(10.0))
            .child(
                text(msg.clone())
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_tertiary),
            )
            .child(retry_button(t)),
        SearchStatus::Done => line,
    }
}

fn retry_button(t: &Theme) -> El {
    clickable(
        row()
            .key("search-retry")
            .role("button")
            .px(z(8.0))
            .py(z(2.0))
            .radius(z(4.0))
            .border(1.0, t.border_strong)
            .child(
                text("Try again")
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        Some(|s: &mut State| s.search_next()),
    )
}

/// One result (keyed `<channel>-<ts>` by its list): where it was said, then who said it and what, hits in bold on the tint.
fn result(s: &State, r: &SearchRow, t: &Theme) -> El {
    let spans = r
        .spans
        .iter()
        .map(|sp| (&sp.span, sp.highlights.as_slice()));
    let body = col().children(messages::content(s, spans, false, t));
    let lead = avatar::tile(
        s,
        r.avatar.as_ref(),
        initial(&r.author),
        AVATAR,
        AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let place = row()
        .gap(z(6.0))
        .center_y()
        .child(
            text(r.channel_label.clone())
                .font(TextStyle::new(SECONDARY_FONT, 700.0))
                .color(t.text_secondary),
        )
        .child(
            text(r.date_label.clone())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        );
    let who = row()
        .gap(TIMESTAMP_GAP)
        .center_y()
        .child(
            text(r.author.clone())
                .font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
                .color(t.text_strong),
        )
        .child(
            text(r.time_label.clone())
                .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
                .color(t.text_tertiary),
        );
    col()
        .w_full()
        .px(GUTTER)
        .pt(z(8.0))
        .pb(z(6.0))
        .gap(z(4.0))
        .child(place)
        .child(
            row()
                .w_full()
                .items_start()
                .gap(AVATAR_GAP)
                .child(lead)
                .child(col().grow(1.0).shrink().child(who).child(body)),
        )
}
