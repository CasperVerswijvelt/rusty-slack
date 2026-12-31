//! What the dialogs that pick conversations share: the frame, the rows as they come into view
//! and a row with its check box.

use super::{State, checkbox, clickable::clickable, icons, modal, theme::*};
use rune::{El, FocusGroupAxis, GrowthSpec, Spring, TextStyle, Tx, col, el, row, spacer, text};
use std::borrow::Cow;

pub(super) const W: f32 = 520.0;
/// The modal is as tall as the window less this, up to `MAX_H`.
const WINDOW_GAP: f32 = 96.0;
const MAX_H: f32 = 640.0;
pub(super) const ROW_INSET: f32 = z(8.0);
const BOX: f32 = z(14.0);
pub(super) const GLYPH: f32 = z(16.0);

/// What a picking dialog is made of. Its elements are keyed `<key>`, `<key>-scrim` and
/// `close_key`.
pub(super) struct PickDialog {
    pub key: &'static str,
    pub scrim_key: &'static str,
    pub close_key: &'static str,
    pub title: &'static str,
    /// Under the title, above the line.
    pub head: Vec<El>,
    pub list: El,
    pub footer: El,
}

pub(super) fn frame(
    d: PickDialog,
    t: &Theme,
    window_h: f32,
    close: impl Fn(&mut State) + Copy + 'static,
) -> El {
    let title = row()
        .w_full()
        .center_y()
        .child(
            text(d.title)
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(spacer())
        .child(modal::glyph_button(
            d.close_key,
            "Close",
            &icons::CLOSE_16,
            t,
            close,
        ));
    let surface = col()
        .key(d.key)
        .role("dialog")
        .label(d.title)
        .w(W)
        .h((window_h - WINDOW_GAP).min(MAX_H))
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(
            col()
                .w_full()
                .px(MODAL_PAD_X)
                .pt(MODAL_TITLE_TOP)
                .pb(12.0)
                .gap(z(14.0))
                .child(title)
                .children(d.head),
        )
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
        .child(d.list)
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
        .child(d.footer);
    modal::layer(d.scrim_key, None, true, t, surface, close)
}

/// `len` rows of `row_h`, built only as they come into view; one Tab stop.
pub(super) fn rows(
    key: &'static str,
    len: usize,
    row_h: f32,
    row_key: impl for<'a> Fn(&'a State, usize) -> Cow<'a, str> + 'static,
    line: impl Fn(&State, usize) -> El + 'static,
) -> El {
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    col()
        .key(key)
        .role("group")
        .label("Conversations")
        // Up and Down move over the check boxes, Space toggles.
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .focus_group_memory(true)
        .w_full()
        .growth(growth)
        .no_scroll_anchor()
        .virtual_rows(len, row_h, row_key, line)
}

/// A conversation with its check box: `lead` and `body` follow the box.
pub(super) fn check_row(
    key: String,
    label: String,
    on: bool,
    row_h: f32,
    (lead, body): (El, Vec<El>),
    t: &Theme,
    toggle: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let line = row()
        .key(key)
        .role("checkbox")
        .label(label)
        .checked(on)
        .w_full()
        .h(row_h)
        .px(ROW_INSET)
        .gap(z(10.0))
        .radius(MODAL_BUTTON_RADIUS)
        .center_y()
        .child(checkbox::checkbox(on, BOX, t))
        .child(
            row()
                .w(GLYPH)
                .min_w(GLYPH)
                .center()
                .a11y_hidden()
                .child(lead),
        )
        .children(body);
    clickable(line, t.hover_pane, Some(toggle))
}
