//! Do Not Disturb and notification prefs. `users.prefs.setNotifications` is web-only; the
//! docs reference ("Phase 8", "Notifications and DND") has the shapes.

use serde_json::{Map, Value};

use crate::client::Client;
use crate::error::Result;
use crate::types::{DndInfo, NotifyTarget};

impl Client {
    /// `dnd.info` of the caller.
    pub async fn dnd_info(&self) -> Result<DndInfo> {
        self.call_with("dnd.info", &[], DndInfo::from_status).await
    }

    /// `dnd.info` of someone else. Slack documents the snooze fields for the caller only.
    pub async fn dnd_info_of(&self, user: &str) -> Result<DndInfo> {
        self.call_with("dnd.info", &[("user", user)], DndInfo::from_status)
            .await
    }

    /// `dnd.setSnooze` for `minutes`; the snooze fields of the answer.
    pub async fn dnd_set_snooze(&self, minutes: u32) -> Result<DndInfo> {
        let minutes = minutes.to_string();
        let params = [("num_minutes", minutes.as_str())];
        self.call_with("dnd.setSnooze", &params, DndInfo::from_status)
            .await
    }

    /// `dnd.endSnooze`.
    pub async fn dnd_end_snooze(&self) -> Result<()> {
        self.call_ok("dnd.endSnooze", &[]).await
    }

    /// `users.prefs.set` with several prefs at once (`prefs` as a JSON object).
    pub async fn prefs_set_many(&self, prefs: &Map<String, Value>) -> Result<()> {
        let prefs = serde_json::to_string(prefs)?;
        self.call_ok("users.prefs.set", &[("prefs", prefs.as_str())])
            .await
    }

    /// `users.prefs.setNotifications` (web-only) for one pref (`desktop`, `muted`,
    /// `temp_mute_expiration_ts`, `global_desktop`, ...). `sync` makes mobile follow.
    pub async fn prefs_set_notification(
        &self,
        name: &str,
        value: &str,
        target: &NotifyTarget,
        sync: bool,
    ) -> Result<()> {
        let sync = if sync { "true" } else { "false" };
        let mut params = vec![("name", name), ("value", value), ("sync", sync)];
        match target {
            NotifyTarget::Global => params.push(("global", "true")),
            NotifyTarget::Channel(channel) => {
                params.push(("global", "false"));
                params.push(("channel_id", channel.as_str()));
            }
        }
        self.call_ok("users.prefs.setNotifications", &params).await
    }
}
