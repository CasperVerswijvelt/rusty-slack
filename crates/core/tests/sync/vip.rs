//! VIPs: the list and its writes, what breaks through a pause, and the view data.

use crate::notify_support::*;
use serde_json::{Value, json};
use slack_api::{DndInfo, Event};
use slack_core::*;
use slack_store::Store;
use std::sync::atomic::Ordering::SeqCst;

const VIPS: &str = "vip_users";

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// A source that may write VIPs, with `csv` as boot's list.
fn writable(csv: &str) -> Shared {
    let mut s = Shared::with_boot(&[(VIPS, json!(csv))]);
    s.demo = true;
    s
}

fn set(user: &str, vip: bool) -> Command {
    Command::Vip(VipCommand::Set {
        user: user.into(),
        vip,
    })
}

fn ids(v: &ViewState) -> Vec<&str> {
    v.vip.rows.iter().map(|r| r.id.as_str()).collect()
}

async fn listed(r: &Run, want: &[&str]) {
    r.until(|v| ids(v) == want).await;
}

fn paused() -> Option<DndInfo> {
    Some(DndInfo {
        snooze_enabled: true,
        snooze_end: Some(now() + 3600),
        ..Default::default()
    })
}

/// A schedule that holds all day, every day.
fn all_day() -> Vec<(String, Value)> {
    let mut prefs = vec![
        ("dnd_enabled".to_string(), json!(true)),
        ("dnd_days".to_string(), json!("custom")),
    ];
    for day in [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ] {
        prefs.push((format!("dnd_enabled_{day}"), json!("all_day")));
    }
    prefs
}

fn say_everything(r: &Run) {
    r.say("D1", "U1", "dm");
    r.say("G1", "U1", "group");
    r.say("C1", "U1", "hey <@U0>");
    r.say("C1", "U1", "plain");
    r.say("G1", "U2", "not a vip");
    r.say("C1", "U2", "other <@U0>");
}

const BREAKS: [&str; 3] = ["Ann: dm", "Ann: group", "Ann: hey @Me"];

#[tokio::test(start_paused = true)]
async fn a_vip_breaks_through_a_pause_and_the_schedule() {
    let snoozed = Shared::with_boot(&[(VIPS, json!("U1"))]);
    *snoozed.dnd.lock().unwrap() = paused();
    let scheduled = Shared::with_boot(&[(VIPS, json!("U1"))]);
    scheduled.boot.lock().unwrap().extend(all_day());
    for s in [snoozed, scheduled] {
        let r = start(s).await;
        r.until(|v| v.dnd_badge).await;
        say_everything(&r);
        assert_eq!(r.notified().await, BREAKS);
    }
}

#[tokio::test(start_paused = true)]
async fn the_switch_off_holds_vips_and_is_kept() {
    let path = std::env::temp_dir().join(format!("rs-vip-switch-{}.db", std::process::id()));
    let s = Shared::with_boot(&[(VIPS, json!("U1"))]);
    *s.dnd.lock().unwrap() = paused();
    let r = start_with(s, Store::open(&path).unwrap()).await;
    assert!(r.core.view().vip.always_notify, "on by default");
    r.send(Command::Vip(VipCommand::SetAlwaysNotify(false)));
    r.until(|v| !v.vip.always_notify).await;
    say_everything(&r);
    assert!(r.notified().await.is_empty());
    drop(r);
    let r = start_with(Shared::default(), Store::open(&path).unwrap()).await;
    assert!(!r.core.view().vip.always_notify);
}

