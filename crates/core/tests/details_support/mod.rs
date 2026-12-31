//! A fake Slack for the conversation details tests: channels C1 (#general), C2 (#project,
//! created by you), C3 (#random, created by Ann), P1 (private #secret) and the DM D1 with Ann;
//! `conversations.info`, member pages, the edge `users/list`, permissions and every write the
//! test can hold or refuse; a channel-fed gateway. Paused tokio time, no network.

#![allow(dead_code)]

use slack_api::{
    AuthTest, ChannelInfo, ChannelsPage, Conversation, ConversationCounts, ConversationInfo,
    ConversationKind as ConvKind, ConversationNote, Counts, EdgeFilter, Event, GatewayEvent,
    HistoryPage, Message, Team, ThreadCounts, User, UserBoot, UserGroup,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

pub const ME: &str = "U0";
pub const ANN_PICTURE: &str = "https://avatars.slack-edge.com/ann_72.png";

#[derive(Default)]
pub struct Shared {
    /// What `conversations.info` answers, by channel; a missing one is `channel_not_found`.
    pub infos: Mutex<HashMap<String, ConversationInfo>>,
    pub info_calls: AtomicUsize,
    /// The pages of `conversations.members`; the cursor is the next page's index.
    pub member_pages: Mutex<Vec<Vec<String>>>,
    pub member_calls: AtomicUsize,
    /// `users.info` fails for this person.
    pub unnamed: Mutex<Option<&'static str>>,
    /// `users.info` waits for `release_users` while set.
    pub hold_users: AtomicBool,
    pub release_users: Notify,
    /// An error code for `conversations.members`.
    pub members_error: Mutex<Option<&'static str>>,
    /// The edge `users/list` pages of everyone; the marker is `m<next index>`.
    pub edge_pages: Mutex<Vec<Vec<User>>>,
    /// The edge apps: a list, or an error code.
    pub edge_apps: Mutex<Option<Result<Vec<User>, &'static str>>>,
    /// Each edge call as words: `<scope> <channel> <filter> <marker>`.
    pub edge_calls: Mutex<Vec<String>>,
    /// The `permissions.info` names that are allowed; `None` fails the call.
    pub allowed: Mutex<Option<Vec<String>>>,
    pub perm_calls: Mutex<Vec<String>>,
    /// The users `users.info` was asked for.
    pub user_calls: Mutex<Vec<String>>,
    /// The writes in order as words: `topic C2 text`, `purpose`, `rename C2 name`, `invite C2
    /// U3,U4`, `kick C2 U2`, `archive C2`, `leave C2`.
    pub writes: Mutex<Vec<String>>,
    /// The error code every write answers with.
    pub write_error: Mutex<Option<&'static str>>,
    /// An invite naming one of these people fails as a whole, with their code.
    pub invite_errors: Mutex<Vec<(&'static str, &'static str)>>,
    /// Writes wait for `release` while set.
    pub hold: AtomicBool,
    pub release: Notify,
    /// You are a workspace admin.
    pub admin: AtomicBool,
    /// `conversations.info` waits for `release_info` while set.
    /// `conversations.members` waits for `release_members` while set.
    pub hold_members: AtomicBool,
    pub release_members: Notify,
    pub hold_info: AtomicBool,
    pub release_info: Notify,
    /// What `usergroups.list` answers.
    pub groups: Mutex<Vec<UserGroup>>,
    /// What `usergroups.users.list` answers; `None` fails.
    pub group_members: Mutex<Option<Vec<String>>>,
    pub group_member_calls: AtomicUsize,
    /// The emails `users.lookupByEmail` was asked for; each waits for `release_lookups` while
    /// `hold_lookups` is set, and nobody has any.
    pub lookups: Mutex<Vec<String>>,
    pub hold_lookups: AtomicBool,
    pub release_lookups: Notify,
    /// What `conversations.open` answers is `D2`; it waits for `release_open` while set.
    pub hold_open: AtomicBool,
    pub release_open: Notify,
    /// The blocks of each message posted, as JSON, after its channel.
    pub posted: Mutex<Vec<(String, String)>>,
    /// What the edge people search of `/msg` answers; `None` is no such call here.
    pub edge_found: Mutex<Option<Vec<User>>>,
    /// What the edge people search answers; `None` fails.
    pub found: Mutex<Option<Vec<User>>>,
    /// The people searches as `<query>|<page>`.
    pub people_queries: Mutex<Vec<String>>,
    /// People searches wait for `release_people` while set.
    pub hold_people: AtomicBool,
    pub release_people: Notify,
    /// The archived channels, in boot, `conversations.info` and the list.
    pub archived: Mutex<HashSet<String>>,
    /// The channels made private since the start.
    pub private: Mutex<HashSet<String>>,
    /// `client.userBoot` holds its answer until `release_boot` while set.
    pub hold_boot: AtomicBool,
    pub release_boot: Notify,
    /// Holds a channel list that was read.
    pub hold_list: AtomicBool,
    pub release_list: Notify,
    /// The calls Slack does not document work.
    pub make_private_on: AtomicBool,
    pub posting_on: AtomicBool,
    /// `usergroups.list` fails while set.
    pub fail_groups: AtomicBool,
}

pub fn user(id: &str) -> User {
    let (display, real) = match id {
        "U0" => ("Me", "Me Myself"),
        "U1" => ("Ann", "Ann Archer"),
        "U2" => ("Bob", "Bob Baker"),
        "U3" => ("Cy", "Cy Clark"),
        "U4" => ("Di", "Di Dunn"),
        "U5" => ("Ed", "Ed Ellis"),
        "U6" => ("Flo", "Flo Field"),
        _ => ("", ""),
    };
    User {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: Some(real).filter(|s| !s.is_empty()).map(Into::into),
        display_name: Some(display).filter(|s| !s.is_empty()).map(Into::into),
        tz: (id == "U1").then_some("Asia/Tokyo".into()),
        is_bot: id == "UB",
        deleted: id == "UD",
        ..Default::default()
    }
}

pub fn app(id: &str, name: &str, tagline: &str) -> User {
    User {
        id: id.into(),
        name: name.to_lowercase(),
        real_name: Some(name.into()),
        title: Some(tagline.into()),
        is_bot: true,
        ..Default::default()
    }
}

/// `conversations.info` of a channel; `created` is 2026-05-17 12:00 UTC.
pub fn info(id: &str, name: &str, creator: &str) -> ConversationInfo {
    ConversationInfo {
        id: id.into(),
        name: name.into(),
        is_member: Some(true),
        user: None,
        creator: Some(creator.into()),
        created: Some(1_779_019_200),
        topic: ConversationNote {
            value: "Ship it".into(),
            creator: Some(creator.into()),
            last_set: Some(1_779_019_300),
        },
        purpose: ConversationNote {
            value: "Project work".into(),
            ..Default::default()
        },
        num_members: Some(5),
        ..Default::default()
    }
}

impl Shared {
    /// Info for C1 (general), C2 (created by you), C3 (Ann) and P1 (private, Ann); five
    /// members U0 to U4 in one page; both permissions allowed.
    pub fn plain() -> Shared {
        let s = Shared::default();
        {
            let mut i = s.infos.lock().unwrap();
            let mut general = info("C1", "general", "U1");
            general.is_general = true;
            i.insert("C1".into(), general);
            i.insert("C2".into(), info("C2", "project", ME));
            i.insert("C3".into(), info("C3", "random", "U1"));
            let mut secret = info("P1", "secret", "U1");
            secret.is_private = true;
            i.insert("P1".into(), secret);
        }
        *s.member_pages.lock().unwrap() =
            vec![["U0", "U1", "U2", "U3", "U4"].map(String::from).to_vec()];
        *s.allowed.lock().unwrap() = Some(vec!["RENAME_CHANNEL".into(), "ARCHIVE_CHANNEL".into()]);
        s
    }

    pub fn set_apps(&self, apps: Result<Vec<User>, &'static str>) {
        *self.edge_apps.lock().unwrap() = Some(apps);
    }

    pub fn info_mut(&self, id: &str, f: impl FnOnce(&mut ConversationInfo)) {
        f(self.infos.lock().unwrap().get_mut(id).unwrap());
    }

    pub fn set_archived(&self, id: &str, archived: bool) {
        let mut all = self.archived.lock().unwrap();
        match archived {
            true => all.insert(id.into()),
            false => all.remove(id),
        };
    }

    pub fn writes(&self) -> Vec<String> {
        self.writes.lock().unwrap().clone()
    }
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

pub fn conv(
    id: &str,
    name: &str,
    kind: ConvKind,
    private: bool,
    peer: Option<&str>,
) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: private,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        is_general: None,
        user: peer.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

fn listed(id: &str, name: &str) -> ChannelInfo {
    ChannelInfo {
        id: id.into(),
        name: name.into(),
        is_private: false,
        is_archived: false,
        is_member: true,
        num_members: None,
        topic: None,
        purpose: None,
        created: None,
    }
}

fn counts(id: &str) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: false,
        mention_count: 0,
        latest: None,
        last_read: None,
    }
}

