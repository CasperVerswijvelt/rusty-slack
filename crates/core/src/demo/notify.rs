//! The demo's notification prefs (T10a): mentions and DMs globally, the threads channel at
//! every message, the muted conversations in both lists, a few more exceptions, the keyword "release" and sounds on;
//! Do Not Disturb (T10b): a weekday schedule from 22:00 to 08:00, saved but off so the demo's
//! notifications and snaps do not depend on the hour, and no snooze at start. Writes and
//! snoozes change them in memory, so the read after a write shows them.

use super::Profile;
use serde_json::{Map, Value, json};
use slack_api::{DndInfo, NotifyTarget};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The prefs `users.prefs.setNotifications` keeps in `all_notifications_prefs`.
const ALL: &str = "all_notifications_prefs";

pub(crate) struct DemoNotify {
    prefs: Mutex<Map<String, Value>>,
    /// The snooze's end (unix seconds) while one is on.
    snooze: Mutex<Option<i64>>,
}

impl DemoNotify {
    pub(crate) fn new(p: &Profile) -> Self {
        let mut channels = Map::new();
        channels.insert(p.threads.into(), json!({ "desktop": "everything" }));
        for id in p.muted {
            channels.insert((*id).into(), json!({ "muted": "true" }));
        }
        if p.team_id == super::MAIN.team_id {
            // The other exceptions: a group at mentions, a DM at every message and a channel
            // muted until tomorrow morning.
            let morning = (crate::saved::now_secs() / 86_400 + 1) * 86_400 + 9 * 3600;
            channels.insert("GDEMO1".into(), json!({ "desktop": "mentions_dms" }));
            channels.insert("DDEMO2".into(), json!({ "desktop": "everything" }));
            channels.insert(
                "CDEMOANN".into(),
                json!({ "temp_mute_expiration_ts": morning.to_string() }),
            );
        }
        let all = json!({
            "global": {
                "global_desktop": "mentions_dms",
                "global_mpdm_desktop": "everything",
                "global_keywords": "release",
            },
            "channels": channels,
        });
        let mut prefs = Map::new();
        prefs.insert(ALL.into(), all.to_string().into());
        prefs.insert("muted_channels".into(), p.muted.join(",").into());
        prefs.insert("mute_sounds".into(), false.into());
        prefs.insert("vip_users".into(), p.vips.join(",").into());
        prefs.insert("dnd_enabled".into(), false.into());
        prefs.insert("dnd_start_hour".into(), "22:00".into());
        prefs.insert("dnd_end_hour".into(), "8:00".into());
        prefs.insert("dnd_days".into(), "weekdays".into());
        DemoNotify {
            prefs: Mutex::new(prefs),
            snooze: Mutex::new(None),
        }
    }

    /// `dnd.info`: the snooze only; the schedule comes from the prefs.
    pub(crate) fn dnd_info(&self) -> DndInfo {
        let end = *self.snooze.lock().unwrap();
        DndInfo {
            dnd_enabled: true,
            snooze_enabled: end.is_some(),
            snooze_end: end,
            ..Default::default()
        }
    }

    /// `dnd.setSnooze` for `minutes` from now.
    pub(crate) fn set_snooze(&self, minutes: u32) -> DndInfo {
        let end = crate::saved::now_secs() + i64::from(minutes) * 60;
        *self.snooze.lock().unwrap() = Some(end);
        self.dnd_info()
    }

    pub(crate) fn end_snooze(&self) {
        *self.snooze.lock().unwrap() = None;
    }

    /// `users.prefs.set` with several prefs: the notification ones are kept.
    pub(crate) fn set_many(&self, prefs: &Map<String, Value>) {
        let mut held = self.prefs.lock().unwrap();
        for (name, value) in prefs {
            if slack_api::NOTIFY_PREFS.contains(&name.as_str()) && name != ALL {
                held.insert(name.clone(), value.clone());
            }
        }
    }

    pub(crate) fn prefs(&self) -> Map<String, Value> {
        self.prefs.lock().unwrap().clone()
    }

    /// The muted ids by pref, as userBoot gives them.
    pub(crate) fn muted(&self) -> BTreeMap<String, Vec<String>> {
        self.prefs()
            .iter()
            .filter_map(|(name, v)| Some((name.clone(), slack_api::muted_in_pref(name, v)?)))
            .filter(|(_, ids)| !ids.is_empty())
            .collect()
    }

    /// `users.prefs.setNotifications` for one pref.
    pub(crate) fn set_notification(&self, name: &str, value: &str, target: &NotifyTarget) {
        let mut prefs = self.prefs.lock().unwrap();
        let mut all: Value = prefs
            .get(ALL)
            .and_then(Value::as_str)
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_else(|| json!({}));
        let slot = match target {
            NotifyTarget::Global => &mut all["global"],
            NotifyTarget::Channel(id) => &mut all["channels"][id.as_str()],
        };
        // Slack keeps `muted` as a boolean, and reading the prefs again drops a string.
        slot[name] = match name {
            "muted" => Value::Bool(value == "true"),
            _ => value.into(),
        };
        prefs.insert(ALL.into(), all.to_string().into());
    }

    /// `users.prefs.set` of a notification pref; false for another pref.
    pub(crate) fn set_pref(&self, name: &str, value: &str) -> bool {
        if !slack_api::NOTIFY_PREFS.contains(&name) || name == ALL {
            return false;
        }
        let value = match name {
            "mute_sounds" => Value::Bool(value == "true"),
            _ => value.into(),
        };
        self.prefs.lock().unwrap().insert(name.into(), value);
        true
    }
}
