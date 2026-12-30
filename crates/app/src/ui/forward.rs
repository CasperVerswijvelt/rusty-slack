//! The forward modal (F, the toolbar's Forward, More > Forward message; slack-ui.md "Forward
//! modal"): one destination picked from the conversations core lists (`ShareCommand::Query`
//! answers in `ViewState::forward_targets`), an optional note and a preview card of the message.
//! Forward sends `ShareCommand::Message` and closes. The same dialog shares a listed file or
//! link ([`Subject::Link`], `ShareCommand::Link`). It shows at once and fades out over
//! `Motion::SHORT`, like every modal.

use super::announce::say;
use super::edit_flow::Return;
use super::pick_list::{self, CHIP_AVATAR, ROW_AVATAR, TEXT_SIZE};
use super::{
    Pane, Slot, State, attachments, icons, list_counts, modal, switcher::appear_now, theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, auto_grow, col, edit_access_opt, el, row,
    spacer, text, text_input,
};
use slack_core::{Command, ForwardTarget, MessageRow, ShareCommand};
use slack_core::{chosen_said, recipient_said};

/// Key of the destination field: focused on open.
pub(super) const DEST_KEY: &str = "forward-to";
const NOTE_KEY: &str = "forward-note";
const SEND_KEY: &str = "forward-send";

/// Pixels at 100% (slack-ui.md "Forward modal").
const MODAL_WIDTH: f32 = 520.0;
const FIELD_RADIUS: f32 = 8.0;
const FIELD_INSET: f32 = 12.0;
const NOTE_MIN_H: f32 = 72.0;
const ROWS_SHOWN: usize = 5;

/// What the modal sends.
enum Subject {
    Message {
        channel: String,
        ts: String,
        message: Box<MessageRow>,
        /// "#general": the preview's "Posted in" line.
        place: String,
    },
    /// A file's page or a link, from a list.
    Link {
        title: String,
        url: String,
        name: String,
    },
}

impl Subject {
    fn title(&self) -> &str {
        match self {
            Subject::Message { .. } => "Forward message",
            Subject::Link { title, .. } => title,
        }
    }

    fn verb(&self) -> &'static str {
        match self {
            Subject::Message { .. } => "Forward",
            Subject::Link { .. } => "Share",
        }
    }
}