/// `503` is a lost answer.
fn slack(code: &str) -> slack_api::Error {
    match code {
        "503" => slack_api::Error::Status(503),
        _ => slack_api::Error::Slack { code: code.into() },
    }
}

impl Fake {
    /// A write: logged, held while the test says so, refused with its error code.
    async fn write(&self, call: String) -> slack_api::Result<()> {
        self.s.writes.lock().unwrap().push(call);
        if self.s.hold.load(Ordering::SeqCst) {
            self.s.release.notified().await;
        }
        match *self.s.write_error.lock().unwrap() {
            Some(code) => Err(slack(code)),
            None => Ok(()),
        }
    }
}

impl AppSource for Fake {}
impl ChannelAdminSource for Fake {
    async fn conversation_unarchive(&self, channel: &str) -> slack_api::Result<()> {
        self.write(format!("unarchive {channel}")).await?;
        self.s.set_archived(channel, false);
        Ok(())
    }
    async fn conversation_make_private(&self, channel: &str) -> slack_api::Result<()> {
        self.write(format!("private {channel}")).await?;
        self.s.private.lock().unwrap().insert(channel.into());
        Ok(())
    }
    fn can_make_private(&self) -> bool {
        self.s.make_private_on.load(Ordering::SeqCst)
    }
    async fn posting_permissions(&self, _: &str) -> slack_api::Result<Posting> {
        Ok(Posting::default())
    }
    async fn set_posting_permissions(&self, channel: &str, p: &Posting) -> slack_api::Result<()> {
        let (post, threads, mentions) = (p.post, p.threads, p.mentions);
        self.write(format!("posting {channel} {post:?} {threads:?} {mentions}"))
            .await
    }
    fn posting_editable(&self) -> bool {
        self.s.posting_on.load(Ordering::SeqCst)
    }
}
impl PeopleSource for Fake {
    async fn lookup_by_email(&self, email: &str) -> slack_api::Result<User> {
        self.s.lookups.lock().unwrap().push(email.into());
        if self.s.hold_lookups.load(Ordering::SeqCst) {
            self.s.release_lookups.notified().await;
        }
        Err(slack("users_not_found"))
    }

