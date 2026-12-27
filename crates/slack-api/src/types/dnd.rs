//! Do Not Disturb state (`dnd.info`, `dnd.setSnooze`, the `dnd_updated` event) and the
//! target of a notification pref write.

use serde_json::Value;

use super::value::{bool_at, flag_at, int_at, needed};
use crate::gateway::Presence;

/// Your own presence (`users.getPresence` without a user).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnPresence {
    /// What others see.
    pub presence: Presence,
    /// Set to away by hand, not by idling.
    pub manual_away: bool,
}

impl OwnPresence {
    /// `None` when the reply does not say whether away was set by hand: that is not a no.
    pub(crate) fn from_reply(v: &Value) -> Option<Self> {
        Some(Self {
            presence: Presence::parse(v)?,
            manual_away: needed(v, "manual_away", "a bool", flag_at(v, "manual_away"))?,
        })
    }
}

/// Do Not Disturb state, the caller's or someone else's. Times are unix seconds; a field Slack
/// leaves out is `None` or false. `dnd.setSnooze` answers only the snooze fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DndInfo {
    /// The schedule is on.
    pub dnd_enabled: bool,
    pub next_start: Option<i64>,
    pub next_end: Option<i64>,
    /// A manual pause is on.
    pub snooze_enabled: bool,
    pub snooze_end: Option<i64>,
    pub snooze_indefinite: bool,
}

impl DndInfo {
    /// The object with the status fields: a `dnd.info` reply, or `dnd_status` of an event.
    pub(crate) fn from_status(v: &Value) -> Self {
        Self {
            dnd_enabled: bool_at(v, "dnd_enabled"),
            next_start: int_at(v, "next_dnd_start_ts"),
            next_end: int_at(v, "next_dnd_end_ts"),
            snooze_enabled: bool_at(v, "snooze_enabled"),
            snooze_end: int_at(v, "snooze_endtime").filter(|t| *t > 0),
            snooze_indefinite: bool_at(v, "snooze_is_indefinite"),
        }
    }
}

/// Where `users.prefs.setNotifications` writes: the global prefs or one channel's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyTarget {
    Global,
    Channel(String),
}
