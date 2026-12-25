//! Prefs read from `client.userBoot` and `pref_change`: muted conversations and the
//! notification prefs.

use std::collections::{BTreeMap, BTreeSet};

/// Muted ids by pref, from `muted_channels` and `all_notifications_prefs` in both prefs
/// objects. A pref with no readable value is left out.
pub(super) fn muted_from_prefs(prefs: [&serde_json::Value; 2]) -> BTreeMap<String, Vec<String>> {
    let mut muted: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for prefs in prefs {
        for name in ["muted_channels", "all_notifications_prefs"] {
            if let Some(ids) = prefs.get(name).and_then(|v| muted_in_pref(name, v)) {
                muted.entry(name.to_owned()).or_default().extend(ids);
            }
        }
    }
    muted
        .into_iter()
        .map(|(name, ids)| (name, ids.into_iter().collect()))
        .collect()
}

/// The prefs notifications are decided by: levels, keywords and mute per channel, the sound,
/// followed threads,
/// the legacy lists, the Do Not Disturb schedule (with its custom days), and the VIPs.
pub const NOTIFY_PREFS: [&str; 31] = [
    "all_notifications_prefs",
    "threads_everything",
    "highlight_words",
    "mute_sounds",
    "muted_channels",
    "dnd_enabled",
    "dnd_start_hour",
    "dnd_end_hour",
    "dnd_days",
    "dnd_enabled_monday",
    "dnd_before_monday",
    "dnd_after_monday",
    "dnd_enabled_tuesday",
    "dnd_before_tuesday",
    "dnd_after_tuesday",
    "dnd_enabled_wednesday",
    "dnd_before_wednesday",
    "dnd_after_wednesday",
    "dnd_enabled_thursday",
    "dnd_before_thursday",
    "dnd_after_thursday",
    "dnd_enabled_friday",
    "dnd_before_friday",
    "dnd_after_friday",
    "dnd_enabled_saturday",
    "dnd_before_saturday",
    "dnd_after_saturday",
    "dnd_enabled_sunday",
    "dnd_before_sunday",
    "dnd_after_sunday",
    "vip_users",
];

/// The [`NOTIFY_PREFS`] present in the prefs objects; a later object wins.
pub(super) fn notify_prefs(
    prefs: [&serde_json::Value; 2],
) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    for prefs in prefs {
        for name in NOTIFY_PREFS {
            if let Some(v) = prefs.get(name).filter(|v| !v.is_null()) {
                out.insert(name.to_owned(), v.clone());
            }
        }
    }
    out
}

/// The muted conversation ids pref `name` lists, for `muted_channels` (a comma list) and
/// `all_notifications_prefs` (a JSON string, or an object, with `channels.<id>.muted == true`).
/// `None` for another pref or a value that cannot be read.
pub fn muted_in_pref(name: &str, value: &serde_json::Value) -> Option<Vec<String>> {
    use serde_json::Value;
    match name {
        "muted_channels" => Some(
            value
                .as_str()?
                .split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        "all_notifications_prefs" => {
            let parsed;
            let prefs = match value {
                Value::String(text) => {
                    parsed = serde_json::from_str::<Value>(text).ok()?;
                    &parsed
                }
                other => other,
            };
            prefs.as_object()?;
            let channels = prefs.get("channels").and_then(Value::as_object);
            Some(
                channels
                    .into_iter()
                    .flatten()
                    .filter(|(_, c)| c.get("muted").and_then(Value::as_bool) == Some(true))
                    .map(|(id, _)| id.clone())
                    .collect(),
            )
        }
        _ => None,
    }
}
