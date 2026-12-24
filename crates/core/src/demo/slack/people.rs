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
        crate::profile::edit::profile_fields_available(true)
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
