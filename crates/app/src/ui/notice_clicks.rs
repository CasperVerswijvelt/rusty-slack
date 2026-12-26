//! What a click on a notification opens.

use super::State;
use slack_core::{Command, LaterTab, NoticeTarget, ViewKind};

impl State {
    /// A notification was clicked: open its conversation, and its thread when it has one. The
    /// caller brings the window forward.
    pub fn notification_clicked(&mut self, channel: &str, thread_ts: Option<&str>) {
        self.command(Command::OpenChannel(channel.to_string()));
        if let Some(ts) = thread_ts {
            self.command(Command::OpenThread {
                channel: channel.to_string(),
                ts: ts.to_string(),
            });
        }
    }

    /// As [`State::notification_clicked`] for a notification of workspace `team`: it becomes the
    /// active one first.
    pub fn notification_clicked_in(&mut self, team: &str, channel: &str, thread_ts: Option<&str>) {
        if self.enter_workspace(team) {
            self.notification_clicked(channel, thread_ts);
        }
    }

    /// A click on a notification of workspace `team` about `target`.
    pub fn notice_clicked(&mut self, team: &str, target: NoticeTarget) {
        match target {
            NoticeTarget::Conversation { channel, thread_ts } => {
                self.notification_clicked_in(team, &channel, thread_ts.as_deref())
            }
            NoticeTarget::Message {
                channel,
                ts,
                thread_ts,
            } => {
                if self.enter_workspace(team) {
                    self.command(Command::OpenLinked {
                        channel,
                        ts: Some(ts),
                        thread_ts,
                    });
                }
            }
            NoticeTarget::Later => {
                if self.enter_workspace(team) {
                    self.open_view(ViewKind::Later(LaterTab::InProgress));
                }
            }
        }
    }

    /// Makes `team` the active workspace; false for one that is none any more.
    fn enter_workspace(&mut self, team: &str) -> bool {
        let Some(i) = self.workspaces.iter().position(|w| w.view.team_id == team) else {
            return false;
        };
        let menu_was_open = self.set_active(i);
        self.blur_on_mount(menu_was_open);
        true
    }
}
