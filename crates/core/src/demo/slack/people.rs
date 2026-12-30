//! [`DemoSource`] as a [`PeopleSource`].

use super::*;
use crate::source::PeopleSource;
use slack_api::{FullProfile, ProfileChange, TeamProfile};

impl PeopleSource for DemoSource {
    async fn profile_get(&self, user: &str) -> slack_api::Result<FullProfile> {
        crate::demo::lag().await;
        self.full_profile(user)
    }
    async fn team_profile(&self) -> slack_api::Result<TeamProfile> {
        Ok(crate::demo::people::team_profile())
    }
    async fn profile_set(&self, change: &ProfileChange) -> slack_api::Result<FullProfile> {
        self.change_profile(change)
    }
    fn fields_editable(&self) -> bool {
        true
    }
    /// Each invented person's address is their handle at example.com.
    async fn lookup_by_email(&self, email: &str) -> slack_api::Result<slack_api::User> {
        let is = |name: &str| email.eq_ignore_ascii_case(&format!("{name}@example.com"));
        let found = self.p.users.iter().find(|u| is(u.1));
        let missing = || slack_api::Error::Slack {
            code: "users_not_found".into(),
        };
        self.person(found.ok_or_else(missing)?.0)
    }
    async fn usergroup_users(&self, id: &str) -> slack_api::Result<Vec<String>> {
        self.groups(true)
            .into_iter()
            .find(|g| g.id == id)
            .map(|g| g.users)
            .ok_or_else(|| slack_api::Error::Slack {
                code: "no_such_subteam".into(),
            })
    }
}