/// The open modal.
pub(super) struct Forward {
    subject: Subject,
    dest: TextEdit,
    chosen: Option<ForwardTarget>,
    /// The highlighted row of the dropdown.
    selected: usize,
    note: TextEdit,
    /// The field that had the focus: it gets it back on close,
    from: Return,
    /// unless it was opened from a list: then the row of this key does.
    row: Option<String>,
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
        let subject = Subject::Message {
            channel,
            ts: ts.to_string(),
            message: Box::new(message),
            place: match pane.slot {
                Slot::Channel | Slot::Thread => self.conv(pane).channel_title.clone(),
                Slot::Card(id) => (self.card_item(&self.win_ui(pane.win).view, id))
                    .map_or_else(String::new, |i| i.title.clone()),
            },
        };
        self.open_share_dialog(subject, None, tx);
    }

    /// Share on a listed file or link: the same modal, sending `url`. The focus returns to the
    /// row keyed `row`.
    pub(super) fn open_share(
        &mut self,
        title: &str,
        url: String,
        name: String,
        row: String,
        tx: &mut Tx,
    ) {
        let subject = Subject::Link {
            title: title.to_string(),
            url,
            name,
        };
        self.open_share_dialog(subject, Some(row), tx);
    }

    fn open_share_dialog(&mut self, subject: Subject, row: Option<String>, tx: &mut Tx) {
        let Some(from) = self.begin_modal() else {
            return;
        };
        self.forward = Some(Forward {
            subject,
            dest: TextEdit::default(),
            chosen: None,
            selected: 0,
            note: TextEdit::default(),
            from,
            row,
        });
        self.command(Command::Share(ShareCommand::Open));
        tx.focus(DEST_KEY, true);
    }

    /// Closes the modal; the focus goes back to the row or the field it came from.
    pub(super) fn close_forward(&mut self, tx: &mut Tx) {
        if let Some(f) = self.forward.take() {
            match f.row {
                Some(row) => tx.focus(row, tx.focus_visible()),
                None => self.restore_focus(f.from),
            }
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

    pub(super) fn forward_listed(&self) -> Option<(usize, bool)> {
        let f = self.forward.as_ref()?;
        (f.dest.focused && f.chosen.is_none()).then(|| (self.forward_rows().len(), false))
    }

    /// The destination text changed: asks core for the matches, the first one highlighted.
    fn forward_query_changed(&mut self) {
        let Some(f) = &mut self.forward else {
            return;
        };
        f.selected = 0;
        let text = f.dest.text.clone();
        self.command(Command::Share(ShareCommand::Query { text }));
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
            // The focus moves to the note, whose name says nothing of the choice.
            say(chosen_said(&target.label), tx);
            f.dest.clear();
            f.chosen = Some(target);
        }
        tx.focus(NOTE_KEY, true);
    }

    /// The chip's X: back to the field, the recents listed again.
    fn forward_unpick(&mut self, tx: &mut Tx) {
        if let Some(f) = &mut self.forward {
            if let Some(t) = f.chosen.take() {
                say(recipient_said(&t.label, false), tx);
            }
            f.selected = 0;
        }
        self.command(Command::Share(ShareCommand::Query {
            text: String::new(),
        }));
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
    fn forward_send(&mut self, tx: &mut Tx) {
        let Some(f) = self.forward.as_ref() else {
            return;
        };
        let Some(to) = f.chosen.as_ref().map(|t| t.id.clone()) else {
            return;
        };
        let note = super::emoticons::note(self.settings.emoticons, f.note.text.trim());
        let cmd = match &f.subject {
            Subject::Message { channel, ts, .. } => Command::Share(ShareCommand::Message {
                channel: channel.clone(),
                ts: ts.clone(),
                to,
                note,
            }),
            Subject::Link { url, .. } => Command::Share(ShareCommand::Link {
                to,
                url: url.clone(),
                note,
            }),
        };
        self.command(cmd);
        self.close_forward(tx);
    }
}

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let f = s.forward.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text(f.subject.title().to_string())
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(
            modal::glyph_button("forward-close", "Close", &icons::CLOSE_16, t, |_| {})
                .on_press(|s: &mut State, tx: &mut Tx| s.close_forward(tx)),
        );
    let dest = match &f.chosen {
        Some(c) => chip(s, c, t),
        None => dest_input(f, t),
    };
    let dest_box = row()
        .key("forward-box")
        .w_full()
        .h(MODAL_FIELD_H)
        .px(FIELD_INSET)
        .radius(FIELD_RADIUS)
        .border(z(0.8), t.composer_border)
        .center_y()
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
        .child(dest);
    // The dropdown hangs under the box, over what follows.
    let field = col()
        .w_full()
        .child(dest_box)
        .children(dropdown(s, t).map(|d| {
            d.raise()
                .pin(Some(0.0), Some(MODAL_FIELD_H + 4.0), Some(0.0), None)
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
        .on_submit(|s: &mut State, tx: &mut Tx| s.forward_send(tx));
    let note = col()
        .w_full()
        .min_h(NOTE_MIN_H)
        .px(FIELD_INSET)
        .py(10.0)
        .radius(FIELD_RADIUS)
        .border(z(0.8), t.composer_border)
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
        .child(auto_grow(note, 3, 8));
    let preview = col().w_full().py(12.0).child(match &f.subject {
        Subject::Message { message, place, .. } => {
            attachments::forward_preview(s, message, place, t)
        }
        Subject::Link { url, name, .. } => link_preview(name, url, t),
    });
    let send = f
        .chosen
        .is_some()
        .then_some(|s: &mut State, tx: &mut Tx| s.forward_send(tx));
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
            |s: &mut State, tx: &mut Tx| s.close_forward(tx),
        ))
        .child(modal::button_opt(
            SEND_KEY,
            f.subject.verb(),
            modal::Kind::Primary,
            modal::MEDIUM,
            t,
            send,
        ));
    Some(modal::scrim_tx(
        modal::Frame {
            key: "forward-modal".into(),
            scrim_key: "forward-scrim".into(),
            role: "dialog",
            label: f.subject.title().to_string(),
            w: MODAL_WIDTH,
            gap: z(12.0),
            shadow: true,
        },
        t,
        [title, field, note, preview, footer],
        |s, tx| s.close_forward(tx),
    ))
}

/// Esc closes the modal from either field.
fn esc_closes(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && ev.mods == Mods::NONE {
        s.close_forward(tx);
        return true;
    }
    false
}

/// What a shared file or link is called, over its address.
fn link_preview(name: &str, url: &str, t: &Theme) -> El {
    col()
        .key("share-preview")
        .w_full()
        .px(FIELD_INSET)
        .py(z(8.0))
        .gap(z(2.0))
        .radius(FIELD_RADIUS)
        .border(HAIRLINE, t.divider)
        .child(
            text(name.to_string())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(
            text(url.to_string())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary)
                .truncate(),
        )
}

fn dest_input(f: &Forward, t: &Theme) -> El {
    let input = text_input(&f.dest, TextStyle::new(TEXT_SIZE, 400.0))
        .key(DEST_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Add a channel, person, or group", t.text_tertiary)
        .no_focus_ring()
        .label("Forward to")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.forward.as_mut().map(|f| &mut f.dest)
        }))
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
        .on_submit(|s: &mut State, tx: &mut Tx| s.forward_enter(tx));
    list_counts::counted(input, |s, _| s.forward_query_changed())
}

impl State {
    fn forward_arrow(&mut self, down: bool) -> bool {
        self.forward_move(down);
        true
    }
}

/// The picked destination: its tile and name, and a remove button.
fn chip(s: &State, c: &ForwardTarget, t: &Theme) -> El {
    pick_list::chip(
        "forward-chip".into(),
        "forward-chip-remove".into(),
        &c.label,
        Some(tile(s, c, CHIP_AVATAR, t)),
        z,
        |s: &mut State, tx: &mut Tx| s.forward_unpick(tx),
        t,
    )
}

fn tile(s: &State, c: &ForwardTarget, size: f32, t: &Theme) -> El {
    let key = ("forward", c.id.as_str());
    pick_list::mark(s, c.kind, c.avatar.as_ref(), &c.tile, key, size, t)
}

/// The matches under the destination box, while nothing is picked.
fn dropdown(s: &State, t: &Theme) -> Option<El> {
    let rows = s.forward_rows();
    if rows.is_empty() {
        return None;
    }
    let f = s.forward.as_ref()?;
    let selected = f.selected.min(rows.len() - 1);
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
        let line = pick_list::row_line(format!("forward-target-{}", target.id))
            .label(target.label.clone())
            .child(tile(s, target, ROW_AVATAR, t))
            .child(
                text(target.label.clone())
                    .font(TextStyle::new(TEXT_SIZE, 700.0))
                    .color(t.text_strong)
                    .truncate(),
            )
            .child(el().grow(1.0));
        let current = i == selected;
        let target = target.clone();
        let action = move |s: &mut State, tx: &mut Tx| s.forward_pick(target.clone(), tx);
        surface = surface.child(pick_list::option(
            line,
            current,
            f.dest.focused,
            Some(action),
            t,
        ));
    }
    Some(appear_now(surface))
}
