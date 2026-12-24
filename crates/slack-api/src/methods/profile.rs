//! Profiles and user group members. Replies are read as [`Value`] and picked from, so that
//! no type error can quote a private value into [`Error::Decode`].

use serde::de::Error as _;
use serde_json::Value;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::types::{FullProfile, ProfileChange, TeamProfile, strs_at};

impl Client {
    /// `users.profile.get`. Without `include_labels`, which is heavily rate limited.
    pub async fn profile_get(&self, user: &str) -> Result<FullProfile> {
        let body: Value = self.call("users.profile.get", &[("user", user)]).await?;
        Ok(FullProfile::from_value(part(&body, "profile")?))
    }

    /// `team.profile.get`: the visible custom fields.
    pub async fn team_profile(&self) -> Result<TeamProfile> {
        let params = [("visibility", "visible")];
        let body: Value = self.call("team.profile.get", &params).await?;
        Ok(TeamProfile::from_value(part(&body, "profile")?))
    }

    /// `users.profile.set` with the changed keys only; the whole profile as it is now.
    pub async fn profile_set(&self, change: &ProfileChange) -> Result<FullProfile> {
        let profile = serde_json::to_string(change)?;
        let body: Value = self
            .call("users.profile.set", &[("profile", profile.as_str())])
            .await?;
        Ok(FullProfile::from_value(part(&body, "profile")?))
    }

    /// `usergroups.users.list`: the ids of a group's members.
    pub async fn usergroup_users(&self, id: &str) -> Result<Vec<String>> {
        let body: Value = self
            .call("usergroups.users.list", &[("usergroup", id)])
            .await?;
        part(&body, "users")?;
        Ok(strs_at(&body, "users"))
    }
}

/// The object or array at `key`. A reply without it says nothing, so it is not an empty one.
fn part<'a>(body: &'a Value, key: &str) -> Result<&'a Value> {
    body.get(key)
        .filter(|v| v.is_object() || v.is_array())
        .ok_or_else(|| Error::Decode(serde_json::Error::custom(format!("no {key} in the reply"))))
}
