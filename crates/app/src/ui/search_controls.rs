//! The row under the search tabs: the filter chips, "Clear filters" and the sort, with the Sort,
//! Has and Date menus. The pickers are `search_pickers.rs`. What a chip shows and what a change
//! does to the query is `slack_core`.

use super::{
    State,
    clickable::clickable,
    icons,
    menu::{Anchor, Item, Menu},
    search_pickers::{DayChoice, Open},
    theme::*,
};
use rune::{Color, El, TextStyle, Tx, icon, row, text};
use rune_kit::{DatePickerState, Placement};
use slack_core::{
    Command, DateChoice, FilterChip, FilterEdit, FilterKind, SearchSort, SearchTab, SearchView,
    set_filter, today_in,
};

/// Surface key of the Sort, Has and Date menus.
const MENU_KEY: &str = "search-filter-menu";
const SORT_KEY: &str = "search-sort";

/// What the page keeps of its pickers, per workspace.
#[derive(Default)]
pub(super) struct Controls {
    /// The From or In picker, or the calendar.
    pub(super) open: Option<Open>,
    /// What a calendar that is fading out edits.
    pub(super) spare: DatePickerState,
    /// The search on the page: workspace, query, order and tab.
    at: Option<(String, String, SearchSort, SearchTab)>,
}

impl Controls {
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Closes the picker; whether one was open.
    pub(super) fn close(&mut self) -> bool {
        self.open.take().is_some()
    }
}

/// Element key of the chip of `kind`: what its picker hangs from.
pub(super) fn chip_key(kind: FilterKind) -> &'static str {
    match kind {
        FilterKind::From => "search-chip-from",
        FilterKind::In => "search-chip-in",
        FilterKind::Date => "search-chip-date",
        FilterKind::Has => "search-chip-has",
        FilterKind::OnlyMine => "search-chip-mine",
    }
}

/// A filter narrows the shown tab.
pub(super) fn filtered(v: &SearchView) -> bool {
    v.chips.iter().any(|c| c.active)
}

/// The Channels tab's toggle is on.
pub(super) fn only_mine(v: &SearchView) -> bool {
    v.chips
        .iter()
        .any(|c| c.kind == FilterKind::OnlyMine && c.active)
}

impl State {
    /// The view changed. Pickers and menus belong to the workspace, query and tab they opened
    /// over; another query or order starts the paging again.
    pub(super) fn search_controls_view_taken(&mut self) {
        let at = self
            .view
            .search
            .as_ref()
            .map(|v| (self.view.team_id.clone(), v.query.clone(), v.sort, v.tab));
        if at == self.search.controls.at {
            return;
        }
        let list = |at: &Option<(String, String, SearchSort, SearchTab)>| {
            at.as_ref().map(|a| (a.0.clone(), a.1.clone(), a.2))
        };
        if list(&at) != list(&self.search.controls.at) {
            self.search.paging.reset();
        }
        self.search.controls.at = at;
        self.search.controls.close();
        // A hidden workspace's view closes no menu of the shown one.
        if !self.taking_hidden {
            self.close_menu_keyed(MENU_KEY);
        }
    }

    /// Runs `query` in `sort` on the shown tab. It is not a recent search.
    fn search_refine(&mut self, query: String, sort: SearchSort) {
        self.search.paging.reset();
        self.msg_focus = None;
        self.command(Command::RefineSearch { query, sort });
    }

    /// A chip change: edits the field's text (the ran query when the field is empty), so a
    /// draft runs with it, and runs the result.
    pub(super) fn search_edit(&mut self, edit: FilterEdit) {
        let Some(v) = &self.view.search else { return };
        let field = &self.search.field.text;
        let base = if field.trim().is_empty() {
            &v.query
        } else {
            field
        };
        let query = set_filter(base, edit, today_in(self.tz)).trim().to_string();
        let sort = v.sort;
        self.search.controls.close();
        self.put_text(query.clone());
        self.search_refine(query, sort);
    }

    fn search_sort(&mut self, sort: SearchSort) {
        if let Some(v) = &self.view.search {
            let query = v.query.clone();
            self.search_refine(query, sort);
        }
    }

