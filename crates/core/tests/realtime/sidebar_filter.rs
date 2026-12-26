//! Sidebar filters and hide muted: which rows are out of sight, where the choices are kept
//! and what the row menu reads from the core.

use crate::realtime_support::*;
use slack_store::SectionRecord;
use std::time::{SystemTime, UNIX_EPOCH};

/// C2 unread, C3 mentioned, D1 unread without a badge (as after Mark unread); C1, C4 and G1
/// read.
fn mixed() -> (Fake, UnboundedSender<GatewayEvent>) {
    let (f, gw) = fake();
    {
        let mut b = f.boot.lock().unwrap();
        for (id, name) in [("C3", "ops"), ("C4", "random")] {
            b.channels.push(api_conv(id, name, ApiKind::Channel, None));
        }
    }
    *f.counts.lock().unwrap() = counts(&[
        ("C1", false, 0, B, B),
        ("C2", true, 0, C, B),
        ("C3", true, 2, C, B),
        ("C4", false, 0, B, B),
        ("D1", true, 0, C, B),
        ("G1", false, 0, B, B),
    ]);
    (f, gw)
}

fn mute(f: &Fake, ids: &[&str]) {
    f.boot.lock().unwrap().muted = [(
        "all_notifications_prefs".to_string(),
        ids.iter().map(|i| i.to_string()).collect(),
    )]
    .into();
}

/// The ids of the rows in sight, sorted.
fn in_sight(v: &ViewState) -> Vec<String> {
    let rows = v.sections.iter().flat_map(|s| &s.rows);
    let mut ids: Vec<String> = rows
        .filter(|r| !r.out_of_sight)
        .map(|r| r.id.clone())
        .collect();
    ids.sort();
    ids
}

fn section<'a>(v: &'a ViewState, id: &str) -> &'a SidebarSection {
    v.sections.iter().find(|s| s.id == id).expect("section")
}

fn show(show: Show) -> Command {
    Command::SetSidebarShow { show }
}

fn section_show(id: &str, show: Option<Show>) -> Command {
    Command::SetSectionShow {
        section: id.into(),
        show,
    }
}

async fn chosen(r: &Run, cmd: Command) -> Arc<ViewState> {
    r.send(cmd);
    r.settle().await;
    r.core.view()
}

