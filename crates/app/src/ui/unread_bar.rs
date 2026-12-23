//! The bar pinned over a conversation whose first unread message is above the view: "N new
//! messages since 09:41" goes to it, "Mark as read" reads the conversation. It takes no room,
//! so the list never moves. When it shows is `slack_core` (`UnreadBar::sight`).

use super::{State, clickable::clickable, switcher::fade_in_out, theme::*};
use rune::{El, TextStyle, col, row, text};
use slack_core::{BarSight, Command};

pub(super) const BAR_H: f32 = z(28.0);

impl State {
    fn bar_sight(&self) -> Option<BarSight> {
        let v = self.view_state();
        let loaded = |ts: &str| v.messages.iter().rev().any(|m| m.ts == ts);
        Some(v.unread_bar.as_ref()?.sight(&self.shown_rows, loaded))
    }

    /// The room the bar takes at the top of the list right now.
    pub(super) fn unread_bar_cover(&self) -> f32 {
        match self.bar_sight() {
            Some(BarSight::Above) => BAR_H,
            _ => 0.0,
        }
    }

    /// The channel list shows the rows `shown` now. True when the bar comes or goes.
    pub(super) fn channel_rows_shown(&mut self, shown: Vec<String>) -> bool {
        let before = self.bar_sight();
        self.shown_rows = shown;
        let now = self.bar_sight();
        if now == Some(BarSight::Seen)
            && self.window_focused
            && let Some(channel) = self.view.selected.clone()
        {
            self.command(Command::UnreadSeen { channel });
        }
        (before == Some(BarSight::Above)) != (now == Some(BarSight::Above))
    }
}

pub(super) fn bar(s: &State, t: &Theme) -> Option<El> {
    if s.bar_sight() != Some(BarSight::Above) {
        return None;
    }
    let v = s.view_state();
    let channel = v.selected.clone()?;
    let label = v.unread_bar.as_ref()?.text(s.today, s.tz);
    let ink = t.sidebar_selected_text;
    let part = |key: &'static str, label: String, cmd: Command| {
        clickable(
            row()
                .key(key)
                .role("button")
                .h_full()
                .px(GUTTER)
                .center_y()
                .child(
                    text(label)
                        .font(TextStyle::new(SECONDARY_FONT, 600.0))
                        .color(ink),
                ),
            t.hover_accent,
            Some(move |s: &mut State| s.command(cmd.clone())),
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
        .child(part("unread-bar-jump", label, jump).grow(1.0))
        .child(part(
            "unread-bar-mark",
            "Mark as read".into(),
            Command::MarkRead { channel },
        ));
    Some(fade_in_out(
        col().pin(Some(0.0), Some(0.0), Some(0.0), None).child(bar),
    ))
}