    /// "Clear filters": the Channels tab's toggle there, the filters in the query elsewhere.
    fn search_clear_filters(&mut self) {
        match self.view.search.as_ref().map(|v| v.tab) {
            Some(SearchTab::Channels) => self.command(Command::SearchOnlyMine(false)),
            Some(_) => self.search_edit(FilterEdit::ClearAll),
            None => {}
        }
    }

    /// Opens a menu under the element keyed `anchor`, in place of any picker.
    fn open_filter_menu(&mut self, anchor: &str, placement: Placement, items: Vec<Item>) {
        self.search.controls.close();
        self.open_menu(Menu::new(
            MENU_KEY,
            Anchor::Element {
                key: anchor.to_string(),
                placement,
                gap: MENU_GAP,
            },
            items,
        ));
    }

    fn open_sort_menu(&mut self) {
        let Some(on) = self.view.search.as_ref().map(|v| v.sort) else {
            return;
        };
        let items = SearchSort::ALL
            .into_iter()
            .map(|sort| {
                Item::new(
                    format!("search-sort-{}", slug(&format!("{sort:?}"))),
                    sort.label(),
                )
                .checked(sort == on)
                .on(move |s: &mut State, _: &mut Tx| s.search_sort(sort))
            })
            .collect();
        self.open_filter_menu(SORT_KEY, Placement::BottomEnd, items);
    }

    /// A press on a chip: its menu, its picker, or the toggle it is.
    fn chip_pressed(&mut self, kind: FilterKind, tx: &mut Tx) {
        let chip = (self.view.search.as_ref())
            .and_then(|v| v.chips.iter().find(|c| c.kind == kind))
            .cloned();
        let Some(chip) = chip else { return };
        match kind {
            FilterKind::From | FilterKind::In => self.open_search_pick(kind, tx),
            FilterKind::OnlyMine => self.command(Command::SearchOnlyMine(!chip.active)),
            FilterKind::Date | FilterKind::Has => {
                let prefix = if kind == FilterKind::Date {
                    "date"
                } else {
                    "has"
                };
                let mut items: Vec<Item> = chip
                    .choices
                    .into_iter()
                    .map(|c| {
                        let edit = c.edit;
                        Item::new(format!("search-{prefix}-{}", slug(c.label)), c.label)
                            .checked(c.checked)
                            .on(move |s: &mut State, _: &mut Tx| s.search_edit(edit.clone()))
                    })
                    .collect();
                if kind == FilterKind::Date {
                    items.push(Item::separator());
                    let days: [(&str, &str, DayChoice); 3] = [
                        ("on", "On...", DateChoice::On),
                        ("before", "Before...", DateChoice::Before),
                        ("after", "After...", DateChoice::After),
                    ];
                    items.extend(days.map(|(key, label, choice)| {
                        Item::new(format!("search-date-{key}"), label).on(
                            move |s: &mut State, tx: &mut Tx| {
                                s.open_search_calendar(label, choice, tx)
                            },
                        )
                    }));
                }
                self.open_filter_menu(chip_key(kind), Placement::BottomStart, items);
            }
        }
    }
}

/// `label` as part of an element key.
fn slug(label: &str) -> String {
    label.to_lowercase().replace(' ', "-")
}

/// The row under the tabs; `None` on a tab with nothing to filter or order.
pub(super) fn row_of(v: &SearchView, t: &Theme) -> Option<El> {
    let sorted = matches!(v.tab, SearchTab::Messages | SearchTab::Files);
    if v.chips.is_empty() && !sorted {
        return None;
    }
    // One wrapping line: a narrow window takes the sort, still at the right, to its own.
    let mut line = row()
        .key("search-controls")
        .w_full()
        .flex_wrap()
        .gap(SEARCH_CHIP_GAP)
        .center_y()
        .px(CHANNEL_TITLE_INSET)
        .py(SEARCH_CONTROLS_PAD_Y)
        .children(v.chips.iter().map(|c| chip(c, t)));
    if filtered(v) {
        line = line.child(clear_button("search-clear", t));
    }
    if sorted {
        line = line.child(row().grow(1.0).justify_end().child(sort_button(v.sort, t)));
    }
    Some(line)
}