#[tokio::test(start_paused = true)]
async fn mutes_and_a_global_nothing_silence_a_vip() {
    let s = Shared::with_boot(&[
        (VIPS, json!("U1")),
        all(json!({ "channels": {
            "C1": { "muted": true },
            "G1": { "temp_mute_expiration_ts": now() + 3600 },
        } })),
    ]);
    *s.dnd.lock().unwrap() = paused();
    let r = start(s).await;
    r.until(|v| v.dnd_badge).await;
    say_everything(&r);
    assert_eq!(r.notified().await, ["Ann: dm"]);
    r.pref(
        "all_notifications_prefs",
        all(json!({ "global": { "global_desktop": "nothing" } })).1,
    );
    r.settle().await;
    say_everything(&r);
    assert!(r.notified().await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_list_is_read_from_boot_the_prefs_read_and_events() {
    let s = Shared::with_boot(&[(VIPS, json!(" U1, ,U1 ,, U2,"))]);
    let r = start(s).await;
    let v = r
        .until(|v| v.vip.rows.iter().any(|r| r.name == "Bob"))
        .await;
    assert_eq!(ids(&v), ["U1", "U2"]);
    assert_eq!(v.vip.rows[0].name, "Ann");
    r.pref(VIPS, json!(["U9"]));
    r.settle().await;
    assert_eq!(ids(&r.core.view()), ["U1", "U2"], "not a string");
    // Someone not known yet is fetched.
    r.pref(VIPS, json!("U7"));
    r.until(|v| v.vip.rows.iter().any(|r| r.name == "Someone"))
        .await;
    *r.s.prefs.lock().unwrap() = Some(prefs(&[(VIPS, json!("U2"))]));
    r.send(Command::Refresh);
    listed(&r, &["U2"]).await;
    r.pref(VIPS, json!(""));
    listed(&r, &[]).await;
}

#[tokio::test(start_paused = true)]
async fn an_offline_start_has_the_cached_list() {
    let path = std::env::temp_dir().join(format!("rs-vip-cache-{}.db", std::process::id()));
    let s = Shared::with_boot(&[(VIPS, json!("U1,U2"))]);
    let r = start_with(s, Store::open(&path).unwrap()).await;
    listed(&r, &["U1", "U2"]).await;
    drop(r);
    // Nothing Slack answers names the list.
    let r = start_with(Shared::default(), Store::open(&path).unwrap()).await;
    let v = r.core.view();
    assert_eq!(ids(&v), ["U1", "U2"]);
    assert_eq!(v.vip.rows[1].name, "Bob");
}

#[tokio::test(start_paused = true)]
async fn set_vip_writes_the_whole_list_in_order() {
    let r = start(writable("")).await;
    r.s.hold.store(true, SeqCst);
    r.send(set("U1", true));
    r.send(set("U2", true));
    listed(&r, &["U1", "U2"]).await;
    r.s.hold.store(false, SeqCst);
    r.s.release.notify_one();
    r.when(|s| s.writes().len() == 2).await;
    r.settle().await;
    r.send(set("U1", false));
    r.send(set("U1", false));
    r.when(|s| s.writes().len() == 3).await;
    r.settle().await;
    assert_eq!(
        r.s.writes(),
        [
            "pref vip_users U1",
            "pref vip_users U1,U2",
            "pref vip_users U2"
        ]
    );
    listed(&r, &["U2"]).await;
}

#[tokio::test(start_paused = true)]
async fn a_refused_write_restores_the_list_and_says_so() {
    let r = start(writable("U1")).await;
    *r.s.refuse.lock().unwrap() = Some("pref vip_users U1,U2");
    r.s.hold.store(true, SeqCst);
    r.send(set("U2", true));
    r.send(set("U3", true));
    listed(&r, &["U1", "U2", "U3"]).await;
    r.s.hold.store(false, SeqCst);
    r.s.release.notify_one();
    r.until(|v| v.toast.as_ref().is_some_and(|t| t.text.contains("VIP")))
        .await;
    r.when(|s| s.writes().len() == 2).await;
    r.settle().await;
    // The second write leaves the refused one out.
    assert_eq!(r.s.writes()[1], "pref vip_users U1,U3");
    listed(&r, &["U1", "U3"]).await;
}

#[tokio::test(start_paused = true)]
async fn a_boot_asked_before_a_write_does_not_undo_it() {
    let r = start(writable("U1")).await;
    r.s.hold_boot.store(true, SeqCst);
    let boots = r.s.boots.load(SeqCst);
    r.send(Command::Refresh);
    r.when(|s| s.boots.load(SeqCst) > boots).await;
    r.send(set("U2", true));
    r.when(|s| !s.writes().is_empty()).await;
    r.settle().await;
    r.s.release_boot.notify_waiters();
    r.settle().await;
    assert_eq!(ids(&r.core.view()), ["U1", "U2"]);
}

#[tokio::test(start_paused = true)]
async fn the_301st_vip_is_refused_without_a_write() {
    let full: Vec<String> = (0..VIP_MAX).map(|n| format!("X{n}")).collect();
    let r = start(writable(&full.join(","))).await;
    let v = r.until(|v| v.vip.full).await;
    assert_eq!(v.vip.rows.len(), 300);
    r.send(set("U1", true));
    r.until(|v| v.toast.as_ref().is_some_and(|t| t.text.contains("300")))
        .await;
    assert!(r.s.writes().is_empty());
    assert_eq!(r.core.view().vip.rows.len(), 300);
}

#[tokio::test(start_paused = true)]
async fn a_real_account_sends_nothing() {
    let r = start(Shared::with_boot(&[(VIPS, json!("U1"))])).await;
    r.send(set("U2", true));
    r.send(set("U1", false));
    r.send(Command::OpenProfile {
        user_id: "U1".into(),
    });
    let v = r.until(|v| v.profile.is_some()).await;
    r.settle().await;
    assert!(r.s.writes().is_empty());
    assert!(!v.vip.writable);
    assert_eq!(ids(&v), ["U1"]);
    let p = v.profile.as_ref().unwrap();
    assert!(p.vip && !p.vip_can_change);
}

#[tokio::test(start_paused = true)]
async fn matches_and_marks() {
    let r = start(writable("U1")).await;
    let search = |q: &str| Command::Vip(VipCommand::Search { query: q.into() });
    let found =
        |v: &ViewState| -> Vec<String> { v.vip.matches.iter().map(|r| r.name.clone()).collect() };
    r.send(search("b"));
    r.until(|v| found(v) == ["Bob"]).await;
    // Neither yourself nor a VIP.
    r.send(search("ann"));
    r.settle().await;
    assert!(found(&r.core.view()).is_empty());
    r.send(search("me"));
    r.settle().await;
    assert!(found(&r.core.view()).is_empty());
    r.send(search("b"));
    r.until(|v| !v.vip.matches.is_empty()).await;
    r.send(set("U2", true));
    r.until(|v| v.vip.matches.is_empty() && ids(v) == ["U1", "U2"])
        .await;

    let row = |v: &ViewState| {
        let mut rows = v.sections.iter().flat_map(|s| &s.rows);
        rows.find(|r| r.id == "D1")
            .map(|r| (r.vip, r.vip_can_change))
    };
    assert_eq!(row(&r.core.view()), Some((true, true)));
    r.send(Command::OpenFullProfile {
        user_id: "U1".into(),
    });
    let v = r.until(|v| v.full_profile.is_some()).await;
    let p = v.full_profile.as_ref().unwrap();
    assert!(p.vip && p.vip_can_change);
    r.send(Command::OpenProfile { user_id: ME.into() });
    let v = r.until(|v| v.profile.is_some()).await;
    let p = v.profile.as_ref().unwrap();
    assert!(!p.vip && !p.vip_can_change, "never yourself");
}

#[tokio::test(start_paused = true)]
async fn an_event_after_our_write_is_taken() {
    let r = start(writable("")).await;
    r.send(set("U1", true));
    r.when(|s| !s.writes().is_empty()).await;
    r.settle().await;
    r.event(Event::PrefChange {
        name: VIPS.into(),
        value: json!("U2"),
    });
    listed(&r, &["U2"]).await;
}
