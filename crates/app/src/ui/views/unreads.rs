//! The Unreads view (D10): a group per conversation with unread messages, mentions first, each
//! with its messages after the read cursor. The list is virtual: a group is a header and its rows.
//! Up and Down move the focused group, Esc marks it read, Left and Right fold it.

use super::{State, conversation_name, count_pill, empty_state, loading_row, small_button};
use crate::ui::{clickable::clickable, fit, messages, switcher, theme::*};
use rune::{Color, El, GrowthSpec, Spring, TextStyle, col, el, row, text};
use slack_core::{Command, UnreadGroup, ViewData, ViewKind, ViewStatus};
use std::borrow::Cow;

/// One line of the flattened list.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Entry {
    Header(usize),
    /// Everything under the header, in one piece so that it folds as one.
    Body(usize),
}

/// A header and a body per group.
fn entry(groups: &[UnreadGroup], i: usize) -> Option<Entry> {
    let g = i / 2;
    (g < groups.len()).then(|| {
        if i.is_multiple_of(2) {
            Entry::Header(g)
        } else {
            Entry::Body(g)
        }
    })
}

fn key(groups: &[UnreadGroup], e: Entry) -> String {
    match e {
        Entry::Header(g) => format!("unread-header-{}", groups[g].channel),
        Entry::Body(g) => format!("unread-body-{}", groups[g].channel),
    }
}

/// The header's button: marks every conversation read; the toast offers Undo. Not shown with
/// nothing to mark.
pub(super) fn header_action(data: &ViewData, t: &Theme) -> Option<El> {
    (!data.unreads().is_empty()).then(|| {
        small_button(
            "unreads-mark-all".into(),
            "Mark All Messages Read",
            t,
            |s, _| s.command(Command::MarkAllRead),
        )
    })
}

/// The view's content and its id: another id fades through.
pub(super) fn body(data: &ViewData, t: &Theme) -> (&'static str, El) {
    let groups = data.unreads();
    if groups.is_empty() {
        // Slack's copy.
        return (
            "empty",
            empty_state(
                "view-empty",
                "You're all caught up",
                "You've read all your messages.",
                t,
            ),
        );
    }
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let n = groups.len() * 2;
    let list = super::list_scroll("view-list").child(
        col()
            .key("unread-rows")
            .w_full()
            .pb(LIST_BOTTOM_PAD)
            .growth(growth)
            .virtual_rows(
                n,
                VIEW_ROW_EST,
                |s: &State, i| {
                    let key = s.view_state().view.as_ref().and_then(|d| {
                        let g = d.unreads();
                        entry(g, i).map(|e| key(g, e))
                    });
                    Cow::Owned(key.unwrap_or_default())
                },
                move |s: &State, i| {
                    let Some(d) = s.view_state().view.as_ref() else {
                        return el();
                    };
                    let g = d.unreads();
                    match entry(g, i) {
                        Some(e) => line(s, g, e, &t),
                        None => el(),
                    }
                },
            ),
    );
    ("list", list)
}

fn line(s: &State, groups: &[UnreadGroup], e: Entry, t: &Theme) -> El {
    match e {
        Entry::Header(g) => header(s, groups, g, t),
        Entry::Body(g) => {
            let open = !s.view_ui.collapsed.contains(&groups[g].channel);
            switcher::fold(key(groups, e), open, rows(s, &groups[g], t))
        }
    }
}

/// The lines under a group's header.
fn rows(s: &State, g: &UnreadGroup, t: &Theme) -> El {
    let body = col().w_full();
    let id = &g.channel;
    match &g.state {
        ViewStatus::Loading => body.child(loading_row(t)).child(loading_row(t)),
        ViewStatus::Error(msg) => body.child(error_row(id, msg, t)),
        ViewStatus::Ready if g.rows.is_empty() => body.child(
            row().w_full().h(VIEW_MORE_H).px(GUTTER).center_y().child(
                text("No new messages")
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_tertiary),
            ),
        ),
        ViewStatus::Ready => body.children(g.rows.iter().map(|m| {
            let (channel, ts) = (g.channel.clone(), m.ts.clone());
            let thread = m.thread_ts.clone().filter(|root| *root != m.ts);
            // Opens its conversation on the message, as a search result does.
            clickable(
                messages::view_message(s, m, t),
                t.row_hover,
                Some(move |s: &mut State| {
                    s.jump_to_message(channel.clone(), ts.clone(), thread.clone())
                }),
            )
            .key(format!("unread-row-{id}-{}", m.ts))
            .w_full()
        })),
    }
}

/// A failed group in one line, with the button that opens the view again.
fn error_row(channel: &str, msg: &str, t: &Theme) -> El {
    let _ = channel;
    row()
        .w_full()
        .h(VIEW_MORE_H)
        .px(GUTTER)
        .gap(SEARCH_HEADER_GAP)
        .center_y()
        .child(
            text(msg.to_string())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        )
        .child(super::retry_button(
            format!("unread-retry-{channel}"),
            ViewKind::Unreads,
            t,
        ))
}

