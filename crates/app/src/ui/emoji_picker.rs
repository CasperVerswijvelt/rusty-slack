//! The emoji picker popover (slack-ui.md "Emoji picker popover"): a search field, a tab row, a
//! grid of sections from `slack_core::emoji_groups` (search results replace them) and a footer
//! with the hovered emoji's `:name:`. A tab scrolls its section to the top. It shows at once and fades out over `Motion::SHORT`.
//! Opened from a message (the toolbar's Add reaction or the add pill) it adds your reaction;
//! opened from a composer it inserts `:name:` at the caret.

use super::{
    Pane, State, clickable::clickable, icons, pane_info, reactions, switcher::appear_now, theme::*,
};
use rune::{
    El, ScrollSpec, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row, text, text_input,
};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{EmojiGroup, emoji_groups, search_emoji};

/// Key of the search field: focused on open.
pub(super) const SEARCH_KEY: &str = "emoji-search";

/// What the picked emoji goes to.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    /// A reaction on message `ts` of `pane`'s list.
    Message { pane: Pane, ts: String },
    /// The caret of `pane`'s composer.
    Composer(Pane),
}

/// The open picker.
pub(super) struct Picker {
    pub target: Target,
    /// Key of the element it hangs from.
    pub anchor: String,
    pub search: TextEdit,
    /// The emoji under the pointer, for the footer.
    pub hovered: Option<String>,
}

impl Picker {
    /// The message the picker is for, in `pane`.
    pub fn is_for(&self, pane: Pane, ts: &str) -> bool {
        matches!(&self.target, Target::Message { pane: p, ts: t } if *p == pane && t == ts)
    }

    /// The message the picker is for, with its pane.
    pub fn message(&self) -> Option<(Pane, &str)> {
        match &self.target {
            Target::Message { pane, ts } => Some((*pane, ts)),
            Target::Composer(_) => None,
        }
    }

    /// The list the picker belongs to.
    pub fn pane(&self) -> Pane {
        match self.target {
            Target::Message { pane, .. } | Target::Composer(pane) => pane,
        }
    }
}

impl State {
    /// Opens the picker with an empty, focused search field.
    pub(super) fn open_picker(&mut self, target: Target, anchor: String, tx: &mut Tx) {
        self.menu = None;
        self.picker = Some(Picker {
            target,
            anchor,
            search: TextEdit::default(),
            hovered: None,
        });
        tx.focus(SEARCH_KEY, true);
    }

    /// Closes the picker; the focus goes back to the composer it belongs to.
    pub(super) fn close_picker(&mut self) {
        if let Some(p) = self.picker.take() {
            self.focus_composer(p.pane());
        }
    }

    /// Picks emoji `name`: a reaction toggle on a message, or `:name:` in a composer.
    fn pick_emoji(&mut self, name: &str) {
        let Some(p) = self.picker.take() else { return };
        let pane = p.pane();
        match p.target {
            Target::Message { ts, .. } => self.toggle_reaction(&ts, name),
            Target::Composer(_) => {
                if let Some(id) = pane_info(&self.view, pane).map(|p| p.id) {
                    self.composer_mut(&id).insert(&format!(":{name}:"));
                    self.draft_edited(&id);
                }
            }
        }
        self.focus_composer(pane);
    }

    /// The pointer entered or left emoji `name`'s cell.
    fn hover_emoji(&mut self, name: &str, on: bool) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        if on {
            p.hovered = Some(name.to_string());
        } else if p.hovered.as_deref() == Some(name) {
            p.hovered = None;
        }
    }

    /// Enter in the search field: the first match.
    fn pick_first(&mut self) {
        let query = self
            .picker
            .as_ref()
            .map(|p| p.search.text.trim().to_string());
        let first = query.filter(|q| !q.is_empty());
        let custom = self.view.custom_emoji.clone();
        if let Some(first) = first.and_then(|q| search_emoji(&q, 1, &custom).into_iter().next()) {
            self.pick_emoji(&first.name);
        }
    }
}

