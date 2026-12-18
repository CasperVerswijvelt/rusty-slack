//! The emoji picker popover (slack-ui.md "Emoji picker popover"): a search field over a grid of
//! results from `slack_core::search_emoji`. It shows at once and fades out over `Motion::SHORT`.
//! Opened from a message (the toolbar's Add reaction or the add pill) it adds your reaction;
//! opened from a composer it inserts `:name:` at the caret.

use super::{
    Pane, State, clickable::clickable, icons, pane_info, reactions, switcher::appear_now, theme::*,
};
use rune::{
    El, ScrollSpec, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon, row, text, text_input,
};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::search_emoji;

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
    let found = search_emoji(&p.search.text, PICKER_LIMIT, &s.view.custom_emoji);
    let grid = if found.is_empty() {
        col().w_full().grow(1.0).center().child(
            text("No emoji found")
                .font(TextStyle::new(PICKER_SEARCH_FONT, 400.0))
                .color(t.text_tertiary),
        )
    } else {
        let rows = found.chunks(PICKER_COLUMNS).enumerate().map(|(i, chunk)| {
            row()
                .key(format!("emoji-row-{i}"))
                .gap(PICKER_CELL_GAP)
                .children(chunk.iter().map(|e| {
                    let name = e.name.clone();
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
                }))
        });
        col()
            .key("emoji-grid")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .pl(PICKER_GRID_PAD_L)
            .gap(PICKER_CELL_GAP)
            .scroll(ScrollSpec::default())
            .child(col().gap(PICKER_CELL_GAP).children(rows))
    };
    let surface = col()
        .key("emoji-picker")
        .role("dialog")
        .label("Emoji picker")
        .w(PICKER_W)
        .h(PICKER_H)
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
        .child(grid)
        .child(el().h(PICKER_CELL_GAP))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.close_picker());
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(z(4.0))
        .apply(surface, &p.anchor);
    Some(appear_now(placed))
}
