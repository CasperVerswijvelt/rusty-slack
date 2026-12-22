//! Sidebar sections, sort and collapse: the view rules, and sync against a fake source.
//! No network.

use slack_api::{
    AuthTest, ChannelSection, Conversation, ConversationKind as ApiKind, Counts, HistoryPage,
    Message, SectionKind as ApiSectionKind, SectionsPage, Team, User, UserBoot,
};
use slack_core::*;
use slack_store::{ConversationKind, ConversationRecord, SectionRecord, Store, WorkspaceRecord};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

struct Names;
impl NameLookup for Names {
    fn user(&self, id: &str) -> Option<String> {
        match id {
            "U1" => Some("ann".into()),
            "U2" => Some("Bob B".into()),
            _ => None,
        }
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn is_bot(&self, id: &str) -> bool {
        id == "UBOT"
    }
}

fn conv(id: &str, name: &str, kind: ConversationKind, latest: Option<&str>) -> ConversationRecord {
    ConversationRecord {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: latest.map(Into::into),
        dm_peer: None,
        mpim_members: vec![],
        last_read: None,
    }
}

fn channel(id: &str, name: &str, latest: Option<&str>) -> ConversationRecord {
    conv(id, name, ConversationKind::Channel, latest)
}

fn dm(id: &str, peer: &str, latest: Option<&str>) -> ConversationRecord {
    let mut c = conv(id, "", ConversationKind::Im, latest);
    c.dm_peer = Some(peer.into());
    c
}

fn sec(id: &str, kind: &str, next: Option<&str>, channels: &[&str]) -> SectionRecord {
    let name = if kind == "standard" {
        format!("Custom {id}")
    } else {
        String::new()
    };
    SectionRecord {
        id: id.into(),
        name,
        emoji: String::new(),
        kind: kind.into(),
        next_id: next.map(Into::into),
        channel_ids: channels.iter().map(|c| c.to_string()).collect(),
    }
}

fn layout(sections: Vec<SectionRecord>, sort: Sort) -> SidebarLayout {
    SidebarLayout {
        sections: Some(sections),
        sort,
        collapsed: HashSet::new(),
    }
}

fn build(convs: &[ConversationRecord], l: &SidebarLayout) -> Vec<SidebarSection> {
    sidebar(convs, l, None, &HashSet::new(), &Names)
}

fn ids(s: &SidebarSection) -> Vec<&str> {
    s.rows.iter().map(|r| r.id.as_str()).collect()
}

fn section_ids(s: &[SidebarSection]) -> Vec<&str> {
    s.iter().map(|s| s.id.as_str()).collect()
}

#[test]
fn sections_order_follows_linked_list() {
    let convs = [
        channel("C1", "one", None),
        channel("C2", "two", None),
        channel("C3", "three", None),
        dm("D1", "U1", Some("5.0")),
    ];
    // Listed out of order: the head is the one nobody points to.
    let l = layout(
        vec![
            sec("L3", "channels", Some("L4"), &[]),
            sec("L1", "stars", Some("L2"), &["C1"]),
            sec("L4", "direct_messages", None, &[]),
            sec("L2", "standard", Some("L3"), &["C2"]),
        ],
        Sort::Alphabetical,
    );
    let s = build(&convs, &l);
    assert_eq!(section_ids(&s), ["L1", "L2", "L3", "L4"]);
    let titles: Vec<_> = s.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Starred", "Custom L2", "Channels", "Direct messages"]
    );
    let kinds: Vec<_> = s.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        [
            SectionKind::Starred,
            SectionKind::Custom,
            SectionKind::Channels,
            SectionKind::DirectMessages
        ]
    );
    assert_eq!(ids(&s[0]), ["C1"]);
    assert_eq!(ids(&s[1]), ["C2"]);
    assert_eq!(ids(&s[2]), ["C3"]);
    assert_eq!(ids(&s[3]), ["D1"]);
    let rename: Vec<_> = s.iter().map(|s| (s.can_rename, s.can_delete)).collect();
    assert_eq!(
        rename,
        [(false, false), (true, true), (false, false), (false, false)],
        "only custom sections rename and delete"
    );
}

