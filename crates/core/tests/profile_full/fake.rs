//! The fake source of the full profile tests.

use slack_api::{
    AuthTest, Conversation, ConversationCounts, ConversationKind as ConvKind, Counts, FieldDef,
    FieldKind, FieldValue, FullProfile, HistoryPage, Message, ProfileChange, ProfileSection, Team,
    TeamProfile, ThreadCounts, User, UserBoot,
};
use slack_core::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

pub const ME: &str = "U0";
pub const T1: &str = "1700000100.000000";
pub const EMAIL: &str = "zed.private@example.com";
pub const PHONE: &str = "+1 555 0142";
pub const NEW_PHONE: &str = "+1 555 0177";
pub const SECRET_FIELD: &str = "QuietCornerDesk";

/// What `users.profile.set` does.
#[derive(Clone, Copy, Default)]
pub enum Set {
    #[default]
    Apply,
    /// Refused with this code.
    Refuse(&'static str),
    /// `ok`, and the profile as it was.
    Ignore,
    /// Applied, and the answer is lost.
    Lose,
    /// Applies once released.
    Hold,
}

#[derive(Default)]
pub struct Shared {
    pub profiles: Mutex<HashMap<String, FullProfile>>,
    pub gets: Mutex<Vec<String>>,
    pub sets: Mutex<Vec<ProfileChange>>,
    pub teams: Mutex<u32>,
    pub set: Mutex<Set>,
    pub fail_get: Mutex<bool>,
    /// People whose `profile_get` waits for `release`.
    pub held: Mutex<HashSet<String>>,
    pub release: Notify,
    pub editable: bool,
}

pub struct Fake(pub Arc<Shared>, pub Mutex<Option<Realtime>>);

pub fn conv(id: &str, name: &str, kind: ConvKind, user: Option<&str>) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        is_general: None,
        user: user.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

pub fn counts(id: &str) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: false,
        mention_count: 0,
        latest: Some(T1.into()),
        last_read: Some(T1.into()),
    }
}

pub fn person(id: &str) -> User {
    let name = match id {
        ME => "Zed Quill",
        "U1" => "Ann Vale",
        "U2" => "Bo Reed",
        _ => "Helper",
    };
    User {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: Some(name.into()),
        display_name: Some(name.split(' ').next().unwrap().into()),
        title: Some("Engineer".into()),
        is_bot: id == "UBOT",
        ..Default::default()
    }
}

pub fn profile(id: &str) -> FullProfile {
    let u = person(id);
    let value = |v: &str| FieldValue {
        value: v.into(),
        alt: String::new(),
    };
    FullProfile {
        real_name: u.real_name,
        display_name: u.display_name,
        title: u.title,
        email: Some(EMAIL.into()),
        phone: Some(PHONE.into()),
        pronouns: Some("they/them".into()),
        fields: [
            ("Xdesk".to_string(), value(SECRET_FIELD)),
            ("Xboss".to_string(), value("U2")),
            ("Xsite".to_string(), value("https://example.com/zed")),
            ("Xday".to_string(), value("2021-03-05")),
            ("Xgone".to_string(), value("hidden value")),
        ]
        .into(),
        ..Default::default()
    }
}

pub fn team() -> TeamProfile {
    let field = |id: &str, ordering, label: &str, kind, section: &str| FieldDef {
        id: id.into(),
        ordering,
        label: label.into(),
        kind,
        section_id: section.into(),
        ..Default::default()
    };
    let section = |id: &str, order| ProfileSection {
        id: id.into(),
        label: id.into(),
        order,
        ..Default::default()
    };
    TeamProfile {
        sections: vec![section("Second", 2), section("First", 1)],
        fields: vec![
            field("Xsite", 0, "Website", FieldKind::Link, "Second"),
            field("Xboss", 1, "Manager", FieldKind::User, "First"),
            field("Xdesk", 0, "Desk", FieldKind::Text, "First"),
            field("Xempty", 2, "Empty", FieldKind::Text, "First"),
            field("Xday", 1, "Start date", FieldKind::Date, "Second"),
            FieldDef {
                is_hidden: true,
                ..field("Xgone", 3, "Gone", FieldKind::Text, "First")
            },
        ],
    }
}

/// What Slack does with a change.
pub fn apply(p: &mut FullProfile, c: &ProfileChange) {
    let set = |to: &mut Option<String>, from: &Option<String>| {
        if let Some(v) = from {
            // Slack answers HTML-escaped.
            *to = Some(v.replace('&', "&amp;")).filter(|v| !v.is_empty());
        }
    };
    set(&mut p.real_name, &c.real_name);
    set(&mut p.display_name, &c.display_name);
    set(&mut p.title, &c.title);
    set(&mut p.phone, &c.phone);
    for (id, f) in &c.fields {
        p.fields.insert(id.clone(), f.clone());
    }
}

impl slack_core::ChannelAdminSource for Fake {}
impl PeopleSource for Fake {
    async fn profile_get(&self, user: &str) -> slack_api::Result<FullProfile> {
        self.0.gets.lock().unwrap().push(user.into());
        // What Slack holds as it takes the call.
        let answer = self.0.profiles.lock().unwrap().get(user).cloned();
        let fail = *self.0.fail_get.lock().unwrap();
        if self.0.held.lock().unwrap().contains(user) {
            self.0.release.notified().await;
        }
        if fail {
            return Err(slack_api::Error::Slack { code: "no".into() });
        }
        Ok(answer.unwrap_or_else(|| profile(user)))
    }
    async fn team_profile(&self) -> slack_api::Result<TeamProfile> {
        *self.0.teams.lock().unwrap() += 1;
        Ok(team())
    }
    async fn profile_set(&self, change: &ProfileChange) -> slack_api::Result<FullProfile> {
        self.0.sets.lock().unwrap().push(change.clone());
        let how = *self.0.set.lock().unwrap();
        if let Set::Hold = how {
            self.0.release.notified().await;
        }
        let mut all = self.0.profiles.lock().unwrap();
        let p = all.entry(ME.into()).or_insert_with(|| profile(ME));
        match how {
            Set::Refuse(code) => Err(slack_api::Error::Slack { code: code.into() }),
            Set::Ignore => Ok(p.clone()),
            Set::Lose => {
                apply(p, change);
                Err(slack_api::Error::Stalled)
            }
            Set::Apply | Set::Hold => {
                apply(p, change);
                Ok(p.clone())
            }
        }
    }
    fn fields_editable(&self) -> bool {
        self.0.editable
    }
}

impl AppSource for Fake {}

impl SlackSource for Fake {
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.1.lock().unwrap().take()
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(person(id))
    }
    async fn open_conversation(&self, _: &[String]) -> slack_api::Result<String> {
        Ok("D9".into())
    }
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: ME.into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: None,
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        Ok(UserBoot {
            self_user: User {
                id: ME.into(),
                name: "me".into(),
                ..Default::default()
            },
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![conv("C1", "general", ConvKind::Channel, None)],
            ims: vec![conv("D1", "", ConvKind::Im, Some("U1"))],
            mpims: vec![],
            is_open: vec!["D1".into()],
            muted: Default::default(),
            channel_sort: None,
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![counts("C1")],
            mpims: vec![],
            ims: vec![counts("D1")],
            threads: ThreadCounts::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(HistoryPage {
            messages: vec![Message {
                ts: T1.into(),
                user: Some("U1".into()),
                text: "hello".into(),
                ..Default::default()
            }],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn history_range(
        &self,
        channel: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history("", 0, None).await
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        Err(slack_api::Error::Slack { code: "no".into() })
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn mark(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Unsupported)
    }
}
