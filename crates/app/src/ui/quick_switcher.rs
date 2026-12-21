//! The Cmd+K quick switcher: Slack's "Jump to..." modal, top-centre. What it lists and how it
//! ranks is `slack_core::jump_results`; this draws the rows and moves the selection. It shows at
//! once and fades out over `Motion::SHORT`, like every popover.

use super::{Pane, State, avatar, bounds, clickable::clickable, icons, modal, theme::*};
use rune::{
    Color, El, Key, KeyEvent, Mods, Span, TextEdit, TextStyle, Tx, col, edit_access_opt, el, icon,
    rich, row, text, text_input,
};
use slack_core::{Command, JUMP_LIMIT, JumpItem, JumpKind, JumpRow, jump_results};

/// Key of the query field: focused on open.
pub(super) const INPUT_KEY: &str = "quick-switcher-input";

/// The modal's width in points (Slack's 560).
const W: f32 = 560.0;
const TOP: f32 = 96.0;
const RADIUS: f32 = 10.0;
const FIELD_H: f32 = 56.0;
const FIELD_FONT: f32 = 17.0;
const ROW_H: f32 = 40.0;
const ROW_FONT: f32 = 15.0;
const ROW_RADIUS: f32 = 6.0;
pub(super) const GLYPH: f32 = 24.0;
/// The channel and lock glyphs, centred in the `GLYPH` cell.
const MARK: f32 = 16.0;
const PAD: f32 = 12.0;

/// The open switcher.
pub(super) struct Jump {
    query: TextEdit,
    selected: usize,
    /// The pane whose composer had focus when it opened: it gets the focus back.
    from: Pane,
}

impl Jump {
    /// The selected row, kept inside `n` rows (the one place the index is clamped).
    fn selected_in(&self, n: usize) -> usize {
        self.selected.min(n.saturating_sub(1))
    }
}

impl State {
    /// Opens the switcher with an empty, focused field (Cmd+K).
    pub(super) fn open_switcher(&mut self, tx: &mut Tx) {
        let Some(from) = self.begin_modal() else {
            return;
        };
        self.jump = Some(Jump {
            query: TextEdit::default(),
            selected: 0,
            from,
        });
        tx.focus(INPUT_KEY, true);
    }

    /// Closes the switcher; the focus goes back to the composer it came from.
    fn close_switcher(&mut self) {
        if let Some(j) = self.jump.take() {
            self.restore_focus(j.from);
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
    fn jump_move(&mut self, down: bool, tx: &mut Tx) {
        let rows = self.jump_rows();
        let n = rows.len();
        if let (Some(j), true) = (&mut self.jump, n > 0) {
            let at = j.selected_in(n);
            j.selected = if down { (at + 1) % n } else { (at + n - 1) % n };
            // The selected row stays in view when the list scrolls.
            tx.scroll_into_view(format!("jump-{}", rows[j.selected].item.id));
        }
    }

    /// Opens conversation `id` and closes the switcher. On the open conversation nothing else
    /// refocuses, so the composer gets the focus back; another conversation focuses its own.
    fn jump_to(&mut self, id: String) {
        let same = self.view.selected.as_deref() == Some(id.as_str());
        if same {
            self.close_switcher();
        } else {
            self.jump = None;
        }
        self.command(Command::OpenChannel(id));
    }

    /// Enter: the selected row.
    fn jump_enter(&mut self) {
        let rows = self.jump_rows();
        let i = self.jump.as_ref().map_or(0, |j| j.selected_in(rows.len()));
        if let Some(r) = rows.into_iter().nth(i) {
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
    let selected = j.selected_in(rows.len());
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
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down => s.jump_move(true, tx),
                Key::Up => s.jump_move(false, tx),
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
        // Inside the header: the modal's own edge clips anything outside it.
        .focus_visible_within_ring(z(1.5), -z(1.5), t.accent_blue)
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
    let surface = bounds::surface(col().key("quick-switcher"))
        .role("dialog")
        .label("Jump to")
        .w(W)
        .radius(RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(header)
        .child(el().w_full().h(1.0).fill(t.divider))
        .child(bounds::scrolling(
            col().w_full().px(PAD / 2.0).py(PAD / 2.0).child(list),
        ));
    Some(modal::layer(
        "quick-switcher-scrim",
        Some(TOP),
        t,
        surface,
        |s| s.close_switcher(),
    ))
}

fn result_row(s: &State, t: &Theme, r: &JumpRow, selected: bool) -> El {
    let (ink, fill) = if selected {
        (Color::WHITE, t.accent_blue)
    } else {
        (t.text_secondary, Color::TRANSPARENT)
    };
    // A match is bold and, off the selected row, in the stronger ink.
    let hit = if selected { ink } else { t.text_strong };
    let glyph = item_glyph(
        s,
        t,
        &r.item,
        ink,
        if selected { t.accent_blue } else { t.pane_bg },
    );
    let label = r.item.label.as_str();
    let byte = |ci: usize| label.char_indices().nth(ci).map_or(label.len(), |(b, _)| b);
    let spans: Vec<Span> = r
        .matched
        .iter()
        .map(|&ci| Span::new(byte(ci), byte(ci + 1)).bold().color(hit))
        .collect();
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
                .font(TextStyle::new(ROW_FONT, 400.0))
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

/// The icon cell of a conversation: `#`, a lock, or the avatar with its presence dot. `ink` draws
/// the marks; `ring` is the row colour under the dot.
pub(super) fn item_glyph(s: &State, t: &Theme, item: &JumpItem, ink: Color, ring: Color) -> El {
    match item.kind {
        JumpKind::Channel => text("#").font(TextStyle::new(MARK, 400.0)).color(ink),
        JumpKind::PrivateChannel => icon(&icons::LOCK, MARK).color(ink),
        JumpKind::Dm | JumpKind::GroupDm => {
            let tile = avatar::tile(
                s,
                item.avatar.as_ref(),
                item.tile.clone(),
                GLYPH,
                z(3.0),
                11.0,
                (t.badge_text, t.badge_bg),
            );
            let d = avatar::Dot {
                size: PRESENCE_DOT_LARGE,
                ring: 0.0,
                ring_color: ring,
                away_ink: ink,
            };
            avatar::with_presence(
                &format!("jump-{}", item.id),
                tile,
                GLYPH,
                item.presence,
                d,
                t,
            )
        }
    }
}
