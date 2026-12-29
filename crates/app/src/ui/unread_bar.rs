//! The bar pinned over a conversation whose first unread message is above the view: "N new
//! messages since 09:41" goes to it, "Mark as read" reads the conversation. It takes no room,
//! so the list never moves. When it shows is `slack_core` (`UnreadBar::sight`).

use super::{Pane, State, clickable::clickable, switcher::fade_in_out, theme::*};
use rune::{El, TextStyle, Tx, col, row, text};
use slack_core::{BarSight, Command};

pub(super) const BAR_H: f32 = z(28.0);

impl State {
    fn bar_sight(&self, pane: Pane) -> Option<BarSight> {
        let v = self.conv(pane);
        let loaded = |ts: &str| v.messages.iter().rev().any(|m| m.holds(ts));
        Some(
            v.unread_bar
                .as_ref()?
                .sight(&self.conv_ui(pane).shown_rows, loaded),
        )
    }

    /// The room the bar takes at the top of the list right now.
    pub(super) fn unread_bar_cover(&self, pane: Pane) -> f32 {
        match self.bar_sight(pane) {
            Some(BarSight::Above) => BAR_H,
            _ => 0.0,
        }
    }

    /// The room the bar takes once message `ts` is scrolled to the top of the list: the list has
    /// not reported its rows there yet.
    pub(super) fn unread_bar_cover_at(&self, ts: &str) -> f32 {
        let bar = self.view_state().unread_bar.as_ref();
        match bar.is_some_and(|b| b.stays_above(ts)) {
            true => BAR_H,
            false => 0.0,
        }
    }

    /// The first unread message is on screen in a focused window: the bar has done its work.
    pub(super) fn see_unread(&mut self, pane: Pane) {
        if self.bar_sight(pane) == Some(BarSight::Seen)
            && self.frame.focused
            && self.conversation_visible()
            && let Some(channel) = self.conv(pane).selected.clone()
        {
            self.command(Command::UnreadSeen { channel });
        }
    }

    /// Core asks which messages are on screen: told once the frame with its rows is out.
    pub(super) fn answer_rows_asked(&mut self, tx: &mut Tx) {
        if self.view.rows_asked == self.open.rows_asked {
            return;
        }
        self.open.rows_asked = self.view.rows_asked;
        let Some(ask) = self.open.rows_asked else {
            return;
        };
        tx.after_presented(move |s: &mut State, _, _| {
            if s.view.rows_asked != Some(ask) {
                return;
            }
            // A pane view, the search results or a covering thread hides the list.
            let hidden = !s.conversation_visible() || s.view.search.is_some();
            let shown = if hidden {
                Vec::new()
            } else {
                s.open.shown_rows.clone()
            };
            s.command(Command::RowsShown { ask, shown });
        });
    }

    /// The channel list shows the rows `shown` now. True when the unread bar, or the clip's,
    /// comes or goes.
    pub(super) fn channel_rows_shown(&mut self, pane: Pane, shown: Vec<String>) -> bool {
        let before = self.bar_sight(pane);
        self.conv_ui_mut(pane).shown_rows = shown;
        let now = self.bar_sight(pane);
        self.see_unread(pane);
        let clip = self.check_clip_away();
        clip || (before == Some(BarSight::Above)) != (now == Some(BarSight::Above))
    }
}

pub(super) fn bar(s: &State, pane: Pane, t: &Theme) -> Option<El> {
    if s.bar_sight(pane) != Some(BarSight::Above) {
        return None;
    }
    let v = s.conv(pane);
    let channel = v.selected.clone()?;
    let label = v.unread_bar.as_ref()?.text(s.today, s.tz, s.settings.clock);
    let ink = t.on_accent;
    let part = |key: &'static str, label: String, cmd: Command| {
        clickable(
            row()
                .key(key)
                .role("button")
                .h_full()
                .px(GUTTER)
                .center_y()
                // Inside the blue bar, which fills the pane's width.
                .focus_ring(RING_W, -RING_W, ink)
                .child(
                    text(label)
                        .font(TextStyle::new(SECONDARY_FONT, 600.0))
                        .color(ink)
                        .truncate(),
                ),
            t.hover_on_accent,
            Some(move |s: &mut State| {
                // "Mark as read" takes the bar, and itself, away.
                if matches!(cmd, Command::MarkRead { .. }) {
                    s.focus_composer(pane);
                }
                s.command(cmd.clone())
            }),
        )
    };
    let jump = Command::JumpToUnread {
        channel: channel.clone(),
    };
    let bar = row()
        .key("unread-bar")
        .w_full()
        .h(BAR_H)
        .fill(t.accent_blue)
        // The label gives way; "Mark as read" stays whole.
        .child(part("unread-bar-jump", label, jump).grow(1.0).min_w(0.0))
        .child(part(
            "unread-bar-mark",
            "Mark as read".into(),
            Command::MarkRead { channel },
        ));
    Some(fade_in_out(
        col().pin(Some(0.0), Some(0.0), Some(0.0), None).child(bar),
    ))
}
