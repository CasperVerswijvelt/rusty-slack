//! Pins (D13): the "Pinned by" line above a pinned message, the Pins tab of the channel header,
//! and the pinned list popover. The popover draws `ConvView::pins`; it shows at
//! once and fades out over `Motion::SHORT`. Esc or a press outside closes it.

use super::{
    Pane, State, attachments, avatar, bounds,
    clickable::clickable,
    empty, fit, icons,
    motion::Motion,
    profile,
    switcher::{appear_now, fade_through},
    theme::*,
};
use rune::{El, TextStyle, Tx, col, icon, row, text};
use rune_kit::FloatingPlacement;
use slack_core::{Command, MessageRow, PinsStatus, has_links};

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
const RADIUS: f32 = 8.0;
const TITLE_FONT: f32 = 15.0;
const TEXT_FONT: f32 = 14.0;
const TIME_FONT: f32 = 12.0;

/// Key of the header's Pins tab: the popover hangs from it.
pub(super) const BUTTON_KEY: &str = "header-pins";

impl State {
    /// P and the More menu: pins message `ts`, or unpins it when it is pinned.
    pub(super) fn toggle_pin(&mut self, pane: Pane, ts: &str) {
        let channel = self.pane_channel(pane).map(str::to_string);
        let Some(channel) = channel.filter(|_| self.messages_change(pane)) else {
            return;
        };
        self.command(Command::TogglePin {
            channel,
            ts: ts.to_string(),
        });
    }

    /// The More menu's pin row: "Pin to channel" or "Unpin from this conversation".
    pub(super) fn pin_item_label(&self, pane: Pane, ts: &str) -> String {
        let pinned = self
            .message_in(pane, ts)
            .is_some_and(|m| m.pinned_by.is_some());
        let channel = self.pane_channel(pane).unwrap_or_default();
        self.view.pin_label(channel, pinned).to_string()
    }

    /// The Pins tab: opens the list (and loads it again), or closes it.
    pub(super) fn toggle_pins_popover(&mut self, pane: Pane, tx: &mut Tx) {
        let Some(channel) = self.conv(pane).selected.clone() else {
            return;
        };
        if self.conv_ui(pane).pins_open.as_deref() == Some(channel.as_str()) {
            self.conv_ui_mut(pane).pins_open = None;
        } else {
            self.conv_ui_mut(pane).pins_open = Some(channel.clone());
            self.list_opened = tx.clock();
            self.command(Command::LoadPins { channel });
        }
    }

    /// What the open pinned list shows: another id fades through (loading, failed or empty, rows).
    pub(super) fn pins_list_id(&self, pane: Pane) -> Option<&'static str> {
        let channel = self.conv_ui(pane).pins_open.as_deref()?;
        let pins = self
            .conv(pane)
            .pins
            .as_ref()
            .filter(|p| p.channel == channel);
        Some(match pins {
            Some(p) if !p.rows.is_empty() => "rows",
            Some(p) => match p.status {
                PinsStatus::Loading => "loading",
                PinsStatus::Failed => "failed",
                PinsStatus::Ready => "empty",
            },
            None => "loading",
        })
    }
}

/// Slack's line above a pinned message: a small pin and the words.
pub(super) fn pinned_label(
    m: &MessageRow,
    by: &str,
    list: Option<Pane>,
    inset: f32,
    t: &Theme,
) -> El {
    let prefix = list.map_or("view-", Pane::prefix);
    row()
        .key(format!("{prefix}pinned-label-{}", m.ts))
        .w_full()
        .h(SAVED_LABEL_H)
        .pl(inset)
        .pt(z(2.0))
        .gap(z(4.0))
        .center_y()
        .child(icon(&icons::PIN_14, SAVED_LABEL_GLYPH).color(t.danger))
        .child(
            text(by.to_string())
                .font(TextStyle::new(SAVED_LABEL_FONT, 400.0))
                .color(t.text_secondary),
        )
}