#[test]
fn unlinked_sections_come_after_in_position_order() {
    let convs = [
        channel("C1", "one", None),
        channel("C2", "two", None),
        channel("C3", "three", None),
    ];
    let l = layout(
        vec![
            // Nobody points to X or Y either, but A heads the longest chain.
            sec("X", "standard", None, &["C2"]),
            sec("A", "stars", Some("B"), &["C1"]),
            sec("B", "channels", Some("C"), &[]),
            sec("C", "direct_messages", None, &[]),
            sec("Y", "standard", Some("Lgone"), &["C3"]),
        ],
        Sort::Alphabetical,
    );
    let s = build(&convs, &l);
    // C is empty and built in: hidden.
    assert_eq!(section_ids(&s), ["A", "X", "Y"]);

    // A cycle has no head: position order.
    let l = layout(
        vec![
            sec("P", "standard", Some("Q"), &["C1"]),
            sec("Q", "channels", Some("P"), &[]),
        ],
        Sort::Alphabetical,
    );
    assert_eq!(section_ids(&build(&convs, &l)), ["P", "Q"]);
}

#[test]
fn unsectioned_channels_fall_into_defaults() {
    let mut g = conv("G1", "mpdm-x", ConversationKind::Mpim, Some("3.0"));
    g.mpim_members = vec!["U1".into()];
    let convs = [
        channel("C1", "one", None),
        channel("C2", "two", None),
        dm("D1", "U1", Some("5.0")),
        g,
        // Listed in a section but gone from the conversations: skipped.
    ];
    let l = layout(
        vec![
            sec("S", "stars", Some("CH"), &["C1", "Cgone"]),
            sec("CH", "channels", Some("DM"), &[]),
            sec("DM", "direct_messages", None, &[]),
        ],
        Sort::Alphabetical,
    );
    let s = build(&convs, &l);
    assert_eq!(section_ids(&s), ["S", "CH", "DM"]);
    assert_eq!(ids(&s[0]), ["C1"]);
    assert!(s[0].rows[0].starred);
    assert_eq!(ids(&s[1]), ["C2"]);
    assert!(!s[1].rows[0].starred);
    assert_eq!(ids(&s[2]), ["D1", "G1"]);
    assert_eq!(s[2].rows[1].member_count, 2);

    // The list lacks the built-ins: they are added at the end.
    let l = layout(vec![sec("S", "stars", None, &["C1"])], Sort::Alphabetical);
    let s = build(&convs, &l);
    assert_eq!(section_ids(&s), ["S", "channels", "direct_messages"]);
    assert_eq!(ids(&s[1]), ["C2"]);
}

#[test]
fn dm_section_sorts_by_recency_even_alphabetical() {
    let convs = [
        dm("D1", "U1", Some("100.0")),
        dm("D2", "U2", Some("200.0")),
        dm("D3", "U9", None),
    ];
    let l = layout(
        vec![sec("DM", "direct_messages", None, &["D1", "D3", "D2"])],
        Sort::Alphabetical,
    );
    let s = build(&convs, &l);
    assert_eq!(ids(&s[0]), ["D2", "D1", "D3"]);
    // Another section with DMs follows the sort: by name.
    let l = layout(
        vec![sec("S", "stars", None, &["D2", "D1"])],
        Sort::Alphabetical,
    );
    let s = build(&convs, &l);
    assert_eq!(ids(&s[0]), ["D1", "D2"], "ann before Bob B");
}

#[test]
fn sort_recent_orders_by_latest() {
    let convs = [
        channel("C1", "alpha", Some("100.0")),
        channel("C2", "Beta", Some("300.0")),
        channel("C3", "gamma", None),
        channel("C4", "delta", Some("300.5")),
    ];
    let secs = vec![
        sec("L1", "standard", Some("CH"), &["C3", "C4"]),
        sec("CH", "channels", None, &[]),
    ];
    let s = build(&convs, &layout(secs.clone(), Sort::Recent));
    assert_eq!(ids(&s[0]), ["C4", "C3"]);
    assert_eq!(ids(&s[1]), ["C2", "C1"]);
    let s = build(&convs, &layout(secs, Sort::Alphabetical));
    assert_eq!(ids(&s[0]), ["C4", "C3"]);
    assert_eq!(ids(&s[1]), ["C1", "C2"]);

    // Fallback mode follows the sort too.
    let fallback = SidebarLayout {
        sort: Sort::Recent,
        ..SidebarLayout::default()
    };
    let s = build(&convs, &fallback);
    assert_eq!(ids(&s[0]), ["C4", "C2", "C1", "C3"]);
}

#[test]
fn sort_pref_values_map() {
    assert_eq!(Sort::from_pref("default"), Sort::Alphabetical);
    assert_eq!(Sort::from_pref("recent"), Sort::Recent);
    assert_eq!(Sort::from_pref("priority"), Sort::Recent);
    assert_eq!(Sort::from_pref("recent_dms"), Sort::Recent);
    assert_eq!(Sort::from_pref(""), Sort::Alphabetical);
    assert_eq!(Sort::from_pref("something_new"), Sort::Alphabetical);
    assert_eq!(Sort::Alphabetical.pref(), "default");
    assert_eq!(Sort::Recent.pref(), "recent");
    assert_eq!(Sort::default(), Sort::Alphabetical);
}

