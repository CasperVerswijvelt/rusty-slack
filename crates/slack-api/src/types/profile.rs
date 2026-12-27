//! Users: `users.info`, the signed-in user of `client.userBoot` and the user of a
//! `user_change`, `user_status_changed` or `user_profile_changed` event.

use serde_json::Value;

use super::value::{bool_at, int_at, need_str, num_at, raw_str_at, str_at};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(User);

/// A user. Status fields keep what Slack sent: `Some("")` is a cleared status, `None` is
/// absent (a partial event payload), so a merge can tell them apart.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct User {
    pub id: String,
    /// Handle.
    pub name: String,
    pub real_name: Option<String>,
    /// Profile display name; `None` when unset.
    pub display_name: Option<String>,
    pub is_bot: bool,
    pub deleted: bool,
    /// Workspace admin or owner (`users.info`, `client.userBoot` self). Not stored in the cache.
    pub is_admin: bool,
    pub is_owner: bool,
    /// Profile image, 72 px (falls back to 48 px).
    pub avatar_url: Option<String>,
    /// Job title.
    pub title: Option<String>,
    /// IANA zone, such as `Europe/Brussels`.
    pub tz: Option<String>,
    /// Seconds east of UTC.
    pub tz_offset: Option<i32>,
    pub status_text: Option<String>,
    /// `:name:`.
    pub status_emoji: Option<String>,
    /// Unix seconds; 0 never.
    pub status_expiration: Option<i64>,
    /// Profile image, 192 px.
    pub image_192: Option<String>,
}

impl Read for User {
    const NEEDS: &'static str = "user id";

    fn read(v: &Value) -> Option<Self> {
        let profile = v.get("profile").unwrap_or(&Value::Null);
        Some(Self {
            id: need_str(v, "id")?,
            name: str_at(v, "name").unwrap_or_default(),
            real_name: str_at(v, "real_name").or_else(|| str_at(profile, "real_name")),
            display_name: str_at(profile, "display_name"),
            is_bot: bool_at(v, "is_bot"),
            deleted: bool_at(v, "deleted"),
            is_admin: bool_at(v, "is_admin"),
            is_owner: bool_at(v, "is_owner"),
            avatar_url: str_at(profile, "image_72").or_else(|| str_at(profile, "image_48")),
            title: str_at(profile, "title"),
            tz: str_at(v, "tz"),
            tz_offset: num_at(v, "tz_offset"),
            status_text: raw_str_at(profile, "status_text"),
            status_emoji: raw_str_at(profile, "status_emoji"),
            status_expiration: int_at(profile, "status_expiration"),
            image_192: str_at(profile, "image_192"),
        })
    }
}

/// One page of a people search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeoplePage {
    pub people: Vec<User>,
    /// `None` when the page is full: there may be more than Slack gave.
    pub total: Option<u32>,
    pub page: u32,
    pub has_more: bool,
}
