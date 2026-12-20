//! The forward modal (F, the toolbar's Forward, More > Forward message; slack-ui.md "Forward
//! modal"): one destination picked from the conversations core lists (`Command::ForwardQuery`
//! answers in `ViewState::forward_targets`), an optional note and a preview card of the message.
//! Forward sends `Command::ForwardMessage` and closes. It shows at once and fades out over
//! `Motion::SHORT`, like every modal.

use super::{
    Pane, State, attachments, avatar, clickable::clickable, icons, modal, switcher::appear_now,
    theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, auto_grow, col, edit_access_opt, el, icon,
    row, spacer, text, text_input,
};
use slack_core::{Command, ForwardTarget, JumpKind, MessageRow};

/// Key of the destination field: focused on open.
pub(super) const DEST_KEY: &str = "forward-to";
const NOTE_KEY: &str = "forward-note";
const SEND_KEY: &str = "forward-send";

/// Pixels at 100% (slack-ui.md "Forward modal").
const MODAL_WIDTH: f32 = 520.0;
const FIELD_H: f32 = 44.0;
const FIELD_RADIUS: f32 = 8.0;
const FIELD_INSET: f32 = 12.0;
const NOTE_MIN_H: f32 = 72.0;
const CHIP_H: f32 = 28.0;
const CHIP_AVATAR: f32 = 20.0;
const ROW_H: f32 = 40.0;
const ROW_AVATAR: f32 = 28.0;
const ROWS_SHOWN: usize = 5;
const TEXT_SIZE: f32 = 15.0;

/// The open modal.
pub(super) struct Forward {
    channel: String,
    ts: String,
    message: MessageRow,
    /// "#general": the preview's "Posted in" line.
    place: String,
    dest: TextEdit,
    chosen: Option<ForwardTarget>,
    /// The highlighted row of the dropdown.
    selected: usize,
    note: TextEdit,
    /// The pane whose composer had the focus: it gets it back on close.
    from: Pane,
}

impl State {
    /// F, the toolbar's Forward and More > Forward message: opens the modal for message `ts` of
    /// `pane`, the destination field focused and the recents listed. Nothing opens over a modal.
    pub(super) fn open_forward(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        let Some(message) = self.message_in(pane, ts).cloned() else {
            return;
        };
        let Some(channel) = self.pane_channel(pane).map(str::to_string) else {
            return;
        };
        let Some(from) = self.begin_modal() else {
            return;
        };
        self.forward = Some(Forward {
            channel,
            ts: ts.to_string(),
            message,
            place: self.view.channel_title.clone(),
            dest: TextEdit::default(),
            chosen: None,
            selected: 0,
            note: TextEdit::default(),
            from,
        });
        self.command(Command::ForwardQuery {
            text: String::new(),
        });
        tx.focus(DEST_KEY, true);
    }

    /// Closes the modal; the focus goes back to the composer it came from.
    pub(super) fn close_forward(&mut self) {
        if let Some(f) = self.forward.take() {
            self.focus_composer(f.from);
        }
    }

    /// The rows the dropdown lists: while no destination is picked.
    fn forward_rows(&self) -> &[ForwardTarget] {
        let shown = self.forward.as_ref().is_some_and(|f| f.chosen.is_none());
        if !shown {
            return &[];
        }
        let all = &self.view.forward_targets;
        &all[..all.len().min(ROWS_SHOWN)]
    }

    /// The destination text changed: asks core for the matches, the first one highlighted.
    fn forward_query_changed(&mut self) {
        let Some(f) = &mut self.forward else {
            return;
        };
        f.selected = 0;
        let text = f.dest.text.clone();
        self.command(Command::ForwardQuery { text });
    }

    fn forward_move(&mut self, down: bool) {
        let count = self.forward_rows().len();
        if let (Some(f), true) = (&mut self.forward, count > 0) {
            let at = f.selected.min(count - 1);
            f.selected = if down {
                (at + 1) % count
            } else {
                (at + count - 1) % count
            };
        }
    }

    /// Picks `target` as the destination: a chip, and the note gets the focus.
    fn forward_pick(&mut self, target: ForwardTarget, tx: &mut Tx) {
        if let Some(f) = &mut self.forward {
            f.dest.clear();
            f.chosen = Some(target);
        }
        tx.focus(NOTE_KEY, true);
    }

    /// The chip's X: back to the field, the recents listed again.
    fn forward_unpick(&mut self, tx: &mut Tx) {
        if let Some(f) = &mut self.forward {
            f.chosen = None;
            f.selected = 0;
        }
        self.command(Command::ForwardQuery {
            text: String::new(),
        });
        tx.focus(DEST_KEY, true);
    }