#[tokio::test(start_paused = true)]
async fn unreads_only_keeps_unread_mentions_and_the_open_one() {
    let (f, gw) = mixed();
    let r = start(f, gw).await;
    assert_eq!(in_sight(&r.core.view()).len(), 6);
    r.open("C1", 2).await;
    let v = chosen(&r, show(Show::Unreads)).await;
    assert_eq!(v.show, Show::Unreads);
    assert_eq!(in_sight(&v), ["C1", "C2", "C3", "D1"]);
    // Every row stays in the data.
    assert!(has_row(&v, "C4") && has_row(&v, "G1"));
    r.open("C4", 0).await;
    assert_eq!(in_sight(&r.core.view()), ["C2", "C3", "C4", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn mentions_only_counts_unread_dms() {
    let (f, gw) = mixed();
    let r = start(f, gw).await;
    let v = chosen(&r, show(Show::Mentions)).await;
    assert_eq!(in_sight(&v), ["C3", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn a_section_choice_wins_and_same_as_sidebar_follows() {
    let (f, gw) = mixed();
    let r = start(f, gw).await;
    let v = chosen(&r, section_show("channels", Some(Show::All))).await;
    let c = section(&v, "channels");
    assert_eq!((c.show, c.effective_show), (Some(Show::All), Show::All));
    let v = chosen(&r, show(Show::Mentions)).await;
    assert_eq!(in_sight(&v), ["C1", "C2", "C3", "C4", "D1"]);
    let dms = section(&v, "direct_messages");
    assert_eq!((dms.show, dms.effective_show), (None, Show::Mentions));
    let v = chosen(&r, section_show("channels", None)).await;
    let c = section(&v, "channels");
    assert_eq!((c.show, c.effective_show), (None, Show::Mentions));
    assert_eq!(in_sight(&v), ["C3", "D1"]);
    let v = chosen(&r, section_show("direct_messages", Some(Show::All))).await;
    assert_eq!(in_sight(&v), ["C3", "D1", "G1"]);
}

#[tokio::test(start_paused = true)]
async fn hide_muted_keeps_a_muted_mention_and_the_open_one() {
    let (f, gw) = mixed();
    mute(&f, &["C1", "C2", "C3", "C4"]);
    let r = start(f, gw).await;
    r.open("C4", 0).await;
    let v = r.core.view();
    assert!(!v.hide_muted);
    assert_eq!(in_sight(&v).len(), 6);
    let v = chosen(&r, Command::SetHideMuted { hide: true }).await;
    assert!(v.hide_muted);
    assert_eq!(in_sight(&v), ["C3", "C4", "D1", "G1"]);
}

#[tokio::test(start_paused = true)]
async fn a_collapsed_section_also_filters() {
    let (f, gw) = mixed();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::SetCollapsed {
        section: "channels".into(),
        collapsed: true,
    });
    let v = chosen(&r, show(Show::All)).await;
    assert_eq!(in_sight(&v), ["C1", "C2", "C3", "D1", "G1"]);
    // What the filter hides goes from the collapsed section too.
    let v = chosen(&r, show(Show::Mentions)).await;
    assert_eq!(in_sight(&v), ["C1", "C3", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn a_section_with_no_match_keeps_its_header() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    let v = chosen(&r, show(Show::Unreads)).await;
    assert!(in_sight(&v).is_empty());
    let ids: Vec<&str> = v.sections.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["channels", "direct_messages"]);
}

#[tokio::test(start_paused = true)]
async fn cmd_k_badge_and_unreads_view_ignore_filters() {
    let (f, gw) = mixed();
    mute(&f, &["C2"]);
    let r = start(f, gw).await;
    r.send(Command::OpenView(ViewKind::Unreads));
    let groups = |v: &ViewState| match v.view.as_ref().map(|v| &v.body) {
        Some(ViewBody::Unreads(l)) => l.groups.iter().map(|g| g.channel.clone()).collect(),
        _ => Vec::new(),
    };
    let before = r.until(|v| !groups(v).is_empty()).await;
    chosen(&r, Command::SetHideMuted { hide: true }).await;
    let v = chosen(&r, show(Show::Mentions)).await;
    assert_eq!(groups(&v), groups(&before));
    assert_eq!(v.jump_items().len(), before.jump_items().len());
    assert_eq!(v.rail_badge(), before.rail_badge());
    assert_eq!(v.top_items[0].bold, before.top_items[0].bold);
}

#[tokio::test(start_paused = true)]
async fn option_arrows_skip_rows_out_of_sight() {
    let (f, gw) = mixed();
    let r = start(f, gw).await;
    let v = chosen(&r, show(Show::Mentions)).await;
    let walked: Vec<String> = v
        .sidebar_order()
        .into_iter()
        .filter_map(|t| match t {
            NavTarget::Conversation(id) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(walked, ["C3", "D1"]);
    // The neighbour after a leave or close is in sight too.
    r.open("D1", 1).await;
    r.send(Command::CloseConversation {
        channel: "D1".into(),
    });
    r.until(|v| v.selected.as_deref() == Some("C3")).await;
}

#[tokio::test(start_paused = true)]
async fn choices_survive_a_restart_per_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let store = || Store::open(&path).unwrap();
    {
        let (f, gw) = fake();
        let r = start_on(store(), f, gw).await;
        chosen(&r, show(Show::Unreads)).await;
        chosen(&r, section_show("channels", Some(Show::Mentions))).await;
        chosen(&r, Command::SetHideMuted { hide: true }).await;
    }
    let (f, gw) = fake();
    let r = start_on(store(), f, gw).await;
    let v = r.core.view();
    assert_eq!((v.show, v.hide_muted), (Show::Unreads, true));
    assert_eq!(section(&v, "channels").show, Some(Show::Mentions));
    assert_eq!(section(&v, "direct_messages").show, None);
    // Another workspace has its own cache.
    let (f, gw) = fake();
    let other = start(f, gw).await;
    let v = other.core.view();
    assert_eq!((v.show, v.hide_muted), (Show::All, false));
    drop(r);
}

fn section_record(id: &str, kind: &str, next: Option<&str>, channels: &[&str]) -> SectionRecord {
    SectionRecord {
        id: id.into(),
        name: String::new(),
        emoji: String::new(),
        kind: kind.into(),
        next_id: next.map(Into::into),
        channel_ids: channels.iter().map(|c| c.to_string()).collect(),
    }
}

fn with_stars(store: &Store) {
    store
        .replace_sections(&[
            section_record("ST", "stars", Some("CH"), &["C2"]),
            section_record("CH", "channels", None, &[]),
        ])
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn slacks_value_is_the_start_only_without_a_local_choice() {
    let table = [
        (Some("hide_read_channels"), Show::Unreads, None),
        (Some("show_mentions_only"), Show::Mentions, None),
        (
            Some("hide_read_channels_unless_starred"),
            Show::Unreads,
            Some(Show::All),
        ),
        (Some("something_new"), Show::All, None),
        (Some(""), Show::All, None),
        (None, Show::All, None),
    ];
    for (value, want, starred) in table {
        let (f, gw) = fake();
        f.boot.lock().unwrap().sidebar_behavior = value.map(Into::into);
        let store = store_with_workspace();
        with_stars(&store);
        let r = start_on(store, f, gw).await;
        let v = r.core.view();
        assert_eq!(v.show, want, "{value:?}");
        assert_eq!(section(&v, "ST").show, starred, "{value:?}");
        assert_eq!(section(&v, "CH").show, None, "{value:?}");
    }

    // Hiding muted leaves Slack's show; a choice of the show replaces it, Starred too.
    let (f, gw) = fake();
    f.boot.lock().unwrap().sidebar_behavior = Some("hide_read_channels_unless_starred".into());
    let store = store_with_workspace();
    with_stars(&store);
    let r = start_on(store, f, gw).await;
    let v = chosen(&r, Command::SetHideMuted { hide: true }).await;
    assert_eq!(v.show, Show::Unreads);
    assert_eq!(section(&v, "ST").show, Some(Show::All));
    // "Same as sidebar" on Starred is a choice too.
    let v = chosen(&r, section_show("ST", None)).await;
    assert_eq!(section(&v, "ST").show, None);
    assert_eq!(section(&v, "ST").effective_show, Show::Unreads);
    let v = chosen(&r, show(Show::Mentions)).await;
    assert_eq!(v.show, Show::Mentions);
    refresh(&r).await;
    assert_eq!(r.core.view().show, Show::Mentions);
}

async fn refresh(r: &Run) {
    r.send(Command::Refresh);
    r.settle().await;
}

/// Boot's value is cached, so a start does not flash every conversation before the sync.
#[tokio::test(start_paused = true)]
async fn slacks_value_holds_on_a_cached_start() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let store = || Store::open(&path).unwrap();
    {
        let (f, gw) = fake();
        f.boot.lock().unwrap().sidebar_behavior = Some("show_mentions_only".into());
        let r = start_on(store(), f, gw).await;
        assert_eq!(r.core.view().show, Show::Mentions);
    }
    let (f, _gw) = fake();
    hold(&f.boot_gate);
    let core = Core::start_in_runtime(store(), f, chrono_tz::UTC, MediaOptions::default(), || {});
    assert_eq!(core.view().show, Show::Mentions);
    drop(core);
}

#[tokio::test(start_paused = true)]
async fn no_choice_is_sent_to_the_server() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    calls.lock().unwrap().clear();
    chosen(&r, show(Show::Unreads)).await;
    chosen(&r, section_show("channels", Some(Show::All))).await;
    chosen(&r, section_show("channels", None)).await;
    chosen(&r, Command::SetHideMuted { hide: true }).await;
    assert_eq!(*calls.lock().unwrap(), Vec::<String>::new());
}

#[test]
fn channel_link_shapes() {
    for team in [
        "https://acme.slack.com/",
        "https://acme.slack.com",
        "acme.slack.com",
    ] {
        assert_eq!(
            channel_url(team, "C1"),
            "https://acme.slack.com/archives/C1"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn copy_name_and_bell_of_any_row() {
    let (f, gw) = fake();
    mute(&f, &["C2"]);
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let v = r.core.view();
    assert_eq!(row(&v, "C2").copy_name(), "#news");
    assert_eq!(row(&v, "D1").copy_name(), row(&v, "D1").name);
    // Of a conversation that is not open, without a publish.
    assert!(r.core.bell("C2").expect("a session").muted);
    assert!(!r.core.bell("D1").expect("a session").muted);
}

#[tokio::test(start_paused = true)]
async fn unmute_clears_both_kinds_of_mute() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    mute(&f, &["C2"]);
    let r = start(f, gw).await;
    r.send(Command::TempMute {
        channel: "C2".into(),
        mute: TempMuteFor::OneHour,
    });
    r.settle().await;
    let bell = r.core.bell("C2").unwrap();
    assert!(bell.muted && bell.temp_muted_until_label.is_some());
    calls.lock().unwrap().clear();
    r.send(Command::Unmute {
        channel: "C2".into(),
    });
    r.settle().await;
    let bell = r.core.bell("C2").unwrap();
    assert!(!bell.muted && bell.temp_muted_until_label.is_none());
    let calls = calls.lock().unwrap().clone();
    assert!(
        calls.contains(&"notify muted false".to_string()),
        "{calls:?}"
    );
    assert!(
        calls.contains(&"notify temp_mute_expiration_ts 0".to_string()),
        "{calls:?}"
    );
}

/// A message ts `days` days ago.
fn days_ago(days: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    format!("{}.000100", now.as_secs() - days * 86_400)
}

/// All read and 40 days old, apart from: C2 unread, C3 mentioned, C4 29 days old, C6 without a
/// known activity, C7 starred, G1 with a draft.
fn quiet(store: &Store) -> (Fake, UnboundedSender<GatewayEvent>) {
    let (f, gw) = fake();
    {
        let mut b = f.boot.lock().unwrap();
        for id in ["C3", "C4", "C5", "C6", "C7"] {
            b.channels
                .push(api_conv(id, &id.to_lowercase(), ApiKind::Channel, None));
        }
    }
    let (old, older, recent) = (days_ago(40), days_ago(41), days_ago(29));
    *f.counts.lock().unwrap() = counts(&[
        ("C1", false, 0, &old, &old),
        ("C2", true, 0, &old, &older),
        ("C3", true, 1, &old, &older),
        ("C4", false, 0, &recent, &recent),
        ("C5", false, 0, &old, &old),
        ("C7", false, 0, &old, &old),
        ("D1", false, 0, &old, &old),
        ("G1", false, 0, &old, &old),
    ]);
    store
        .replace_sections(&[
            section_record("ST", "stars", Some("CH"), &["C7"]),
            section_record("CH", "channels", Some("DM"), &[]),
            section_record("DM", "direct_messages", None, &[]),
        ])
        .unwrap();
    store.save_draft("G1", "half a thought", 1).unwrap();
    (f, gw)
}

#[tokio::test(start_paused = true)]
async fn active_only_hides_what_is_over_30_days_old() {
    let store = store_with_workspace();
    let (f, gw) = quiet(&store);
    let r = start_on(store, f, gw).await;
    assert_eq!(r.core.view().show, Show::All);
    assert_eq!(in_sight(&r.core.view()).len(), 9);
    r.open("C5", 0).await;
    let v = chosen(&r, show(Show::Active)).await;
    assert_eq!(v.show, Show::Active);
    assert_eq!(in_sight(&v), ["C2", "C3", "C4", "C5", "C6", "C7", "G1"]);
    // Every row stays in the data.
    assert!(has_row(&v, "C1") && has_row(&v, "D1"));
    // The open one goes once another opens.
    r.open("C4", 0).await;
    assert_eq!(
        in_sight(&r.core.view()),
        ["C2", "C3", "C4", "C6", "C7", "G1"]
    );
}

#[tokio::test(start_paused = true)]
async fn active_only_per_section_against_the_sidebar_and_after_a_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let store = || Store::open(&path).unwrap();
    {
        let first = store();
        let (f, gw) = quiet(&first);
        let r = start_on(first, f, gw).await;
        let v = chosen(&r, section_show("CH", Some(Show::Active))).await;
        assert_eq!(section(&v, "CH").effective_show, Show::Active);
        assert!(!in_sight(&v).contains(&"C1".to_string()));
        assert!(in_sight(&v).contains(&"D1".to_string()));
        chosen(&r, show(Show::Active)).await;
        let v = chosen(&r, section_show("CH", Some(Show::All))).await;
        assert!(in_sight(&v).contains(&"C1".to_string()));
        assert!(!in_sight(&v).contains(&"D1".to_string()));
        chosen(&r, section_show("DM", Some(Show::Active))).await;
    }
    let (f, gw) = fake();
    let r = start_on(store(), f, gw).await;
    let v = r.core.view();
    assert_eq!(v.show, Show::Active);
    assert_eq!(section(&v, "CH").show, Some(Show::All));
    assert_eq!(section(&v, "DM").show, Some(Show::Active));
}
