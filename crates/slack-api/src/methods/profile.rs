//! Profiles and user group members. Replies are read as [`Value`] and picked from, so that
//! no type error can quote a private value into [`crate::Error::Decode`].

use serde_json::Value;

use crate::client::Client;
use crate::decode::Read;
use crate::error::Result;
use crate::types::{FullProfile, ProfileChange, TeamProfile, User, need_obj, strs_at};

impl Client {
    /// `users.profile.get`. Without `include_labels`, which is heavily rate limited.
    pub async fn profile_get(&self, user: &str) -> Result<FullProfile> {
        let read = |v: &Value| part(v, "profile").map(FullProfile::from_value);
        self.call_for("users.profile.get", &[("user", user)], "profile", read)
            .await
    }

    /// `team.profile.get`: the visible custom fields.
    pub async fn team_profile(&self) -> Result<TeamProfile> {
        let params = [("visibility", "visible")];
        let read = |v: &Value| part(v, "profile").map(TeamProfile::from_value);
        self.call_for("team.profile.get", &params, "profile", read)
            .await
    }

    /// `users.profile.set` with the changed keys only; the whole profile as it is now.
    pub async fn profile_set(&self, change: &ProfileChange) -> Result<FullProfile> {
        let profile = serde_json::to_string(change)?;
        let params = [("profile", profile.as_str())];
        let read = |v: &Value| part(v, "profile").map(FullProfile::from_value);
        self.call_for("users.profile.set", &params, "profile", read)
            .await
    }

    /// `users.lookupByEmail`: the person with that address, or `users_not_found`.
    pub async fn lookup_by_email(&self, email: &str) -> Result<User> {
        let read = |v: &Value| need_obj(v, "user").and_then(User::read);
        self.call_for("users.lookupByEmail", &[("email", email)], "user", read)
            .await
    }

    /// `usergroups.users.list`: the ids of a group's members.
    pub async fn usergroup_users(&self, id: &str) -> Result<Vec<String>> {
        let read = |v: &Value| part(v, "users").map(|_| strs_at(v, "users"));
        self.call_for("usergroups.users.list", &[("usergroup", id)], "users", read)
            .await
    }
}

/// The object or array at `key`. A reply without it says nothing, so it is not an empty one.
fn part<'a>(body: &'a Value, key: &str) -> Option<&'a Value> {
    body.get(key).filter(|v| v.is_object() || v.is_array())
}