    /// Enter in the destination field: picks the highlighted row.
    fn forward_enter(&mut self, tx: &mut Tx) {
        let pick = {
            let rows = self.forward_rows();
            let at = self.forward.as_ref().map_or(0, |f| f.selected);
            rows.get(at.min(rows.len().saturating_sub(1))).cloned()
        };
        if let Some(target) = pick {
            self.forward_pick(target, tx);
        }
    }

    /// Forward, or Enter in the note: sends the message and closes. Nothing without a destination.
    fn forward_send(&mut self) {
        let Some(f) = self.forward.as_ref() else {
            return;
        };
        let Some(to) = f.chosen.as_ref().map(|t| t.id.clone()) else {
            return;
        };
        let cmd = Command::ForwardMessage {
            channel: f.channel.clone(),
            ts: f.ts.clone(),
            to,
            note: f.note.text.trim().to_string(),
        };
        self.command(cmd);
        self.close_forward();
    }
}

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let f = s.forward.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Forward this message")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(
            clickable(
                row()
                    .key("forward-close")
                    .role("button")
                    .label("Cancel")
                    .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                    .radius(TOOLBAR_BUTTON_RADIUS)
                    .center()
                    .child(icon(&icons::CLOSE, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
                t.hover_pane,
                Some(|s: &mut State| s.close_forward()),
            )
            .focusable(false),
        );
    let dest = match &f.chosen {
        Some(c) => chip(s, c, t),
        None => dest_input(f, t),
    };
    let dest_box = row()
        .key("forward-box")
        .w_full()
        .h(FIELD_H)
        .px(FIELD_INSET)
        .radius(FIELD_RADIUS)
        .border(z(0.8), t.composer_border)
        .center_y()
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .child(dest);
    // The dropdown hangs under the box, over what follows.
    let field = col()
        .w_full()
        .child(dest_box)
        .children(dropdown(s, t).map(|d| {
            d.raise()
                .pin(Some(0.0), Some(FIELD_H + 4.0), Some(0.0), None)
        }));
    let note = text_input(&f.note, TextStyle::new(TEXT_SIZE, 400.0))
        .key(NOTE_KEY)
        .color(t.text_body)
        .placeholder("Add a message, if you'd like.", t.text_tertiary)
        .no_focus_ring()
        .label("Message")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.forward.as_mut().map(|f| &mut f.note)
        }))
        .on_key_preview(esc_closes)
        .on_submit(|s: &mut State, _: &mut Tx| s.forward_send());
    let note = col()
        .w_full()
        .min_h(NOTE_MIN_H)
        .px(FIELD_INSET)
        .py(10.0)
        .radius(FIELD_RADIUS)
        .border(z(0.8), t.composer_border)
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .child(auto_grow(note, 3, 8));
    let preview = col()
        .w_full()
        .py(12.0)
        .child(attachments::forward_preview(s, &f.message, &f.place, t));
    let send = f
        .chosen
        .is_some()
        .then_some(|s: &mut State, _: &mut Tx| s.forward_send());
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .child(spacer())
        .child(modal::button(
            "forward-cancel",
            "Cancel",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.close_forward(),
        ))
        .child(modal::button_opt(
            SEND_KEY,
            "Forward",
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            send,
        ));
    let surface = col()
        .key("forward-modal")
        .role("dialog")
        .label("Forward this message")
        .w(MODAL_WIDTH)
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .px(MODAL_PAD_X)
        .pt(MODAL_TITLE_TOP)
        .pb(MODAL_FOOTER_PAD_Y)
        .gap(z(12.0))
        .child(title)
        .child(field)
        .child(note)
        .child(preview)
        .child(footer)
        // Esc and a press outside cancel.
        .modal(true, |s: &mut State| s.close_forward());
    let layer = col()
        .key("forward-scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(t.scrim)
        .child(surface);
    Some(appear_now(layer))
}

/// Esc closes the modal from either field.
fn esc_closes(s: &mut State, ev: &KeyEvent, _: &mut Tx) -> bool {
    if ev.key == Key::Escape && ev.mods == Mods::NONE {
        s.close_forward();
        return true;
    }
    false
}

