//! The DMs list: its Unreads switch, who a row answers to, and where the choice is kept.

use crate::realtime_support::*;
use slack_store::UserRecord;

/// D1 unread, D2 read, D3 muted and unread, D4 muted and mentioned, G1 read.
fn dms() -> (Fake, UnboundedSender<GatewayEvent>) {
    let (f, gw) = fake();
    {
        let mut b = f.boot.lock().unwrap();
        for (id, peer) in [("D2", "U2"), ("D3", "U3"), ("D4", "U4")] {
            b.ims.push(api_conv(id, "", ApiKind::Im, Some(peer)));
            b.is_open.push(id.into());
        }
        b.muted = [(
            "all_notifications_prefs".to_string(),
            ["D3", "D4"].map(String::from).into(),
        )]
        .into();
    }
    *f.counts.lock().unwrap() = counts(&[
        ("C1", false, 0, B, B),
        ("D1", true, 0, C, B),
        ("D2", false, 0, B, B),
        ("D3", true, 0, C, B),
        ("D4", true, 2, C, B),
        ("G1", false, 0, B, B),
    ]);
    (f, gw)
}

fn unreads(on: bool) -> Command {
    Command::SetSideChoice(SideChoice::DmsUnreads(on))
}

fn list(v: &ViewState) -> &DmList {
    v.side.as_ref().unwrap().dm_list().unwrap()
}

/// The ids of the rows drawn for `query` with `held` kept, sorted, and why none is.
fn drawn(v: &ViewState, query: &str, held: &[&str]) -> (Vec<String>, Option<SideEmpty>) {
    let held = held.iter().map(|h| h.to_string()).collect();
    let l = list(v);
    let shown = l.visible(query, &held);
    let mut ids: Vec<String> = shown.rows.iter().map(|&i| l.rows[i].id.clone()).collect();
    ids.sort();
    (ids, shown.empty)
}

async fn sent(r: &Run, cmd: Command) -> Arc<ViewState> {
    r.send(cmd);
    r.settle().await;
    r.core.view()
}

#[tokio::test(start_paused = true)]
async fn unreads_keeps_the_unread_the_mentioned_and_the_open_one() {
    let (f, gw) = dms();
    let r = start(f, gw).await;
    let v = sent(&r, Command::OpenView(ViewKind::Dms)).await;
    let all = ["D1", "D2", "D3", "D4", "G1"];
    assert_eq!(drawn(&v, "", &[]).0, all);
    let v = sent(&r, unreads(true)).await;
    assert!(list(&v).unreads);
    assert_eq!(drawn(&v, "", &[]).0, ["D1", "D4"]);
    // Flagged, never dropped: a held row still draws.
    assert_eq!(list(&v).rows.len(), 5);
    assert_eq!(drawn(&v, "", &["D2"]).0, ["D1", "D2", "D4"]);
    // The arrows walk what is drawn.
    assert_eq!(v.sidebar_order().len(), 2);
    let v = sent(&r, Command::OpenChannel("D2".into())).await;
    assert_eq!(drawn(&v, "", &[]).0, ["D1", "D2", "D4"]);
    let v = sent(&r, Command::OpenChannel("G1".into())).await;
    assert_eq!(drawn(&v, "", &[]).0, ["D1", "D4", "G1"]);
    let v = sent(&r, unreads(false)).await;
    assert_eq!(drawn(&v, "", &[]).0, all);
}