fn words(label: String, weight: f32, color: Color) -> El {
    text(label)
        .font(TextStyle::new(SECONDARY_FONT, weight))
        .color(color)
        .truncate()
        .min_w(0.0)
        .shrink()
        .max_w(SEARCH_CHIP_TEXT_MAX_W)
}

/// A button the size of a chip.
fn pill(key: impl Into<String>, name: String) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(name)
        .h(SEARCH_CHIP_H)
        .radius(SEARCH_CHIP_H / 2.0)
        .gap(SEARCH_CHIP_ICON_GAP)
        .min_w(0.0)
        .center_y()
}

/// One filter: its button and, once set, the x that clears it.
fn chip(c: &FilterChip, t: &Theme) -> El {
    let kind = c.kind;
    let key = chip_key(kind);
    let toggle = kind == FilterKind::OnlyMine;
    let shown = match &c.value {
        Some(value) => format!("{}: {value}", c.label),
        None => c.label.to_string(),
    };
    let name = match (&c.value, toggle) {
        (_, true) => c.label.to_string(),
        (Some(value), false) => format!("{} filter, {value}", c.label),
        (None, false) => format!("{} filter", c.label),
    };
    let clears = c.active && !toggle;
    let ink = if c.active {
        t.text_strong
    } else {
        t.text_secondary
    };
    let mut open = pill(format!("{key}-open"), name)
        .pl(SEARCH_CHIP_PAD_X)
        .pr(if clears {
            SEARCH_CHIP_ICON_GAP
        } else {
            SEARCH_CHIP_PAD_X
        })
        .shrink();
    if toggle {
        open = open.checked(c.active);
        if c.active {
            open = open.child(icon(&icons::CHECK, SEARCH_CHIP_ICON).color(ink));
        }
    }
    open = open.child(words(shown, if c.active { 700.0 } else { 600.0 }, ink));
    if !toggle && !c.active {
        open = open.child(icon(&icons::CHEVRON_DOWN_14, SEARCH_CHIP_ICON).color(ink));
    }
    let mut frame = row()
        .key(key)
        .max_w_full()
        .min_w(0.0)
        .radius(SEARCH_CHIP_H / 2.0)
        .border(
            HAIRLINE,
            if c.active {
                t.accent_blue
            } else {
                t.popup_ring
            },
        )
        .center_y()
        .child(
            clickable(
                open,
                t.hover_pane,
                Some(move |s: &mut State, tx: &mut Tx| s.chip_pressed(kind, tx)),
            )
            .press_on_return(),
        );
    if c.active {
        frame = frame.fill(t.mention_tint);
    }
    if clears {
        let label = format!("Clear {} filter", c.label);
        let x = pill(format!("{key}-clear"), label.clone())
            .help(label)
            .w(SEARCH_CHIP_H)
            .center()
            .child(icon(&icons::CLOSE_11, SEARCH_CHIP_CLOSE_ICON).color(t.text_secondary));
        let clear = Some(move |s: &mut State| s.search_edit(FilterEdit::Clear(kind)));
        frame = frame.child(clickable(x, t.hover_pane, clear).press_on_return());
    }
    frame
}

pub(super) fn clear_button(key: &'static str, t: &Theme) -> El {
    clickable(
        pill(key, "Clear filters".into())
            .px(SEARCH_CHIP_PAD_X)
            .child(words("Clear filters".into(), 600.0, t.link)),
        t.hover_pane,
        Some(|s: &mut State| s.search_clear_filters()),
    )
    .press_on_return()
}

fn sort_button(sort: SearchSort, t: &Theme) -> El {
    let shown = format!("Sort: {}", sort.label());
    clickable(
        pill(SORT_KEY, shown.clone())
            .px(SEARCH_CHIP_PAD_X)
            .child(words(shown, 600.0, t.text_secondary))
            .child(icon(&icons::CHEVRON_DOWN_14, SEARCH_CHIP_ICON).color(t.text_secondary)),
        t.hover_pane,
        Some(|s: &mut State| s.open_sort_menu()),
    )
    .press_on_return()
}