#[test]
fn collapsed_section_keeps_unread_selected_and_mentions() {
    let mut unread = channel("C1", "a-unread", None);
    unread.unread = true;
    let mut mentioned = channel("C3", "c-mention", None);
    mentioned.mentions = 1;
    let convs = [
        unread,
        channel("C2", "b-selected", None),
        mentioned,
        channel("C4", "d-quiet", None),
        channel("C5", "e-open", None),
    ];
    let mut l = layout(
        vec![
            sec("CH", "channels", Some("S"), &[]),
            sec("S", "standard", None, &["C5"]),
        ],
        Sort::Alphabetical,
    );
    l.collapsed.insert("CH".into());
    let s = sidebar(&convs, &l, Some("C2"), &HashSet::new(), &Names);
    assert!(s[0].collapsed);
    assert!(!s[1].collapsed);
    let hidden: Vec<_> = s[0]
        .rows
        .iter()
        .map(|r| (r.id.as_str(), r.collapsed_hidden))
        .collect();
    assert_eq!(
        hidden,
        [("C1", false), ("C2", false), ("C3", false), ("C4", true)],
        "every row stays in the data"
    );
    assert!(!s[1].rows[0].collapsed_hidden);
}

#[test]
fn empty_custom_section_kept_empty_builtin_hidden() {
    let convs = [channel("C1", "one", None), dm("D9", "U1", Some("1.0"))];
    let l = layout(
        vec![
            sec("ST", "stars", Some("E"), &[]),
            sec("E", "standard", Some("RA"), &[]),
            sec("RA", "recent_apps", Some("SC"), &[]),
            sec("SC", "slack_connect", Some("AG"), &[]),
            sec("AG", "agents", Some("CH"), &["D9"]),
            sec("CH", "channels", Some("DM"), &[]),
            sec("DM", "direct_messages", None, &[]),
        ],
        Sort::Alphabetical,
    );
    let s = build(&convs, &l);
    assert_eq!(section_ids(&s), ["E", "AG", "CH"]);
    assert!(s[0].rows.is_empty());
    assert_eq!(s[1].kind, SectionKind::Other);
    assert_eq!(ids(&s[1]), ["D9"]);
    assert!(!s[1].can_rename && !s[1].can_delete);
}

#[test]
fn hidden_dm_dropped_unless_selected() {
    let convs = [dm("D1", "U1", Some("1.0")), dm("D2", "U2", Some("2.0"))];
    let hidden: HashSet<String> = ["D1".to_string(), "D2".to_string()].into();
    let s = sidebar(
        &convs,
        &SidebarLayout::default(),
        Some("D1"),
        &hidden,
        &Names,
    );
    assert_eq!(section_ids(&s), ["direct_messages"]);
    assert_eq!(ids(&s[0]), ["D1"]);
}

#[test]
fn bot_dms_go_to_apps_at_the_bottom() {
    let convs = [
        dm("D1", "U1", None),
        dm("D2", "UBOT", None),
        channel("C1", "one", None),
    ];
    let l = layout(
        vec![
            sec("CH", "channels", Some("DM"), &[]),
            sec("DM", "direct_messages", None, &[]),
        ],
        Sort::Alphabetical,
    );
    let s = build(&convs, &l);
    let t: Vec<_> = s.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(t, ["Channels", "Direct messages", "Apps"]);
    assert_eq!(ids(&s[1]), ["D1"]);
    assert_eq!(ids(&s[2]), ["D2"]);
    // Slack's own `recent_apps` section is the one used, in its list place.
    let l = layout(
        vec![
            sec("DM", "direct_messages", Some("RA"), &[]),
            sec("RA", "recent_apps", Some("CH"), &[]),
            sec("CH", "channels", None, &[]),
        ],
        Sort::Alphabetical,
    );
    let s = build(&convs, &l);
    assert_eq!(section_ids(&s), ["DM", "RA", "CH"]);
    assert_eq!(s[1].title, "Apps");
    assert_eq!(ids(&s[1]), ["D2"]);
}

// Sync against a fake source.

const ME: &str = "U0";