/// The popover under the pin button, while it is open.
pub(super) fn popover(s: &State, t: &Theme, pane: Pane) -> Option<El> {
    let channel = s.conv_ui(pane).pins_open.as_deref()?;
    if s.conv(pane).selected.as_deref() != Some(channel) {
        return None;
    }
    let pins = s.conv(pane).pins.as_ref().filter(|p| p.channel == channel);
    let rows: &[_] = pins.map_or(&[], |p| &p.rows);
    let status = pins.map_or(PinsStatus::Loading, |p| p.status);
    let id = s.pins_list_id(pane).unwrap_or("loading");
    let (content, units) = if !rows.is_empty() {
        let list = col().w_full().children(
            rows.iter()
                .enumerate()
                .map(|(i, m)| pin_row(s, pane, channel, m, i > 0, t)),
        );
        (list, rows.len())
    } else {
        let note = |key: &str, label: &str| {
            let words = text(label.to_string())
                .font(TextStyle::new(TEXT_FONT, 400.0))
                .color(t.text_secondary);
            row().key(key.to_string()).w_full().center_y().child(words)
        };
        let note = match status {
            PinsStatus::Loading => note("pins-loading", "Loading pinned messages…"),
            PinsStatus::Ready => note("pins-empty", "No pinned messages yet"),
            PinsStatus::Failed => {
                let channel = channel.to_string();
                let again = move |s: &mut State| {
                    s.command(Command::LoadPins {
                        channel: channel.clone(),
                    })
                };
                let words = "Couldn't load the pinned messages.";
                empty::failed("pins-failed", "pins-retry", words, false, Some(again), t)
            }
        };
        let note = note.h(ROW_H).px(PAD_X);
        (col().w_full().child(note), 1)
    };
    let list = bounds::scrolling(
        col()
            .key("pins-list")
            .w_full()
            .grow(1.0)
            .child(fade_through(id, content).w_full()),
    );
    let title = row().w_full().h(TITLE_H).px(PAD_X).center_y().child(
        text("Pinned")
            .font(TextStyle::new(TITLE_FONT, 700.0))
            .color(t.text_strong),
    );
    let surface = bounds::surface(col().key("pins-popover"))
        .role("dialog")
        .label("Pinned")
        .w(s.within_pane(WIDTH))
        .h((TITLE_H + hairline_h(s.frame.px_scale.get()[1]) + units as f32 * ROW_H).min(MAX_H))
        .radius(RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(8.0, 24.0, t.modal_shadow)
        .frame_motion(Motion::size(Motion::MEDIUM))
        .child(title)
        .child(hairline(t.divider).w_full())
        .child(list)
        // Esc and a press outside close it.
        .modal(true, move |s: &mut State| {
            s.conv_ui_mut(pane).pins_open = None
        });
    let (anchor, placement) = s.pins_anchor(pane);
    let placed = FloatingPlacement::new(placement)
        .gap(4.0)
        .apply(surface, anchor);
    Some(appear_now(placed))
}

/// What a row's picture and name are pressed on beyond what is drawn, to make 24 pt.
const AVATAR_GROW: f32 = z(2.0);
const NAME_GROW: f32 = z(3.0);

/// One pinned message: sender and time, then its text on one line. A press jumps to it.
fn pin_row(s: &State, pane: Pane, channel: &str, m: &MessageRow, rule: bool, t: &Theme) -> El {
    let (channel, ts) = (channel.to_string(), m.ts.clone());
    // The sender's picture and name open their card over the list, as in the message list.
    let opens = |what: &str, grow: (f32, f32), e: El| match m.author_id.clone() {
        Some(id) => profile::roomy_opener(e, grow, s, id, format!("pin-{what}-{}", m.ts)),
        None => e,
    };
    let avatar = avatar::of_message(s, m, ROW_AVATAR, AVATAR_RADIUS, TIME_FONT, t);
    let name = fit::name(
        m.author.clone(),
        TextStyle::new(TEXT_FONT, 700.0),
        t.text_strong,
    );
    clickable(
        col()
            .key(format!("pin-row-{}", m.ts))
            .role("button")
            .label(m.a11y_label(s.today))
            .w_full()
            .h(ROW_H)
            .px(PAD_X)
            .py(PAD_Y)
            // The rule sits over the row's top edge: a 1 px sibling between rows never drew.
            .children(rule.then(|| top_rule(format!("pin-divider-{}", m.ts), t)))
            .child(
                row()
                    .w_full()
                    .h(ROW_HEADER_H)
                    .gap(8.0)
                    .center_y()
                    .child(
                        opens("avatar", (AVATAR_GROW, AVATAR_GROW), avatar.a11y_hidden())
                            .label(m.author.clone()),
                    )
                    .child(
                        // The row's name says the author; the name stays a button.
                        profile::with_status(
                            s,
                            fit::fit(
                                opens("author", (0.0, NAME_GROW), name.a11y_hidden())
                                    .label(m.author.clone()),
                            ),
                            None,
                            format!("pin-status-{}", m.ts),
                            t,
                        )
                        .children(m.author_status.as_ref().map(|c| {
                            profile::name_chip(s, c, format!("pin-status-{}", m.ts), t)
                                .a11y_hidden()
                        })),
                    )
                    .child(super::tooltip::tip(
                        text(m.time_label.clone())
                            .font(TextStyle::new(TIME_FONT, 400.0))
                            .color(t.text_tertiary)
                            .a11y_hidden(),
                        m.full_time.clone(),
                        Vec::new(),
                    )),
            )
            // The formatted text on one line, cut with an ellipsis.
            .child({
                let body = col().w_full().h(ROW_TEXT_H).clip_soft(0.0).children(
                    attachments::spans(s, &slack_core::one_line(&m.spans), t)
                        .into_iter()
                        .take(1)
                        .map(|e| e.max_lines(1)),
                );
                if has_links(&m.spans) {
                    body
                } else {
                    body.a11y_hidden()
                }
            }),
        t.hover_pane,
        Some(move |s: &mut State, _: &mut Tx| {
            s.conv_ui_mut(pane).pins_open = None;
            s.command(Command::JumpToMessage {
                channel: channel.clone(),
                ts: ts.clone(),
                thread_ts: None,
            });
        }),
    )
}
