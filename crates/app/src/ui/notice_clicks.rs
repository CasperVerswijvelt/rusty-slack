//! Posting notifications, taking them back, and what a click on one opens.

use super::State;
use slack_core::{
    Command, LaterTab, NoticeCommand, NoticeTarget, Status, ViewKind, signed_in_count,
};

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
        // Taken with the switch off too, so turning it on plays nothing old.
        let went = self.workspaces.iter().map(|w| w.core.take_went_out());
        if went.fold(false, |any, one| any | one) && self.settings.send_sound {
            self.sound_player.play(slack_core::SEND_SOUND);
        }
        // After the posts, so one taken back at once is there to take.
        for w in &self.workspaces {
            self.withdraw_notifications(&w.core);
        }
    }

    /// Removes what `core` says was read, deleted or signed out.
    pub(super) fn withdraw_notifications(&self, core: &slack_core::Core) {
        let ids = core.take_withdrawn();
        if !ids.is_empty() {
            self.notifier.remove(&ids);
        }
    }

    /// The ids an earlier run left in the system's list: their workspaces take them over.
    pub fn adopt_notifications(&self, ids: &[String]) {
        for w in &self.workspaces {
            w.core
                .send(Command::Notices(NoticeCommand::Adopt(ids.to_vec())));
        }
    }

    /// Posts `notes`, taken together: they make one sound.
    pub fn deliver_notifications(&self, notes: &[slack_core::Notification]) {
        let mut notes = notes.to_vec();
        let sound = slack_core::batch_sounds(&mut notes);
        let posted: Vec<_> = notes.iter().filter(|n| !n.quiet).collect();
        posted.iter().for_each(|n| self.notifier.post(n));
        let wanted = self.settings.notifications.flash_taskbar;
        if slack_core::flash(wanted, !posted.is_empty(), self.front.is_some()) {
            self.badge_sink.flash();
        }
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
    pub(super) fn enter_workspace(&mut self, team: &str) -> bool {
        let Some(i) = self.workspaces.iter().position(|w| w.view.team_id == team) else {
            return false;
        };
        let menu_was_open = self.set_active(i);
        self.blur_on_mount(menu_was_open);
        true
    }
}