#[tokio::test(start_paused = true)]
async fn a_row_answers_to_every_name_of_its_people() {
    let (f, gw) = dms();
    // The names below stay: no refresh of a person answers.
    hold(&f.user_gate);
    let store = store_with_workspace();
    let user = |id: &str, name: &str, real: &str, display: &str| UserRecord {
        id: id.into(),
        name: name.into(),
        real_name: real.into(),
        display_name: display.into(),
        ..Default::default()
    };
    store
        .put_users(&[
            user("U1", "alovelace", "Ada Lovelace", "countess"),
            user("U2", "ghopper", "Grace Hopper", "amazing"),
            user("U3", "u3", "", ""),
            user("U4", "u4", "", ""),
        ])
        .unwrap();
    let r = start_on(store, f, gw).await;
    let v = sent(&r, Command::OpenView(ViewKind::Dms)).await;
    let found = |q: &str| drawn(&v, q, &[]).0;
    for q in ["COUNT", "ada love", "alovelace"] {
        assert_eq!(found(q), ["D1", "G1"], "{q}");
    }
    // Each word may be another member's.
    assert_eq!(found("ada hopper"), ["G1"]);
    assert_eq!(drawn(&v, "nobody", &[]), (vec![], Some(SideEmpty::Query)));
    // The query and the switch combine; a held row must still match the query.
    let v = sent(&r, unreads(true)).await;
    assert_eq!(drawn(&v, "ada", &[]).0, ["D1"]);
    assert_eq!(drawn(&v, "ada", &["D2", "G1"]).0, ["D1", "G1"]);
    assert_eq!(drawn(&v, "grace", &[]), (vec![], Some(SideEmpty::Query)));
}

#[tokio::test(start_paused = true)]
async fn with_everything_read_the_switch_is_the_reason() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    sent(&r, Command::OpenView(ViewKind::Dms)).await;
    let v = sent(&r, unreads(true)).await;
    assert_eq!(drawn(&v, "", &[]), (vec![], Some(SideEmpty::Unreads)));
    assert_eq!(drawn(&v, " ", &[]), (vec![], Some(SideEmpty::Unreads)));
}

#[tokio::test(start_paused = true)]
async fn choices_survive_a_restart_per_workspace_and_junk_is_the_default() {
    let path = std::env::temp_dir().join(format!("slack-core-side-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let store = || Store::open(&path).unwrap();
    let kind = |kind, on| Command::SetSideChoice(SideChoice::ActivityKind { kind, on });
    let all = Command::OpenView(ViewKind::Activity(ActivityFilter::All));
    // (the DMs switch, the Activity switch, the kinds shown)
    async fn choices(r: &Run, all: &Command) -> (bool, bool, Vec<ActivityKind>) {
        let v = sent(r, Command::OpenView(ViewKind::Dms)).await;
        let dms = list(&v).unreads;
        let v = sent(r, all.clone()).await;
        let a = v.side.as_ref().unwrap().activity().unwrap();
        let kinds = ActivityKind::ALL.into_iter().filter(|k| a.kinds.has(*k));
        (dms, a.unreads, kinds.collect())
    }
    let default = (false, false, ActivityKind::ALL.to_vec());
    {
        let (f, gw) = fake();
        let calls = f.calls.clone();
        let r = start_on(store(), f, gw).await;
        assert_eq!(choices(&r, &all).await, default);
        sent(&r, unreads(true)).await;
        sent(
            &r,
            Command::SetSideChoice(SideChoice::ActivityUnreads(true)),
        )
        .await;
        calls.lock().unwrap().clear();
        sent(&r, kind(ActivityKind::Mention, false)).await;
        sent(&r, kind(ActivityKind::Reaction, false)).await;
        // The last one stays.
        sent(&r, kind(ActivityKind::Thread, false)).await;
        assert_eq!(*calls.lock().unwrap(), Vec::<String>::new());
    }
    {
        let (f, gw) = fake();
        let r = start_on(store(), f, gw).await;
        let kept = (true, true, vec![ActivityKind::Thread]);
        assert_eq!(choices(&r, &all).await, kept);
        // Another workspace has its own cache.
        let (f, gw) = fake();
        let other = start(f, gw).await;
        assert_eq!(choices(&other, &all).await, default);
    }
    for junk in ["", "mentions,dms", "nonsense"] {
        let s = store();
        for pref in ["dms_unreads", "activity_unreads", "activity_kinds"] {
            s.set_pref(pref, junk).unwrap();
        }
        let (f, gw) = fake();
        let r = start_on(s, f, gw).await;
        assert_eq!(choices(&r, &all).await, default, "{junk:?}");
    }
    let _ = std::fs::remove_file(&path);
}
