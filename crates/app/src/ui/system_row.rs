//! The quiet row of a run of join and leave lines (`slack_core::JoinRun`): a sentence, no author and
//! no message actions. The keyboard, the jump and the "New" divider treat it as a message.

use super::{
    Pane, State, compact_row, day_chip, message_parts::new_divider, message_row, motion::Motion,
    right_click, theme::*, tooltip, views::info_in,
};
use rune::{Color, El, TextStyle, col, el, row, text};
use slack_core::{JoinRun, MessageLayout, MessageRow};
use std::time::Duration;

impl State {
    /// The focused message joined a run, or its run grew: the focus is on that row now.
    pub(super) fn follow_runs(&mut self, next: &slack_core::ViewState) {
        let cards = self.cards.borrow().clone();
        if let Some((pane, _, ts)) = &mut self.open.msg_focus
            && let Some(p) = info_in(&cards, next, pane.slot)
            && let Some(m) = p.rows.iter().find(|m| m.run.is_some() && m.holds(ts))
        {
            ts.clone_from(&m.ts);
        }
    }

    /// What the elements of the row showing message `ts` of `pane` are keyed by.
    pub(super) fn element_ts(&self, pane: Pane, ts: &str) -> String {
        let rows = self.pane_info(pane).map(|p| p.rows);
        let row = rows.and_then(|rows| rows.iter().find(|m| m.holds(ts)));
        row.map_or(ts, |m| m.key()).to_string()
    }
}

pub(super) fn system_row(s: &State, m: &MessageRow, run: &JoinRun, t: &Theme, pane: Pane) -> El {
    let compact = s.settings.layout == MessageLayout::Compact;
    let inset = content_inset(s.settings.layout, s.settings.clock);
    let line_start = if compact { inset } else { GUTTER };
    let mut c = col().w_full();
    if let Some(label) = m.day_label(s.today) {
        c = c.child(day_chip::line(&label, line_start, t).key("day-line"));
    }
    if m.new_divider {
        c = c.child(new_divider(line_start, t).key("new-divider-row"));
    }
    let lead = if compact {
        compact_row::stamp(s, BODY_LINE_H, Some(compact_row::time_text(m, t)))
    } else {
        let time = row()
            .h(BODY_LINE_H)
            .center_y()
            .child(compact_row::time_of(m.lead_time(), m, t).key("lead-time"));
        col().w(AVATAR).child(time)
    };
    let words = text(run.text.clone())
        .key("join-words")
        .wrap()
        .font(TextStyle::new(SECONDARY_FONT, 400.0))
        .color(t.text_secondary)
        .a11y_hidden();
    // The keyboard's focus opens the tooltip with every name, as the focus bar shows it.
    let focused = s.is_message_focused(pane, &m.ts);
    let open = focused && !s.frame.real_focus && s.frame.focused;
    let words = tooltip::tip(words, run.names.clone(), Vec::new()).help_open(open);
    let pad = if compact { COMPACT_PAD_Y } else { z(3.15) };
    let line = row()
        .w_full()
        .items_start()
        .px(GUTTER)
        .gap(AVATAR_GAP)
        .py(pad)
        .child(lead.a11y_hidden())
        .child(
            col()
                .w(0.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .min_h(BODY_LINE_H)
                .justify_center()
                .child(words),
        );
    let backdrop = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::TRANSPARENT);
    let backdrop = if focused {
        backdrop.fill(t.row_hover)
    } else {
        backdrop.group_fill(t.row_hover)
    };
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let mut body = col()
        .w_full()
        .hover_group()
        .hover_motion(fade, fade)
        .child(backdrop)
        .children(super::jump::tint(s, pane, m, t))
        .children(super::jump::anchor(s, pane, m))
        .children(focused.then(|| message_row::focus_bar(t)))
        .child(line)
        .role("article")
        .label(m.a11y_label(s.today));
    if focused && !s.frame.real_focus {
        body = body.a11y_focused();
    }
    if (s.conv_ui(pane).msg_focus.as_ref()).is_some_and(|(p, _, ts)| *p == pane && *ts == m.ts) {
        body = body.on_focus_within_change(move |s: &mut State, within, tx| {
            s.row_focus_within(pane, within, tx)
        });
    }
    c.child(body.key(right_click::line_key(pane, m.key())))
}
