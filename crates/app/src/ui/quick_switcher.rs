//! The Cmd+K quick switcher: Slack's "Jump to..." modal, top-centre. What it lists and how it
//! ranks is `slack_core::jump_results`; this draws the rows and moves the selection. It shows at
//! once and fades out over `Motion::SHORT`, like every popover.

use super::{State, avatar, clickable::clickable, icons, switcher::appear_now, theme::*};
use rune::{
    Color, El, Key, KeyEvent, Mods, Span, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon,
    rich, row, text, text_input,
};
use slack_core::{Command, JUMP_LIMIT, JumpKind, JumpRow, initial, jump_results};

/// Key of the query field: focused on open.
pub(super) const INPUT_KEY: &str = "quick-switcher-input";

/// The modal's width in points (Slack's 560).
const W: f32 = 560.0;
const TOP: f32 = 96.0;
const RADIUS: f32 = 10.0;
const FIELD_H: f32 = 52.0;
const FIELD_FONT: f32 = 17.0;
const ROW_H: f32 = 34.0;
const ROW_FONT: f32 = 15.0;
const ROW_RADIUS: f32 = 6.0;
const GLYPH: f32 = 22.0;
const PAD: f32 = 12.0;

/// The open switcher.
pub(super) struct Jump {
    query: TextEdit,
    selected: usize,
}

impl State {
    /// Opens the switcher with an empty, focused field (Cmd+K).
    pub(super) fn open_switcher(&mut self, tx: &mut Tx) {
        if self.jump.is_some() {
            return;
        }
        self.menu = None;
        self.picker = None;
        for c in self.composers.values_mut() {
            c.focused = false;
        }
        self.jump = Some(Jump {
            query: TextEdit::default(),
            selected: 0,
        });
        tx.focus(INPUT_KEY, true);
    }

    /// Closes the switcher; the focus goes back to the composer.
    fn close_switcher(&mut self) {
        if self.jump.take().is_some() {
            self.focus_composer(super::Pane::Channel);
        }
    }

    fn jump_rows(&self) -> Vec<JumpRow> {
        let query = self.jump.as_ref().map_or("", |j| j.query.text.as_str());
        jump_results(
            query,
            &self.view.jump_items(),
            &self.view.recents,
            JUMP_LIMIT,
        )
    }

    /// Up or Down: moves the selection, wrapping.
    fn jump_move(&mut self, down: bool) {
        let n = self.jump_rows().len();
        if let (Some(j), true) = (&mut self.jump, n > 0) {
            j.selected = if down {
                (j.selected + 1) % n
            } else {
                (j.selected + n - 1) % n
            };
        }
    }

    /// Opens conversation `id` and closes the switcher.
    fn jump_to(&mut self, id: String) {
        self.jump = None;
        self.command(Command::OpenChannel(id));
    }

    /// Enter: the selected row.
    fn jump_enter(&mut self) {
        let i = self.jump.as_ref().map_or(0, |j| j.selected);
        if let Some(r) = self.jump_rows().into_iter().nth(i) {
            self.jump_to(r.item.id);
        }
    }

    /// The query changed: the first result is selected again.
    fn jump_query_changed(&mut self) {
        if let Some(j) = &mut self.jump {
            j.selected = 0;
        }
    }
}

/// The modal and its scrim, while open.
pub(super) fn modal(s: &State, t: &Theme) -> Option<El> {
    let j = s.jump.as_ref()?;
    let rows = s.jump_rows();
    let selected = j.selected.min(rows.len().saturating_sub(1));
    let field = text_input(&j.query, TextStyle::new(FIELD_FONT, 400.0))
        .key(INPUT_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Jump to...", t.text_tertiary)
        .no_focus_ring()
        .label("Jump to")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.jump.as_mut().map(|j| &mut j.query)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.jump_query_changed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down => s.jump_move(true),
                Key::Up => s.jump_move(false),
                Key::Escape => s.close_switcher(),
                _ => return false,
            }
            true
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.jump_enter());
    let header = row()
        .w_full()
        .h(FIELD_H)
        .px(PAD + 4.0)
        .gap(PAD)
        .center_y()
        .child(icon(&icons::SEARCH, GLYPH - 4.0).color(t.text_tertiary))
        .child(field);
    let list = if rows.is_empty() {
        col().w_full().h(ROW_H).center().child(
            text("No matches")
                .font(TextStyle::new(ROW_FONT, 400.0))
                .color(t.text_tertiary),
        )
    } else {
        col().w_full().children(
            rows.iter()
                .enumerate()
                .map(|(i, r)| result_row(s, t, r, i == selected)),
        )
    };
    let surface = col()
        .key("quick-switcher")
        .role("dialog")
        .label("Jump to")
        .w(W)
        .radius(RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .child(header)
        .child(el().w_full().h(1.0).fill(t.divider))
        .child(col().w_full().px(PAD / 2.0).py(PAD / 2.0).child(list))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.close_switcher());
    let layer = col()
        .key("quick-switcher-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .pt(TOP)
        .fill(t.scrim)
        .child(surface);
    Some(appear_now(layer))
}

fn result_row(s: &State, t: &Theme, r: &JumpRow, selected: bool) -> El {
    let (ink, fill) = if selected {
        (Color::WHITE, t.accent_blue)
    } else {
        (t.text_body, Color::TRANSPARENT)
    };
    let glyph = match r.item.kind {
        JumpKind::Channel => text("#").font(TextStyle::new(ROW_FONT, 400.0)).color(ink),
        JumpKind::PrivateChannel => icon(&icons::LOCK, GLYPH - 8.0).color(ink),
        JumpKind::Dm | JumpKind::GroupDm => avatar::tile(
            s,
            r.item.avatar.as_ref(),
            initial(&r.item.label),
            GLYPH,
            4.0,
            11.0,
            (t.badge_text, t.badge_bg),
        ),
    };
    // Matched characters are bold; an unread conversation is bold throughout.
    let label = r.item.label.as_str();
    let byte = |ci: usize| label.char_indices().nth(ci).map_or(label.len(), |(b, _)| b);
    let spans: Vec<Span> = r
        .matched
        .iter()
        .map(|&ci| Span::new(byte(ci), byte(ci + 1)).bold())
        .collect();
    let weight = if r.item.unread { 700.0 } else { 400.0 };
    let id = r.item.id.clone();
    let line = row()
        .key(format!("jump-{}", r.item.id))
        .role("button")
        .label(r.item.label.clone())
        .w_full()
        .h(ROW_H)
        .px(PAD)
        .gap(PAD - 2.0)
        .radius(ROW_RADIUS)
        .fill(fill)
        .center_y()
        .child(row().w(GLYPH).center().child(glyph))
        .child(
            rich(label.to_string(), spans)
                .font(TextStyle::new(ROW_FONT, weight))
                .color(ink)
                .truncate(),
        );
    let hover = if selected {
        Color::TRANSPARENT
    } else {
        t.hover_pane
    };
    clickable(
        line,
        hover,
        Some(move |s: &mut State| s.jump_to(id.clone())),
    )
}
