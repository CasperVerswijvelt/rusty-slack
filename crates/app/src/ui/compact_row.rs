//! What the compact layout adds to a message row: the time column, the placeholders, the height
//! estimate and the switch between layouts. The row itself is `message_row`'s.

use super::{
    Pane, Slot, State, messages, motion::Motion, search_results, theme::*, tooltip, views,
};
use rune::{El, ElementInfo, TextStyle, Tx, col, el, row, spacer, text};
use slack_core::{MessageLayout, MessageRow, Settings};
use std::collections::HashSet;
use std::time::Duration;

/// The time column, `line` tall: its text ends at the column's right edge.
pub(super) fn stamp(s: &State, line: f32, time: Option<El>) -> El {
    let slot = row()
        .w(compact_time_w(s.settings.clock))
        .h(line)
        .center_y()
        .child(spacer());
    slot.children(time)
}

/// A message time: hovering it shows the full date. The row's sentence says the time.
pub(super) fn time_of(label: &str, m: &MessageRow, t: &Theme) -> El {
    let time = text(label.to_string())
        .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
        .color(t.text_tertiary)
        .a11y_hidden();
    tooltip::tip(time, m.full_time.clone(), Vec::new())
}

/// The time of message `m`, as its column draws it.
pub(super) fn time_text(m: &MessageRow, t: &Theme) -> El {
    time_of(&m.time_label, m, t).key("compact-time")
}

/// A row's time column. A message that follows another shows its time on hover and with the
/// keyboard focus only; the column is there all along, so nothing moves.
pub(super) fn time(
    s: &State,
    m: &MessageRow,
    list: Option<Pane>,
    pane: Pane,
    line: f32,
    t: &Theme,
) -> El {
    if m.show_header {
        return stamp(s, line, Some(time_text(m, t)));
    }
    stamp(s, line, follow_up(s, m, list, pane, || time_text(m, t)))
}

/// The time of a message that follows another, if its row shows it now: on hover, with the
/// keyboard focus and with its menu open.
pub(super) fn follow_up(
    s: &State,
    m: &MessageRow,
    list: Option<Pane>,
    pane: Pane,
    time: impl Fn() -> El,
) -> Option<El> {
    let on_hover = || {
        let fade = |d| Motion::fade(d, Duration::ZERO);
        time()
            .group_opacity(0.0, 1.0)
            .group_motion(fade(Motion::INSTANT), fade(Motion::SHORT))
    };
    // A view row has no toolbar and reports no hover: its group shows the time.
    if list.is_none() {
        return Some(on_hover());
    }
    let kept = s.menu_is_for(pane, &m.ts)
        || s.picker.as_ref().is_some_and(|p| p.is_for(pane, &m.ts))
        || s.is_message_focused(pane, &m.ts);
    // Built for the hovered row only, as the toolbar is.
    let hovered = || {
        [&s.conv_ui(pane).hover_msg, &s.conv_ui(pane).hover_prev]
            .into_iter()
            .flatten()
            .any(|(p, ts)| *p == pane && *ts == m.ts)
    };
    if kept {
        Some(time())
    } else {
        hovered().then(on_hover)
    }
}

/// The height a list guesses for a row it has not drawn: `clean`, or one compact line.
pub(super) fn estimate(s: &State, clean: f32) -> f32 {
    match s.settings.layout {
        MessageLayout::Clean => clean,
        MessageLayout::Compact => BODY_LINE_H + 2.0 * COMPACT_PAD_Y,
    }
}

/// One placeholder message in the compact layout: a time and a line of text.
pub(super) fn placeholder(s: &State, i: usize, t: &Theme) -> El {
    let bar = |w: f32| el().w(w).h(z(9.0)).radius(z(4.0)).fill(t.divider);
    let line = |w: f32| {
        row()
            .grow(1.0)
            .min_w(0.0)
            .pr(GUTTER)
            .child(bar(w).max_w_full())
    };
    let w = compact_time_w(s.settings.clock);
    row()
        .w_full()
        .h(estimate(s, MESSAGE_HEADER_H))
        .pl(GUTTER)
        .gap(AVATAR_GAP)
        .center_y()
        .child(bar(w))
        .child(line(z(220.0 + 30.0 * (i % 3) as f32)))
}