#[derive(Default)]
struct Fake {
    /// `channel_sections` answers by cursor ("" for none); a missing one fails.
    pages: HashMap<String, SectionsPage>,
    /// `channel_sections` calls, by cursor ("" for none).
    calls: Arc<Mutex<Vec<String>>>,
    channel_sort: Option<String>,
    /// The picture `users.info` gives the signed-in user (boot's `self` has none).
    self_avatar: Option<String>,
    /// What `stars.list` holds; `None`: it fails.
    starred: Option<Vec<String>>,
}

fn api_conv(id: &str, name: &str, kind: ApiKind, user: Option<&str>) -> Conversation {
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

fn user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: None,
        display_name: None,
        is_bot: false,
        deleted: false,
        avatar_url: None,
        ..Default::default()
    }
}

fn empty_page() -> HistoryPage {
    HistoryPage {
        messages: vec![],
        has_more: false,
        next_cursor: None,
    }
}

impl SlackSource for Fake {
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
            self_user: user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![
                api_conv("C1", "general", ApiKind::Channel, None),
                api_conv("C2", "random", ApiKind::Channel, None),
            ],
            ims: vec![api_conv("D1", "", ApiKind::Im, Some("U1"))],
            mpims: vec![],
            is_open: vec!["D1".into()],
            muted: Default::default(),
            channel_sort: self.channel_sort.clone(),
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![],
            mpims: vec![],
            ims: vec![],
            threads: Default::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(empty_page())
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        let mut u = user(id);
        if id == ME {
            u.avatar_url = self.self_avatar.clone();
        }
        Ok(u)
    }
    async fn history_range(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        Ok(empty_page())
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        Ok(empty_page())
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
        Err(slack_api::Error::Slack {
            code: "not_used".into(),
        })
    }
    async fn starred_page(&self, _: u32) -> slack_api::Result<slack_api::StarsPage> {
        Ok(slack_api::StarsPage {
            channels: self.starred.clone().ok_or(slack_api::Error::Unsupported)?,
            next_page: None,
        })
    }
    async fn channel_sections(&self, cursor: Option<&str>) -> slack_api::Result<SectionsPage> {
        let cursor = cursor.unwrap_or_default().to_string();
        self.calls.lock().unwrap().push(cursor.clone());
        self.pages
            .get(&cursor)
            .cloned()
            .ok_or(slack_api::Error::Slack {
                code: "team_is_restricted".into(),
            })
    }
}

fn api_sec(
    id: &str,
    kind: ApiSectionKind,
    next: Option<&str>,
    channels: &[&str],
) -> ChannelSection {
    ChannelSection {
        id: id.into(),
        name: String::new(),
        kind,
        emoji: String::new(),
        next_id: next.map(Into::into),
        last_updated: None,
        is_redacted: false,
        channel_ids: channels.iter().map(|c| c.to_string()).collect(),
    }
}

fn page(sections: Vec<ChannelSection>, next: Option<&str>) -> SectionsPage {
    SectionsPage {
        sections,
        next_cursor: next.map(Into::into),
    }
}

fn store() -> Store {
    let store = Store::open_in_memory().unwrap();
    seed(&store);
    store
}

fn seed(store: &Store) {
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
}

/// Starts a core on `store` and waits for the first finished sync.
async fn ready(store: Store, f: Fake) -> (Core, ViewState) {
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store,
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let wait = async {
        loop {
            let v = core.view();
            if v.status == Status::Ready {
                return (*v).clone();
            }
            n.notified().await;
        }
    };
    match tokio::time::timeout(Duration::from_secs(30), wait).await {
        Ok(v) => (core, v),
        Err(_) => panic!("timed out; last view: {:?}", core.view()),
    }
}

fn titles(v: &ViewState) -> Vec<&str> {
    v.sections.iter().map(|s| s.title.as_str()).collect()
}

#[tokio::test]
async fn sections_fallback_when_list_fails() {
    let (_core, v) = ready(store(), Fake::default()).await;
    assert_eq!(titles(&v), ["Channels", "Direct messages"]);
    assert!(!v.sections_editable);
    assert_eq!(v.sections[0].kind, SectionKind::Channels);
    assert_eq!(v.sections[1].kind, SectionKind::DirectMessages);
}

#[tokio::test]
async fn sections_list_follows_cursor_and_stops_on_repeat() {
    let f = Fake {
        pages: [
            (
                String::new(),
                page(
                    vec![api_sec("S", ApiSectionKind::Stars, Some("CH"), &["C2"])],
                    Some("a"),
                ),
            ),
            (
                "a".into(),
                page(
                    vec![api_sec("CH", ApiSectionKind::Channels, Some("DM"), &[])],
                    Some("b"),
                ),
            ),
            (
                "b".into(),
                page(
                    vec![api_sec("DM", ApiSectionKind::DirectMessages, None, &[])],
                    Some("a"),
                ),
            ),
        ]
        .into(),
        ..Fake::default()
    };
    let calls = f.calls.clone();
    let (_core, v) = ready(store(), f).await;
    assert_eq!(*calls.lock().unwrap(), ["", "a", "b"]);
    assert!(v.sections_editable);
    assert_eq!(titles(&v), ["Starred", "Channels", "Direct messages"]);
    assert_eq!(ids(&v.sections[0]), ["C2"]);
    assert_eq!(ids(&v.sections[1]), ["C1"]);
}