/// The picker and nothing else, while one is open.
pub(super) fn popover(s: &State, t: &Theme) -> Option<El> {
    let p = s.picker.as_ref()?;
    let field = text_input(&p.search, TextStyle::new(PICKER_SEARCH_FONT, 400.0))
        .key(SEARCH_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Search emoji", t.text_tertiary)
        .no_focus_ring()
        .label("Search emoji")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.picker.as_mut().map(|p| &mut p.search)
        }))
        .on_submit(|s: &mut State, _: &mut Tx| s.pick_first());
    let search = row()
        .w_full()
        .h(PICKER_SEARCH_H)
        .px(PICKER_SEARCH_PAD_X)
        .gap(PICKER_SEARCH_PAD_X / 2.0)
        .radius(PICKER_SEARCH_RADIUS)
        .border(z(0.8), t.composer_border)
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .center_y()
        .child(icon(&icons::SEARCH, PICKER_SEARCH_ICON).color(t.text_tertiary))
        .child(field);
    let searching = !p.search.text.trim().is_empty();
    let groups = emoji_groups(&s.view.custom_emoji);
    let tabs = tab_row(&groups, searching, t);
    let cell = |e: &slack_core::EmojiRef| {
        let name = e.name.clone();
        let hover_name = e.name.clone();
        clickable(
            row()
                .key(format!("emoji-{}", e.name))
                .role("button")
                .label(e.name.clone())
                .size(PICKER_CELL_W, PICKER_CELL_H)
                .radius(PICKER_CELL_RADIUS)
                .center()
                .child(reactions::emoji(e, PICKER_EMOJI, t.text_body)),
            t.hover_pane,
            Some(move |s: &mut State| s.pick_emoji(&name)),
        )
        .on_hover_change(move |s: &mut State, on: bool, _: &mut Tx| s.hover_emoji(&hover_name, on))
    };
    let rows_of = |emoji: &[slack_core::EmojiRef], at: &str| {
        emoji
            .chunks(PICKER_COLUMNS)
            .enumerate()
            .map(|(i, chunk)| {
                row()
                    .key(format!("emoji-row-{at}-{i}"))
                    .pb(PICKER_CELL_GAP)
                    .gap(PICKER_CELL_GAP)
                    .children(chunk.iter().map(cell))
            })
            .collect::<Vec<El>>()
    };
    let body = if searching {
        let found = search_emoji(&p.search.text, PICKER_LIMIT, &s.view.custom_emoji);
        if found.is_empty() {
            None
        } else {
            Some(col().children(rows_of(&found, "found")))
        }
    } else {
        Some(col().children(groups.iter().enumerate().map(|(i, g)| {
            col()
                .child(
                    row()
                        .key(section_key(i))
                        .w_full()
                        .h(PICKER_HEADER_H)
                        .center_y()
                        .child(
                            text(g.name)
                                .font(TextStyle::new(PICKER_HEADER_FONT, 700.0))
                                .color(t.text_secondary),
                        ),
                )
                .children(rows_of(&g.emoji, &i.to_string()))
        })))
    };
    let grid = match body {
        None => col().w_full().grow(1.0).center().child(
            text("No emoji found")
                .font(TextStyle::new(PICKER_SEARCH_FONT, 400.0))
                .color(t.text_tertiary),
        ),
        Some(body) => col()
            .key(GRID_KEY)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pl(PICKER_GRID_PAD_L)
            .scroll(ScrollSpec::default())
            .child(body),
    };
    let footer = footer(p, &s.view.custom_emoji, t);
    let surface = col()
        .key("emoji-picker")
        .role("dialog")
        .label("Emoji picker")
        .w(PICKER_W)
        .h(PICKER_H + PICKER_FOOTER_H)
        .radius(PICKER_RADIUS)
        .fill(t.pane_bg_raised)
        .border(z(0.8), t.popup_ring)
        .child(
            col()
                .w_full()
                .px(PICKER_PAD_X)
                .pt(PICKER_PAD_TOP)
                .pb(PICKER_PAD_BOTTOM)
                .child(search),
        )
        .child(tabs)
        .child(grid)
        .child(footer)
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.close_picker());
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(z(4.0))
        .apply(surface, &p.anchor);
    Some(appear_now(placed))
}

/// Key of the scrolling grid.
const GRID_KEY: &str = "emoji-grid";

fn section_key(i: usize) -> String {
    format!("emoji-section-{i}")
}

/// Where section `at` starts in the grid's content: every section is a header and its rows,
/// each row a cell plus the gap below.
fn section_offset(groups: &[EmojiGroup], at: usize) -> f32 {
    groups[..at]
        .iter()
        .map(|g| {
            PICKER_HEADER_H
                + g.emoji.len().div_ceil(PICKER_COLUMNS) as f32 * (PICKER_CELL_H + PICKER_CELL_GAP)
        })
        .sum()
}

/// One tab per section. While searching they are disabled: the results replace the sections.
fn tab_row(groups: &[EmojiGroup], searching: bool, t: &Theme) -> El {
    row()
        .key("emoji-tabs")
        .w_full()
        .h(PICKER_TAB_H)
        .px(PICKER_PAD_X)
        .center_y()
        .children(groups.iter().enumerate().map(|(i, g)| {
            let jump = (!searching).then(|| {
                let y = section_offset(groups, i);
                move |_: &mut State, tx: &mut Tx| tx.scroll_to_y(GRID_KEY, y)
            });
            clickable(
                row()
                    .key(format!("emoji-tab-{i}"))
                    .role("button")
                    .label(g.name)
                    .size(PICKER_TAB_W, PICKER_TAB_H)
                    .radius(PICKER_CELL_RADIUS)
                    .center()
                    .child(
                        text(g.icon)
                            .font(TextStyle::new(PICKER_TAB_ICON, 400.0))
                            .color(t.text_body),
                    ),
                t.hover_pane,
                jump,
            )
        }))
}

/// The hovered emoji and its `:name:`; empty until one is hovered.
fn footer(p: &Picker, custom: &slack_core::CustomEmoji, t: &Theme) -> El {
    let bar = row()
        .key("emoji-footer")
        .w_full()
        .h(PICKER_FOOTER_H)
        .px(PICKER_PAD_X)
        .gap(PICKER_SEARCH_PAD_X)
        .center_y()
        .border_sides([z(0.8), 0.0, 0.0, 0.0], t.divider);
    let Some(name) = &p.hovered else { return bar };
    let shown = search_emoji(name, 1, custom)
        .into_iter()
        .find(|e| &e.name == name);
    let glyph = shown.map(|e| reactions::emoji(&e, PICKER_FOOTER_EMOJI, t.text_body));
    bar.children(glyph).child(
        text(format!(":{name}:"))
            .key("emoji-footer-name")
            .font(TextStyle::new(PICKER_SEARCH_FONT, 400.0))
            .color(t.text_secondary),
    )
}
