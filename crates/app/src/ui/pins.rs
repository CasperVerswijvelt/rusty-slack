//! Pins (D13): the "Pinned by" line above a pinned message, the pin button in the channel header
//! with its count, and the pinned list popover. The popover draws `ViewState::pins`; it shows at
//! once and fades out over `Motion::SHORT`. Esc or a press outside closes it.

use super::{
    Pane, State, attachments, avatar, clickable::clickable, icons, switcher::appear_now, theme::*,
};
use rune::{El, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{ChannelKind, Command, MessageRow, PinsStatus, ViewState, initial};

/// Pixels at 100% (slack-ui.md "Pinned list popover").
const WIDTH: f32 = 400.0;
const MAX_H: f32 = 480.0;
const TITLE_H: f32 = 48.0;
const ROW_H: f32 = 72.0;
const PAD_X: f32 = 16.0;
const PAD_Y: f32 = 12.0;
const ROW_HEADER_H: f32 = 28.0;
const ROW_AVATAR: f32 = 20.0;
const ROW_TEXT_H: f32 = 20.0;
const ROW_DIVIDER: f32 = 1.0;
const RADIUS: f32 = 8.0;
const TITLE_FONT: f32 = 15.0;
const TEXT_FONT: f32 = 14.0;
const TIME_FONT: f32 = 12.0;
const BUTTON_H: f32 = 28.0;
const BUTTON_GLYPH: f32 = 16.0;

/// Key of the header's pin button: the popover hangs from it.
pub(super) const BUTTON_KEY: &str = "header-pins";

impl State {
    /// P and the More menu: pins message `ts`, or unpins it when it is pinned.
    pub(super) fn toggle_pin(&mut self, pane: Pane, ts: &str) {
        let Some(channel) = self.pane_channel(pane).map(str::to_string) else {
            return;
        };
        self.command(Command::TogglePin {
            channel,
            ts: ts.to_string(),
        });
    }

    /// The More menu's pin row: "Pin to channel" or "Unpin from channel" ("this conversation" in
    /// a direct message).
    pub(super) fn pin_item_label(&self, pane: Pane, ts: &str) -> String {
        let pinned = self
            .message_in(pane, ts)
            .is_some_and(|m| m.pinned_by.is_some());
        let dm = self.pane_channel(pane).is_some_and(|id| {
            self.view
                .sections
                .iter()
                .flat_map(|s| &s.rows)
                .any(|r| r.id == id && matches!(r.kind, ChannelKind::Im | ChannelKind::Mpim))
        });
        match (pinned, dm) {
            (false, false) => "Pin to channel",
            (false, true) => "Pin to this conversation",
            (true, false) => "Unpin from channel",
            (true, true) => "Unpin from this conversation",
        }
        .to_string()
    }

    /// The pin button: opens the list (and loads it again), or closes it.
    fn toggle_pins_popover(&mut self) {
        let Some(channel) = self.view.selected.clone() else {
            return;
        };
        if self.pins_open.as_deref() == Some(channel.as_str()) {
            self.pins_open = None;
        } else {
            self.pins_open = Some(channel.clone());
            self.command(Command::LoadPins { channel });
        }
    }
}

/// Slack's line above a pinned message: a small pin and the words.
pub(super) fn pinned_label(m: &MessageRow, by: &str, list: Option<Pane>, t: &Theme) -> El {
    let prefix = list.map_or("view-", Pane::prefix);
    row()
        .key(format!("{prefix}pinned-label-{}", m.ts))
        .w_full()
        .h(SAVED_LABEL_H)
        .pl(GUTTER + AVATAR + AVATAR_GAP)
        .pt(z(2.0))
        .gap(z(4.0))
        .center_y()
        .child(icon(&icons::PIN, SAVED_LABEL_GLYPH).color(t.danger))
        .child(
            text(by.to_string())
                .font(TextStyle::new(SAVED_LABEL_FONT, 400.0))
                .color(t.text_secondary),
        )
}

/// The header's pin button with the count: shown while the channel has pins (or its list is open).
pub(super) fn header_button(s: &State, v: &ViewState, t: &Theme) -> Option<El> {
    let channel = v.selected.as_deref()?;
    let count = v.pin_count.unwrap_or(0);
    let open = s.pins_open.as_deref() == Some(channel);
    if count == 0 && !open {
        return None;
    }
    let body = row()
        .key(BUTTON_KEY)
        .role("button")
        .label(format!("{count} pinned"))
        .h(BUTTON_H)
        .px(8.0)
        .gap(4.0)
        .radius(MODAL_BUTTON_RADIUS)
        .center_y()
        .child(icon(&icons::PIN, BUTTON_GLYPH).color(t.toolbar_glyph))
        .child(
            text(count.to_string())
                .key("header-pins-count")
                .font(TextStyle::new(TEXT_FONT, 600.0))
                .color(t.toolbar_glyph),
        );
    let body = if open { body.fill(t.hover_pane) } else { body };
    Some(clickable(
        body,
        t.hover_pane,
        Some(|s: &mut State| s.toggle_pins_popover()),
    ))
}

/// The popover under the pin button, while it is open.
pub(super) fn popover(s: &State, t: &Theme) -> Option<El> {
    let channel = s.pins_open.as_deref()?;
    if s.view.selected.as_deref() != Some(channel) {
        return None;
    }
    let pins = s.view.pins.as_ref().filter(|p| p.channel == channel);
    let rows: &[_] = pins.map_or(&[], |p| &p.rows);
    let status = pins.map_or(PinsStatus::Loading, |p| p.status);
    let (content, units) = if !rows.is_empty() {
        let list = col().w_full().children(
            rows.iter()
                .enumerate()
                .map(|(i, m)| pin_row(s, channel, m, i > 0, t)),
        );
        (list, rows.len())
    } else {
        let (key, label) = match status {
            PinsStatus::Loading => ("pins-loading", "Loading pinned messages"),
            PinsStatus::Failed => ("pins-failed", "Could not load the pinned messages"),
            PinsStatus::Ready => ("pins-empty", "No pinned messages yet"),
        };
        let note = row().key(key).w_full().h(ROW_H).px(PAD_X).center_y().child(
            text(label)
                .font(TextStyle::new(TEXT_FONT, 400.0))
                .color(t.text_secondary),
        );
        (col().w_full().child(note), 1)
    };
    let list = col()
        .key("pins-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(content);
    let title = row().w_full().h(TITLE_H).px(PAD_X).center_y().child(
        text("Pinned")
            .font(TextStyle::new(TITLE_FONT, 900.0))
            .color(t.text_strong),
    );
    let surface = col()
        .key("pins-popover")
        .role("dialog")
        .label("Pinned")
        .w(WIDTH)
        .h((TITLE_H + HAIRLINE + units as f32 * ROW_H).min(MAX_H))
        .radius(RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(8.0, 24.0, t.modal_shadow)
        .child(title)
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
        .child(list)
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.pins_open = None);
    let placed = FloatingPlacement::new(Placement::BottomEnd)
        .gap(4.0)
        .apply(surface, BUTTON_KEY);
    Some(appear_now(placed))
}

/// One pinned message: sender and time, then its text on one line. A press jumps to it.
fn pin_row(s: &State, channel: &str, m: &MessageRow, rule: bool, t: &Theme) -> El {
    let (channel, ts) = (channel.to_string(), m.ts.clone());
    clickable(
        col()
            .key(format!("pin-row-{}", m.ts))
            .role("button")
            .label(m.author.clone())
            .w_full()
            .h(ROW_H)
            .px(PAD_X)
            .py(PAD_Y)
            // The rule sits over the row's top edge: a 1 px sibling between rows never drew.
            .children(rule.then(|| {
                el().key(format!("pin-divider-{}", m.ts))
                    .h(ROW_DIVIDER)
                    .fill(t.divider)
                    .pin(Some(0.0), Some(0.0), Some(0.0), None)
            }))
            .child(
                row()
                    .w_full()
                    .h(ROW_HEADER_H)
                    .gap(8.0)
                    .center_y()
                    .child(avatar::tile(
                        s,
                        m.avatar.as_ref(),
                        initial(&m.author),
                        ROW_AVATAR,
                        AVATAR_RADIUS,
                        TIME_FONT,
                        (t.badge_text, t.badge_bg),
                    ))
                    .child(
                        text(m.author.clone())
                            .font(TextStyle::new(TEXT_FONT, 700.0))
                            .color(t.text_strong),
                    )
                    .child(
                        text(m.time_label.clone())
                            .font(TextStyle::new(TIME_FONT, 400.0))
                            .color(t.text_tertiary),
                    ),
            )
            // The formatted text on one line, cut with an ellipsis.
            .child(
                col().w_full().h(ROW_TEXT_H).clip_soft(0.0).children(
                    attachments::spans(s, &m.spans, t)
                        .into_iter()
                        .take(1)
                        .map(|e| e.max_lines(1)),
                ),
            ),
        t.hover_pane,
        Some(move |s: &mut State, _: &mut Tx| {
            s.pins_open = None;
            s.command(Command::JumpToMessage {
                channel: channel.clone(),
                ts: ts.clone(),
                thread_ts: None,
            });
        }),
    )
}