    async fn usergroup_users(&self, _: &str) -> slack_api::Result<Vec<String>> {
        self.s.group_member_calls.fetch_add(1, Ordering::SeqCst);
        let answer = self.s.group_members.lock().unwrap().clone();
        answer.ok_or_else(|| slack("internal_error"))
    }
}

impl SlackSource for Fake {
    async fn usergroups_list(&self, _: bool) -> slack_api::Result<Vec<UserGroup>> {
        if self.s.fail_groups.load(Ordering::SeqCst) {
            return Err(slack("internal_error"));
        }
        Ok(self.s.groups.lock().unwrap().clone())
    }
    async fn search_people(
        &self,
        _: &str,
        query: &str,
        page: u32,
    ) -> slack_api::Result<slack_api::PeoplePage> {
        let call = format!("{query}|{page}");
        self.s.people_queries.lock().unwrap().push(call);
        // What the server knew when it was asked.
        let found = self.s.found.lock().unwrap().clone();
        if self.s.hold_people.load(Ordering::SeqCst) {
            self.s.release_people.notified().await;
        }
        let people = found.ok_or_else(|| slack("internal_error"))?;
        Ok(slack_api::PeoplePage {
            people,
            total: None,
            page,
            has_more: false,
        })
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
        let mut me = user(ME);
        me.is_admin = self.s.admin.load(Ordering::SeqCst);
        let mut boot = UserBoot {
            self_user: me,
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![
                conv("C1", "general", ConvKind::Channel, false, None),
                conv("C2", "project", ConvKind::Channel, false, None),
                conv("C3", "random", ConvKind::Channel, false, None),
                conv("P1", "secret", ConvKind::Channel, true, None),
            ],
            ims: vec![conv("D1", "", ConvKind::Im, true, Some("U1"))],
            mpims: vec![],
            is_open: vec!["D1".into()],
            muted: Default::default(),
            channel_sort: None,
            sidebar_behavior: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        };
        for c in &mut boot.channels {
            c.is_archived = self.s.archived.lock().unwrap().contains(&c.id);
            c.is_private |= self.s.private.lock().unwrap().contains(&c.id);
        }
        // What the server knew when it was asked.
        if self.s.hold_boot.load(Ordering::SeqCst) {
            self.s.release_boot.notified().await;
        }
        Ok(boot)
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: ["C1", "C2", "C3", "P1"].map(counts).to_vec(),
            mpims: vec![],
            ims: vec![counts("D1")],
            threads: ThreadCounts::default(),
        })
    }
    async fn open_conversation(&self, users: &[String]) -> slack_api::Result<String> {
        let call = format!("open {}", users.join(","));
        self.s.writes.lock().unwrap().push(call);
        if self.s.hold_open.load(Ordering::SeqCst) {
            self.s.release_open.notified().await;
        }
        Ok("D2".into())
    }
    async fn post_blocks(
        &self,
        channel: &str,
        blocks: &[slack_api::RichTextBlock],
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<slack_api::PostedMessage> {
        let body = serde_json::to_string(blocks).unwrap();
        self.s.posted.lock().unwrap().push((channel.into(), body));
        Err(slack("internal_error"))
    }
    async fn edge_users_search(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<Vec<User>> {
        let found = self.s.edge_found.lock().unwrap().clone();
        found.ok_or(slack_api::Error::Unsupported)
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(HistoryPage {
            messages: vec![],
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        self.s.user_calls.lock().unwrap().push(id.into());
        let released = self.s.release_users.notified();
        if self.s.hold_users.load(Ordering::SeqCst) {
            released.await;
        }
        if *self.s.unnamed.lock().unwrap() == Some(id) {
            return Err(slack("user_not_found"));
        }
        let mut u = user(id);
        // Ann has a picture here; the edge replies carry none.
        u.avatar_url = (id == "U1").then(|| ANN_PICTURE.into());
        Ok(u)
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
        channel: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn post_message(
        &self,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        match *self.s.write_error.lock().unwrap() {
            Some(code) => Err(slack(code)),
            None => Err(slack_api::Error::Unsupported),
        }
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
    async fn conversation_info(&self, channel: &str) -> slack_api::Result<ConversationInfo> {
        self.s.info_calls.fetch_add(1, Ordering::SeqCst);
        if self.s.hold_info.load(Ordering::SeqCst) {
            self.s.release_info.notified().await;
        }
        let found = self.s.infos.lock().unwrap().get(channel).cloned();
        let mut found = found.ok_or_else(|| slack("channel_not_found"))?;
        found.is_archived |= self.s.archived.lock().unwrap().contains(channel);
        found.is_private |= self.s.private.lock().unwrap().contains(channel);
        Ok(found)
    }
    async fn conversation_members(
        &self,
        _: &str,
        cursor: Option<&str>,
    ) -> slack_api::Result<(Vec<String>, Option<String>)> {
        self.s.member_calls.fetch_add(1, Ordering::SeqCst);
        if self.s.hold_members.load(Ordering::SeqCst) {
            self.s.release_members.notified().await;
        }
        if let Some(code) = *self.s.members_error.lock().unwrap() {
            return Err(slack(code));
        }
        let pages = self.s.member_pages.lock().unwrap();
        let at: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let next = (at + 1 < pages.len()).then(|| (at + 1).to_string());
        Ok((pages.get(at).cloned().unwrap_or_default(), next))
    }
    async fn conversation_invite(&self, channel: &str, users: &[String]) -> slack_api::Result<()> {
        self.write(format!("invite {channel} {}", users.join(",")))
            .await?;
        let refused = self.s.invite_errors.lock().unwrap();
        match refused.iter().find(|(id, _)| users.iter().any(|u| u == id)) {
            Some((_, code)) => Err(slack(code)),
            None => Ok(()),
        }
    }
    async fn conversation_kick(&self, channel: &str, user: &str) -> slack_api::Result<()> {
        self.write(format!("kick {channel} {user}")).await
    }
    /// The team's channel list: C2 alone.
    async fn conversations_list(
        &self,
        _: Option<&str>,
        _: u32,
        _: slack_api::ChannelListing,
    ) -> slack_api::Result<ChannelsPage> {
        let project = ChannelInfo {
            is_archived: self.s.archived.lock().unwrap().contains("C2"),
            ..listed("C2", "project")
        };
        if self.s.hold_list.load(Ordering::SeqCst) {
            self.s.release_list.notified().await;
        }
        Ok(ChannelsPage {
            channels: vec![project],
            next_cursor: None,
        })
    }
    async fn join(&self, channel: &str) -> slack_api::Result<ChannelInfo> {
        Ok(listed(channel, "project"))
    }
    async fn conversation_rename(&self, channel: &str, name: &str) -> slack_api::Result<String> {
        self.write(format!("rename {channel} {name}")).await?;
        Ok(name.into())
    }
    async fn set_topic(&self, channel: &str, topic: &str) -> slack_api::Result<()> {
        self.write(format!("topic {channel} {topic}")).await
    }
    async fn set_purpose(&self, channel: &str, purpose: &str) -> slack_api::Result<()> {
        self.write(format!("purpose {channel} {purpose}")).await
    }
    async fn archive(&self, channel: &str) -> slack_api::Result<()> {
        self.write(format!("archive {channel}")).await?;
        self.s.set_archived(channel, true);
        Ok(())
    }
    async fn leave(&self, channel: &str) -> slack_api::Result<()> {
        self.write(format!("leave {channel}")).await
    }
    async fn permissions_info(
        &self,
        _: &str,
        channel: Option<&str>,
        names: &[&str],
    ) -> slack_api::Result<Vec<String>> {
        self.s.perm_calls.lock().unwrap().push(format!(
            "{} {}",
            channel.unwrap_or("-"),
            names.join(",")
        ));
        match self.s.allowed.lock().unwrap().clone() {
            Some(allowed) => Ok(allowed
                .into_iter()
                .filter(|a| names.contains(&a.as_str()))
                .collect()),
            None => Err(slack("internal_error")),
        }
    }
    async fn edge_channel_users(
        &self,
        scope_id: &str,
        channel: &str,
        filter: EdgeFilter,
        marker: Option<&str>,
    ) -> slack_api::Result<(Vec<User>, Option<String>)> {
        self.s.edge_calls.lock().unwrap().push(format!(
            "{scope_id} {channel} {filter:?} {}",
            marker.unwrap_or("-")
        ));
        if filter == EdgeFilter::Apps {
            return match self
                .s
                .edge_apps
                .lock()
                .unwrap()
                .clone()
                .unwrap_or(Ok(Vec::new()))
            {
                Ok(apps) => Ok((apps, None)),
                Err(code) => Err(slack(code)),
            };
        }
        let pages = self.s.edge_pages.lock().unwrap();
        let at: usize = marker
            .and_then(|m| m.strip_prefix('m')?.parse().ok())
            .unwrap_or(0);
        let next = (at + 1 < pages.len()).then(|| format!("m{}", at + 1));
        Ok((pages.get(at).cloned().unwrap_or_default(), next))
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

pub struct Run {
    pub core: Core,
    pub n: Arc<Notify>,
    gw: UnboundedSender<GatewayEvent>,
    pub s: Arc<Shared>,
    /// How often core said the view changed.
    pub changes: Arc<AtomicUsize>,
}

impl Run {
    pub fn send(&self, cmd: Command) {
        self.core.send(cmd);
    }

    pub fn gateway(&self, e: GatewayEvent) {
        self.gw.send(e).unwrap();
    }

    pub fn event(&self, e: Event) {
        self.gw.send(GatewayEvent::Event(e)).unwrap();
    }

    pub async fn until(&self, pred: impl Fn(&ViewState) -> bool) -> Arc<ViewState> {
        let wait = async {
            loop {
                let v = self.core.view();
                if pred(&v) {
                    return v;
                }
                self.n.notified().await;
            }
        };
        match tokio::time::timeout(Duration::from_secs(60), wait).await {
            Ok(v) => v,
            Err(_) => panic!("no matching publish; last view: {:?}", self.core.view()),
        }
    }

    /// Opens the details of `conversation` on `tab` and waits for the facts and permissions.
    pub async fn open(&self, conversation: &str, tab: DetailsTab) -> Arc<ViewState> {
        self.send(Command::OpenChannel(conversation.into()));
        self.until(|v| v.selected.as_deref() == Some(conversation))
            .await;
        self.send(Command::OpenDetails {
            conversation: conversation.into(),
            tab,
        });
        self.until(|v| v.details.as_ref().is_some_and(|d| d.loaded))
            .await
    }

    /// Opens the Members tab and waits for the rows and their names.
    pub async fn members(&self, conversation: &str) -> Arc<ViewState> {
        self.open(conversation, DetailsTab::Members).await;
        self.until(|v| {
            v.details.as_ref().is_some_and(|d| match &d.members {
                Loadable::Ready(rows) => !rows.is_empty() && rows.iter().all(|r| r.name != r.user),
                _ => false,
            })
        })
        .await
    }

    /// Waits until no load the shell draws from is in flight (a count that publishes nothing).
    pub async fn idle(&self) {
        while self.core.pending_loads() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Lets queued calls and publishes finish (paused time).
    pub async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub fn rows(v: &ViewState) -> Vec<MemberRow> {
    match &v.details.as_ref().expect("details").members {
        Loadable::Ready(rows) => rows.clone(),
        other => panic!("members not ready: {other:?}"),
    }
}

pub fn names(v: &ViewState) -> Vec<String> {
    rows(v).into_iter().map(|r| r.name).collect()
}

pub async fn start(s: Shared) -> Run {
    start_with(s, Store::open_in_memory().unwrap()).await
}

/// [`start`] on `store`, which keeps what an earlier run left.
pub async fn start_with(s: Shared, store: Store) -> Run {
    let run = begin(s, store);
    run.until(|v| v.status == Status::Ready).await;
    run.gw.send(GatewayEvent::Connected).unwrap();
    run.settle().await;
    run
}

/// [`start_with`], not waiting for the first sync.
pub fn begin(s: Shared, store: Store) -> Run {
    let (tx, rx) = unbounded_channel();
    let s = Arc::new(s);
    let f = Fake {
        s: s.clone(),
        realtime: Mutex::new(Some(Realtime::from_channel(rx))),
    };
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let changes = Arc::new(AtomicUsize::new(0));
    let counted = changes.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
            notify.notify_one()
        },
    );
    Run {
        core,
        n,
        gw: tx,
        s,
        changes,
    }
}