fn dest_input(f: &Forward, t: &Theme) -> El {
    text_input(&f.dest, TextStyle::new(TEXT_SIZE, 400.0))
        .key(DEST_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Add a channel, person, or group", t.text_tertiary)
        .no_focus_ring()
        .label("Forward to")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.forward.as_mut().map(|f| &mut f.dest)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| s.forward_query_changed())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods == Mods::NONE {
                match ev.key {
                    Key::Down => return s.forward_arrow(true),
                    Key::Up => return s.forward_arrow(false),
                    _ => {}
                }
            }
            esc_closes(s, ev, tx)
        })
        .on_submit(|s: &mut State, tx: &mut Tx| s.forward_enter(tx))
}

impl State {
    fn forward_arrow(&mut self, down: bool) -> bool {
        self.forward_move(down);
        true
    }
}

/// The picked destination: its tile and name, and a remove button.
fn chip(s: &State, c: &ForwardTarget, t: &Theme) -> El {
    row()
        .key("forward-chip")
        .h(CHIP_H)
        .pl(z(2.0))
        .pr(z(6.0))
        .gap(z(6.0))
        .radius(4.0)
        .fill(t.tile_bg)
        .center_y()
        .child(tile(s, c, CHIP_AVATAR, t))
        .child(
            text(c.label.clone())
                .font(TextStyle::new(TEXT_SIZE, 600.0))
                .color(t.text_strong),
        )
        .child(
            clickable(
                row()
                    .key("forward-chip-remove")
                    .role("button")
                    .label(format!("Remove {}", c.label))
                    .size(z(16.0), z(16.0))
                    .radius(z(8.0))
                    .center()
                    .child(icon(&icons::CLOSE, z(9.0)).color(t.text_secondary)),
                t.hover_pane,
                Some(|s: &mut State, tx: &mut Tx| s.forward_unpick(tx)),
            )
            .focusable(false),
        )
}

/// A destination's mark, as the quick switcher draws it: `#` for a public channel, a lock for a
/// private one, the picture (or tile text) for a person or a group.
fn tile(s: &State, c: &ForwardTarget, size: f32, t: &Theme) -> El {
    let mark = |key: &str, inner: El| {
        row()
            .key(format!("{key}-{}", c.id))
            .size(size, size)
            .center()
            .child(inner)
    };
    match c.kind {
        JumpKind::Channel => mark(
            "forward-hash",
            text("#")
                .font(TextStyle::new(size * 0.8, 400.0))
                .color(t.text_secondary),
        ),
        JumpKind::PrivateChannel => mark(
            "forward-lock",
            icon(&icons::LOCK, size * 0.8).color(t.text_secondary),
        ),
        JumpKind::Dm | JumpKind::GroupDm => avatar::tile(
            s,
            c.avatar.as_ref(),
            c.tile.clone(),
            size,
            4.0,
            SECONDARY_FONT,
            (t.badge_text, t.badge_bg),
        ),
    }
}

/// The matches under the destination box, while nothing is picked.
fn dropdown(s: &State, t: &Theme) -> Option<El> {
    let rows = s.forward_rows();
    if rows.is_empty() {
        return None;
    }
    let selected = s
        .forward
        .as_ref()
        .map_or(0, |f| f.selected.min(rows.len() - 1));
    let mut surface = col()
        .key("forward-dropdown")
        .role("listbox")
        .label("Destinations")
        .w_full()
        .padding(MENU_PAD)
        .radius(SEARCH_DROPDOWN_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(6.0, 18.0, t.modal_shadow);
    for (i, target) in rows.iter().enumerate() {
        let mut line = row()
            .key(format!("forward-target-{}", target.id))
            .role("option")
            .label(target.label.clone())
            .w_full()
            .h(ROW_H)
            .px(MENU_ITEM_PAD_X)
            .gap(z(10.0))
            .radius(MENU_ITEM_RADIUS)
            .center_y()
            .child(tile(s, target, ROW_AVATAR, t))
            .child(
                text(target.label.clone())
                    .font(TextStyle::new(TEXT_SIZE, 700.0))
                    .color(t.text_strong)
                    .truncate(),
            )
            .child(el().grow(1.0));
        if i == selected {
            line = line.fill(t.hover_pane);
        }
        let hover = if i == selected {
            rune::Color::TRANSPARENT
        } else {
            t.hover_pane
        };
        let target = target.clone();
        // Not focusable: a press must not take the focus from the field.
        surface = surface.child(
            clickable(
                line,
                hover,
                Some(move |s: &mut State, tx: &mut Tx| s.forward_pick(target.clone(), tx)),
            )
            .focusable(false),
        );
    }
    Some(appear_now(surface))
}