/// Chevron, the conversation's glyph and name, its mention count; then Mark as read. A click
/// folds or opens the group.
fn header(s: &State, groups: &[UnreadGroup], gi: usize, t: &Theme) -> El {
    let g = &groups[gi];
    let folded = s.view_ui.collapsed.contains(&g.channel);
    let focused = s.view_ui.keyed && s.focused_group(groups) == Some(gi);
    let id = g.channel.clone();
    let mut left = fit::fit(row().w(0.0).grow(1.0).h(VIEW_GROUP_H))
        .center_y()
        .gap(z(6.0))
        .pl(GUTTER)
        .child(switcher::caret(VIEW_GROUP_GLYPH, folded).color(t.text_secondary))
        .child(conversation_name(s, g.kind, &g.title, g.avatar.as_ref(), t));
    if g.more {
        left = left.child(
            text("Showing the first 20 unread")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                // Takes what the name leaves, so the name never gives way to it.
                .w(0.0)
                .grow(1.0)
                .truncate(),
        );
    }
    if g.mentions > 0 {
        left = left.child(count_pill(
            format!("unread-count-{}", g.channel),
            g.mentions,
            t,
        ));
    }
    let left = clickable(
        left,
        if focused {
            Color::TRANSPARENT
        } else {
            t.row_hover
        },
        Some(move |s: &mut State| s.toggle_group(&id)),
    );
    let mark = g.channel.clone();
    let mut line = row()
        .w_full()
        .h(VIEW_GROUP_H)
        .center_y()
        .pr(GUTTER)
        .gap(z(8.0))
        .child(left)
        .child(small_button(
            format!("unread-mark-{}", g.channel),
            "Mark as read",
            t,
            move |s, _| {
                s.command(Command::MarkGroupRead {
                    channel: mark.clone(),
                })
            },
        ));
    if focused {
        line = line.fill(t.row_hover);
    }
    // The rule above separates it from the group before.
    col()
        .w_full()
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
        .child(line)
}

impl State {
    /// The focused group: its conversation while it is there, else the one now at its index.
    pub(super) fn focused_group(&self, groups: &[UnreadGroup]) -> Option<usize> {
        let at = self
            .view_ui
            .focus_id
            .as_ref()
            .and_then(|id| groups.iter().position(|g| g.channel == *id))
            .unwrap_or(self.view_ui.focus_idx);
        (!groups.is_empty()).then(|| at.min(groups.len() - 1))
    }

    fn focus_group(&mut self, groups: &[UnreadGroup], i: usize) {
        self.view_ui.focus_id = Some(groups[i].channel.clone());
        self.view_ui.focus_idx = i;
    }

    /// Up or Down. False with no group.
    pub(super) fn move_group_focus(&mut self, data: &ViewData, down: bool) -> bool {
        let groups = data.unreads();
        let Some(at) = self.focused_group(groups) else {
            return false;
        };
        let to = if down {
            (at + 1).min(groups.len() - 1)
        } else {
            at.saturating_sub(1)
        };
        self.focus_group(groups, to);
        true
    }

    /// Esc: marks the focused group read and moves the focus on, so another Esc takes the next.
    pub(super) fn mark_focused_group(&mut self, data: &ViewData) {
        let groups = data.unreads();
        let Some(at) = self.focused_group(groups) else {
            return;
        };
        let channel = groups[at].channel.clone();
        self.command(Command::MarkGroupRead { channel });
        match (groups.get(at + 1), at.checked_sub(1)) {
            (Some(next), _) => {
                self.view_ui.focus_id = Some(next.channel.clone());
                self.view_ui.focus_idx = at;
            }
            (None, Some(prev)) => {
                self.view_ui.focus_id = Some(groups[prev].channel.clone());
                self.view_ui.focus_idx = prev;
            }
            (None, None) => self.view_ui.focus_id = None,
        }
    }

    /// Left folds the focused group, Right opens it.
    pub(super) fn fold_focused_group(&mut self, data: &ViewData, fold: bool) -> bool {
        let groups = data.unreads();
        let Some(at) = self.focused_group(groups) else {
            return false;
        };
        let channel = groups[at].channel.clone();
        self.focus_group(groups, at);
        if fold {
            self.view_ui.collapsed.insert(channel);
        } else {
            self.view_ui.collapsed.remove(&channel);
        }
        true
    }

    /// A click on a group's header: folds or opens it and focuses it.
    pub(super) fn toggle_group(&mut self, channel: &str) {
        let Some(d) = self.view.view.clone() else {
            return;
        };
        if let Some(i) = d.unreads().iter().position(|g| g.channel == channel) {
            self.focus_group(d.unreads(), i);
        }
        if !self.view_ui.collapsed.remove(channel) {
            self.view_ui.collapsed.insert(channel.to_string());
        }
    }
}
