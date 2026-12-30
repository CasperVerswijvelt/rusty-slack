//! The calls for full profiles and user group members.

use slack_api::{FullProfile, ProfileChange, Result, TeamProfile};
use std::future::Future;

/// The part of [`super::SlackSource`] for profiles and people. A fake that needs none of it
/// writes `impl PeopleSource for X {}`.
pub trait PeopleSource: Send + Sync {
    /// `users.profile.get`.
    fn profile_get(&self, _user: &str) -> impl Future<Output = Result<FullProfile>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `team.profile.get`: the custom fields.
    fn team_profile(&self) -> impl Future<Output = Result<TeamProfile>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.profile.set` of your own profile; the profile as it is now.
    fn profile_set(
        &self,
        _change: &ProfileChange,
    ) -> impl Future<Output = Result<FullProfile>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Whether `profile_set` may change custom fields.
    fn fields_editable(&self) -> bool {
        crate::profile::edit::PROFILE_FIELDS_AVAILABLE
    }
    /// `users.lookupByEmail`.
    fn lookup_by_email(
        &self,
        _email: &str,
    ) -> impl Future<Output = Result<slack_api::User>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `usergroups.users.list`.
    fn usergroup_users(&self, _id: &str) -> impl Future<Output = Result<Vec<String>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
}
