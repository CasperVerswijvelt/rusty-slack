//! Users: `users.info`, the signed-in user of `client.userBoot` and the user of a
//! `user_change`, `user_status_changed` or `user_profile_changed` event.

use serde::Deserialize;

/// A user. Status fields keep what Slack sent: `Some("")` is a cleared status, `None` is
/// absent (a partial event payload), so a merge can tell them apart.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "RawUser")]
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

#[derive(Deserialize)]
struct RawUser {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    real_name: Option<String>,
    #[serde(default)]
    is_bot: bool,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    is_admin: bool,
    #[serde(default)]
    is_owner: bool,
    #[serde(default)]
    tz: Option<String>,
    #[serde(default, deserialize_with = "lenient_i")]
    tz_offset: Option<i32>,
    #[serde(default)]
    profile: Option<RawProfile>,
}

#[derive(Deserialize)]
struct RawProfile {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    real_name: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    status_text: Option<String>,
    #[serde(default)]
    status_emoji: Option<String>,
    #[serde(default, deserialize_with = "lenient_i")]
    status_expiration: Option<i64>,
    #[serde(default)]
    image_48: Option<String>,
    #[serde(default)]
    image_72: Option<String>,
    #[serde(default)]
    image_192: Option<String>,
}

impl From<RawUser> for User {
    fn from(raw: RawUser) -> Self {
        let non_empty = |s: Option<String>| s.filter(|s| !s.is_empty());
        let profile = raw.profile.unwrap_or(RawProfile {
            title: None,
            real_name: None,
            display_name: None,
            status_text: None,
            status_emoji: None,
            status_expiration: None,
            image_48: None,
            image_72: None,
            image_192: None,
        });
        let avatar = non_empty(profile.image_72).or_else(|| non_empty(profile.image_48));
        Self {
            id: raw.id,
            name: raw.name,
            real_name: non_empty(raw.real_name).or_else(|| non_empty(profile.real_name)),
            display_name: non_empty(profile.display_name),
            is_bot: raw.is_bot,
            deleted: raw.deleted,
            is_admin: raw.is_admin,
            is_owner: raw.is_owner,
            avatar_url: avatar,
            title: non_empty(profile.title),
            tz: non_empty(raw.tz),
            tz_offset: raw.tz_offset,
            status_text: profile.status_text,
            status_emoji: profile.status_emoji,
            status_expiration: profile.status_expiration,
            image_192: non_empty(profile.image_192),
        }
    }
}

/// A whole number (negative allowed) as a number or a numeric string; anything else is none.
fn lenient_i<'de, D: serde::Deserializer<'de>, T: TryFrom<i64>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(d)?;
    Ok(value
        .and_then(|v| match v {
            serde_json::Value::Number(n) => n.as_i64(),
            serde_json::Value::String(s) => s.trim().parse().ok(),
            _ => None,
        })
        .and_then(|n| T::try_from(n).ok()))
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