#[tokio::test]
async fn cached_sections_kept_when_list_fails() {
    let s = store();
    s.replace_sections(&[
        sec("S", "stars", Some("CH"), &["C1"]),
        sec("CH", "channels", None, &[]),
    ])
    .unwrap();
    let (_core, v) = ready(s, Fake::default()).await;
    assert!(v.sections_editable);
    assert_eq!(titles(&v), ["Starred", "Channels", "Direct messages"]);
    assert_eq!(ids(&v.sections[0]), ["C1"]);
}

#[tokio::test]
async fn collapse_survives_restart() {
    let path =
        std::env::temp_dir().join(format!("slack-core-collapse-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let s = Store::open(&path).unwrap();
        seed(&s);
        s.replace_sections(&[sec("CH", "channels", None, &[])])
            .unwrap();
        s.set_collapsed("CH", true).unwrap();
    }
    let (core, v) = ready(Store::open(&path).unwrap(), Fake::default()).await;
    assert_eq!(v.sections[0].id, "CH");
    assert!(v.sections[0].collapsed);
    assert!(v.sections[0].rows.iter().all(|r| r.collapsed_hidden));
    drop(core);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn channel_sort_from_boot_else_cache() {
    let s = store();
    s.set_pref("channel_sort", "recent").unwrap();
    let (_core, v) = ready(s, Fake::default()).await;
    assert_eq!(v.sort, Sort::Recent, "the cached pref when boot has none");

    let f = Fake {
        channel_sort: Some("default".into()),
        ..Fake::default()
    };
    let s = store();
    s.set_pref("channel_sort", "recent").unwrap();
    let (_core, v) = ready(s, f).await;
    assert_eq!(v.sort, Sort::Alphabetical);
}

#[tokio::test]
async fn own_avatar_comes_from_users_info_when_boot_has_none() {
    let f = Fake {
        self_avatar: Some("https://avatars.example/me_72.png".into()),
        ..Default::default()
    };
    let (_core, v) = ready(store(), f).await;
    assert_eq!(
        v.self_avatar.map(|k| k.0),
        Some("https://avatars.example/me_72.png".to_string())
    );
}

/// The rail tile shows an initial until the photo is there (or when there is none).
#[tokio::test]
async fn own_initial_is_in_the_view_without_a_picture() {
    let (_core, v) = ready(store(), Fake::default()).await;
    assert_eq!(v.self_avatar, None);
    // The fake's own name is `u0`.
    assert_eq!(v.self_initial, "U");
}

fn real_pages() -> HashMap<String, SectionsPage> {
    // As seen live: every section comes back without channel ids.
    HashMap::from([(
        String::new(),
        page(
            vec![
                api_sec("S", ApiSectionKind::Stars, Some("CH"), &[]),
                api_sec("CH", ApiSectionKind::Channels, Some("DM"), &[]),
                api_sec("DM", ApiSectionKind::DirectMessages, None, &[]),
            ],
            None,
        ),
    )])
}

#[tokio::test]
async fn starred_come_from_stars_list_when_the_list_has_no_ids() {
    let f = Fake {
        pages: real_pages(),
        starred: Some(vec!["C2".into()]),
        ..Default::default()
    };
    let (core, _) = ready(store(), f).await;
    let v = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let v = core.view();
            if v.sections.first().is_some_and(|s| s.title == "Starred") {
                break v;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Starred section appears");
    assert_eq!(ids(&v.sections[0]), ["C2"]);
    assert!(v.sections[0].rows[0].starred);
}

#[tokio::test]
async fn empty_stars_in_a_refetch_keep_the_stars_we_have() {
    let s = store();
    s.replace_sections(&[
        sec("S", "stars", Some("CH"), &["C1"]),
        sec("CH", "channels", None, &[]),
    ])
    .unwrap();
    let f = Fake {
        pages: real_pages(),
        ..Default::default()
    };
    let (_core, v) = ready(s, f).await;
    assert_eq!(titles(&v)[0], "Starred");
    assert_eq!(ids(&v.sections[0]), ["C1"]);
}
