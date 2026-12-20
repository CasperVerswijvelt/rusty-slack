//! The demo's notification prefs (T10a): mentions and DMs globally, the threads channel at
//! every message, the muted conversations in both lists, the keyword "release" and sounds on.
//! Writes change them in memory, so the read after a write shows them.

use super::Profile;
use serde_json::{Map, Value, json};
use slack_api::NotifyTarget;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The prefs `users.prefs.setNotifications` keeps in `all_notifications_prefs`.
const ALL: &str = "all_notifications_prefs";

pub(crate) struct DemoNotify {
    prefs: Mutex<Map<String, Value>>,
}

impl DemoNotify {
    pub(crate) fn new(p: &Profile) -> Self {
        let mut channels = Map::new();
        channels.insert(p.threads.into(), json!({ "desktop": "everything" }));
        for id in p.muted {
            channels.insert((*id).into(), json!({ "muted": "true" }));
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
        DemoNotify {
            prefs: Mutex::new(prefs),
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
        slot[name] = value.into();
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
