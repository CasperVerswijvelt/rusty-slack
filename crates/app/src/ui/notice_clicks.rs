//! Posting notifications and what a click on one opens.

use super::State;
use slack_core::{Command, Status, signed_in_count};

impl State {
    /// Posts what every workspace's `Core` raised since the last wake.
    pub(super) fn post_notifications(&self) {
        let statuses: Vec<Status> = self
            .workspaces
            .iter()
            .map(|w| w.view.status.clone())
            .collect();
        let count = signed_in_count(&statuses);
        let mut notes = Vec::new();
        for w in &self.workspaces {
            let name = &w.view.workspace_name;
            let new = w.core.take_notifications().into_iter();
            notes.extend(new.map(|n| n.named_for(name, count)));
        }
        self.deliver_notifications(&notes);
    }

    /// Posts `notes`, taken together: they make one sound.
    pub fn deliver_notifications(&self, notes: &[slack_core::Notification]) {
        let mut notes = notes.to_vec();
        let sound = slack_core::batch_sounds(&mut notes);
        notes.iter().for_each(|n| self.notifier.post(n));
        if let Some(sound) = sound {
            self.sound_player.play(sound);
        }
    }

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
        // A team that is no longer a workspace has nothing to open.
        let Some(i) = self.workspaces.iter().position(|w| w.view.team_id == team) else {
            return;
        };
        let menu_was_open = self.set_active(i);
        self.blur_on_mount(menu_was_open);
        self.notification_clicked(channel, thread_ts);
    }
}