/// The placeholders of a loading list of messages, in the layout picked.
pub(super) fn placeholders(s: &State, t: &Theme) -> El {
    match s.settings.layout {
        MessageLayout::Clean => messages::placeholders(t),
        MessageLayout::Compact => col().w_full().grow(1.0).children(
            (0..messages::PLACEHOLDER_ROWS)
                .map(|i| placeholder(s, i, t).key(format!("placeholder-{i}"))),
        ),
    }
}

/// The path of the first row keyed as `row` says whose top is in sight in the list that `list`
/// picks. Two conversations in one view may each have a message of the same ts, so not its key.
fn top_row(
    elements: &[ElementInfo],
    list: impl Fn(&ElementInfo) -> bool,
    row: impl Fn(&str) -> bool,
) -> Option<String> {
    let viewport = elements.iter().find(|e| !e.exiting && list(e))?;
    let inside = format!("{}/", viewport.path);
    elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside) && e.rect[1] >= viewport.rect[1])
        .filter(|e| e.key.as_deref().is_some_and(&row))
        .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .map(|e| e.path.clone())
}

/// Whether a key is a message row's of `pane`.
fn line_of(pane: Pane) -> impl Fn(&str) -> bool {
    let prefix = format!("{}line-", pane.prefix());
    move |key| key.starts_with(&prefix)
}

impl State {
    /// Preferences: the message layout ([`State::change_row_heights`]).
    pub(super) fn set_layout(&mut self, layout: MessageLayout, tx: &mut Tx) {
        if self.settings.layout != layout {
            self.change_row_heights(move |set| set.layout = layout, tx);
        }
    }

    /// Changes a setting that changes how high message rows are. Every open list takes it at
    /// once; a list scrolled up keeps the message at its top where it is, a list at the bottom
    /// stays there.
    pub(super) fn change_row_heights(
        &mut self,
        change: impl FnOnce(&mut Settings) + 'static,
        tx: &mut Tx,
    ) {
        tx.read_elements(move |s: &mut State, elements, tx| {
            let mut held = Vec::new();
            let keyed = |key: String| move |e: &ElementInfo| e.key.as_deref() == Some(&key);
            if s.open.at_bottom == Some(false) {
                let list = keyed(messages::LIST_KEY.into());
                held.extend(top_row(elements, list, line_of(s.pane(Slot::Channel))));
            }
            if let Some(th) = s.thread_shown(s.pane(Slot::Thread))
                && s.thread_at_bottom(s.pane(Slot::Thread)) == Some(false)
            {
                let list = keyed(super::thread::list_key(&th.root_ts));
                held.extend(top_row(elements, list, line_of(s.pane(Slot::Thread))));
            }
            // A view's rows are keyed as the channel's, which it covers, a card's as its pane's
            // (any card names the prefix).
            for slot in [Slot::Channel, Slot::Card(0)] {
                held.extend(top_row(elements, views::is_list, line_of(s.pane(slot))));
            }
            // The search results, whose rows are keyed by their message.
            if let Some(v) = &s.view.search {
                let rows = v.tabs.messages.rows.iter();
                let keys: HashSet<String> =
                    rows.map(|r| format!("{}-{}", r.channel_id, r.ts)).collect();
                let list = |e: &ElementInfo| {
                    let key = e.key.as_deref();
                    key.is_some_and(|k| k.starts_with(search_results::RESULTS_KEY))
                };
                held.extend(top_row(elements, list, |k| keys.contains(k)));
            }
            s.change_settings(change);
            s.pause_undrawn_clip();
            for path in held {
                tx.keep_on_screen(path);
            }
            tx.instant();
        });
    }
}
