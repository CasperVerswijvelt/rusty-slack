//! Presence, typing frames, muting, preferences and DM open and close.

use crate::realtime_support::*;

/// Frames the core sent since the last call.
fn frames(out: &Arc<Mutex<UnboundedReceiver<OutFrame>>>) -> Vec<OutFrame> {
    let mut rx = out.lock().unwrap();
    let mut sent = Vec::new();
    while let Ok(f) = rx.try_recv() {
        sent.push(f);
    }
    sent
}

fn sub(ids: &[&str]) -> OutFrame {
    OutFrame::PresenceSub {
        ids: ids.iter().map(|s| s.to_string()).collect(),
    }
}

fn query(ids: &[&str]) -> OutFrame {
    OutFrame::PresenceQuery {
        ids: ids.iter().map(|s| s.to_string()).collect(),
    }
}

#[tokio::test(start_paused = true)]
async fn presence_query_follows_each_sub() {
    let (f, gw) = fake();
    let out = f.out.clone();
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    assert_eq!(
        frames(&out),
        [sub(&[ME, "U1"]), query(&[ME, "U1"])],
        "connect"
    );
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
    }
    r.send(Command::Refresh);
    r.until(|v| has_row(v, "D2")).await;
    r.settle().await;
    let both = [ME, "U1", "U3"];
    assert_eq!(frames(&out), [sub(&both), query(&both)], "DM change");
}

#[tokio::test(start_paused = true)]
async fn presence_sub_sent_on_connect_with_dm_peers() {
    let (f, gw) = fake();
    let out = f.out.clone();
    let r = start(f, gw).await;
    // You and the DM peer; group DM members (U2) are not subscribed.
    assert_eq!(frames(&out), [sub(&[ME, "U1"]), query(&[ME, "U1"])]);
    // Every new connection gets it again.
    reconnect(&r).await;
    r.settle().await;
    assert_eq!(frames(&out), [sub(&[ME, "U1"]), query(&[ME, "U1"])]);
}

#[tokio::test(start_paused = true)]
async fn presence_sub_resent_when_dm_opens() {
    let (f, gw) = fake();
    let out = f.out.clone();
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    frames(&out);
    // A sync with the same DMs sends nothing.
    r.send(Command::Refresh);
    r.settle().await;
    assert!(frames(&out).is_empty());
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
    }
    r.send(Command::Refresh);
    r.until(|v| has_row(v, "D2")).await;
    r.settle().await;
    assert_eq!(
        frames(&out),
        [sub(&[ME, "U1", "U3"]), query(&[ME, "U1", "U3"])]
    );
}

#[tokio::test(start_paused = true)]
async fn presence_change_updates_dm_rows() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(row(&r.core.view(), "D1").presence, None);
    r.event(Event::PresenceChange {
        users: vec!["U1".into(), "U2".into()],
        presence: Presence::Active,
    });
    let v = r
        .until(|v| row(v, "D1").presence == Some(Presence::Active))
        .await;
    // Only one-to-one DMs show a dot.
    assert_eq!(row(&v, "G1").presence, None);
    assert_eq!(row(&v, "C1").presence, None);
    let jump = |v: &ViewState| v.jump_items().into_iter().find(|j| j.id == "D1").unwrap();
    assert_eq!(jump(&v).presence, Some(Presence::Active));
    assert_eq!(v.selected_presence, None);

    r.open("D1", 1).await;
    let v = r.core.view();
    assert_eq!(v.selected_presence, Some(Presence::Active));
    r.event(Event::PresenceChange {
        users: vec!["U1".into()],
        presence: Presence::Away,
    });
    let v = r
        .until(|v| row(v, "D1").presence == Some(Presence::Away))
        .await;
    assert_eq!(v.selected_presence, Some(Presence::Away));
    assert_eq!(jump(&v).presence, Some(Presence::Away));
}

#[tokio::test(start_paused = true)]
async fn manual_presence_sets_self() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(r.core.view().self_presence, None);
    r.event(Event::ManualPresenceChange {
        presence: Presence::Away,
    });
    r.until(|v| v.self_presence == Some(Presence::Away)).await;
    r.event(Event::PresenceChange {
        users: vec![ME.into()],
        presence: Presence::Active,
    });
    r.until(|v| v.self_presence == Some(Presence::Active)).await;
}

fn typing_entry(channel: &str, thread_ts: Option<&str>, name: &str) -> TypingEntry {
    TypingEntry {
        channel: channel.into(),
        thread_ts: thread_ts.map(Into::into),
        user: format!("U-{name}"),
        name: name.into(),
    }
}

#[test]
fn typing_line_formats_one_two_many() {
    let mut v = ViewState::default();
    assert_eq!(v.typing_line("C1", None), None);
    v.typing.push(typing_entry("C1", None, "Ana"));
    v.typing.push(typing_entry("C1", Some(A), "Zed"));
    v.typing.push(typing_entry("C2", None, "Kim"));
    assert_eq!(v.typing_line("C1", None).as_deref(), Some("Ana is typing…"));
    assert_eq!(
        v.typing_line("C1", Some(A)).as_deref(),
        Some("Zed is typing…")
    );
    assert_eq!(v.typing_line("C1", Some(B)), None);
    v.typing.push(typing_entry("C1", None, "Bo"));
    assert_eq!(
        v.typing_line("C1", None).as_deref(),
        Some("Ana and Bo are typing…")
    );
    v.typing.push(typing_entry("C1", None, "Cy"));
    assert_eq!(
        v.typing_line("C1", None).as_deref(),
        Some("Several people are typing…")
    );
}

#[test]
fn typing_marks_the_names() {
    let mut v = ViewState::default();
    v.typing.push(typing_entry("C1", None, "Ana"));
    v.typing.push(typing_entry("C1", None, "Bo"));
    let (line, marks) = v.typing_marked("C1", None).unwrap();
    let names: Vec<&str> = marks.iter().map(|r| &line[r.clone()]).collect();
    assert_eq!(names, ["Ana", "Bo"]);
    v.typing.push(typing_entry("C1", None, "Cy"));
    assert!(v.typing_marked("C1", None).unwrap().1.is_empty());
}

fn typing(channel: &str, user: &str, thread_ts: Option<&str>) -> Event {
    Event::UserTyping {
        channel: channel.into(),
        user: user.into(),
        thread_ts: thread_ts.map(Into::into),
    }
}

#[tokio::test(start_paused = true)]
async fn typing_expires_after_6s() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(typing("C1", "U1", None));
    let v = r.until(|v| v.typing_line("C1", None).is_some()).await;
    assert_eq!(
        v.typing_line("C1", None).as_deref(),
        Some("Peer U1 is typing…")
    );
    // Another event 5 s in starts the 6 s again.
    tokio::time::sleep(Duration::from_secs(5)).await;
    r.event(typing("C1", "U1", None));
    tokio::time::sleep(Duration::from_millis(5_900)).await;
    assert!(r.core.view().typing_line("C1", None).is_some());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(r.core.view().typing_line("C1", None), None);
    assert!(r.core.view().typing.is_empty());
}

/// A typer the cache does not know shows as "Someone" until `users.info` names them.
#[tokio::test(start_paused = true)]
async fn unknown_typer_named_after_fetch() {
    let (f, gw) = fake();
    let gate = f.user_gate.clone();
    let r = start(f, gw).await;
    hold(&gate);
    r.event(typing("C1", "U9", None));
    r.until(|v| v.typing_line("C1", None).as_deref() == Some("Someone is typing…"))
        .await;
    release(&gate);
    r.until(|v| v.typing_line("C1", None).as_deref() == Some("Peer U9 is typing…"))
        .await;
}

#[tokio::test(start_paused = true)]
async fn message_clears_typing() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.event(typing("C1", "U1", None));
    r.event(typing("C1", "U2", None));
    r.event(typing("C1", "U1", Some(A)));
    r.until(|v| v.typing_line("C1", None).as_deref() == Some("Peer U1 and Peer U2 are typing…"))
        .await;
    r.event(new_message("C1", msg(C, "U1", "three")));
    let v = r
        .until(|v| v.typing_line("C1", None).as_deref() == Some("Peer U2 is typing…"))
        .await;
    // Their typing in a thread of that channel ends too.
    assert_eq!(v.typing_line("C1", Some(A)), None);
}

#[tokio::test(start_paused = true)]
async fn own_typing_never_shown() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(typing("C1", ME, None));
    r.event(typing("C1", "U1", None));
    let v = r.until(|v| !v.typing.is_empty()).await;
    assert_eq!(v.typing.len(), 1);
    assert_eq!(
        v.typing_line("C1", None).as_deref(),
        Some("Peer U1 is typing…")
    );
}

fn typing_out(channel: &str, thread_ts: Option<&str>) -> OutFrame {
    OutFrame::Typing {
        channel: channel.into(),
        thread_ts: thread_ts.map(Into::into),
    }
}

fn typing_cmd(channel: &str, thread_ts: Option<&str>) -> Command {
    Command::Typing {
        channel: channel.into(),
        thread_ts: thread_ts.map(Into::into),
    }
}

#[tokio::test(start_paused = true)]
async fn typing_frames_throttled_per_conversation() {
    let (f, gw) = fake();
    let out = f.out.clone();
    let r = start(f, gw).await;
    frames(&out);
    r.send(typing_cmd("C1", None));
    r.send(typing_cmd("C1", None));
    r.send(typing_cmd("C1", Some(A)));
    r.send(typing_cmd("C2", None));
    // Not a conversation of this sidebar.
    r.send(typing_cmd("C9", None));
    r.settle().await;
    assert_eq!(
        frames(&out),
        [
            typing_out("C1", None),
            typing_out("C1", Some(A)),
            typing_out("C2", None)
        ]
    );
    tokio::time::sleep(Duration::from_millis(2_850)).await;
    r.send(typing_cmd("C1", None));
    r.settle().await;
    assert!(frames(&out).is_empty());
    tokio::time::sleep(Duration::from_millis(100)).await;
    r.send(typing_cmd("C1", None));
    r.settle().await;
    assert_eq!(frames(&out), [typing_out("C1", None)]);
}

/// The fake with `muted` muted at boot.
/// Boot's mute prefs with `ids` under `muted_channels`.
fn mute_list(ids: &[&str]) -> std::collections::BTreeMap<String, Vec<String>> {
    [(
        "muted_channels".to_string(),
        ids.iter().map(|s| s.to_string()).collect(),
    )]
    .into()
}

fn fake_muted(muted: &[&str]) -> (Fake, UnboundedSender<GatewayEvent>) {
    let (f, gw) = fake();
    f.boot.lock().unwrap().muted = mute_list(muted);
    (f, gw)
}

#[tokio::test(start_paused = true)]
async fn muted_channel_never_notifies() {
    let (f, gw) = fake_muted(&["C2"]);
    let r = start(f, gw).await;
    r.event(new_message("C2", msg(C, "U1", "<@U0> look")));
    r.event(new_message("C2", msg(D, "U1", "<!channel> all")));
    r.event(new_message("C1", msg(E, "U1", "<@U0> here")));
    r.settle().await;
    let got = r.core.take_notifications();
    let channels: Vec<_> = got.iter().map(|n| n.channel.as_str()).collect();
    assert_eq!(channels, ["C1"]);
}

#[tokio::test(start_paused = true)]
async fn muted_dm_never_notifies() {
    let (f, gw) = fake_muted(&["D1", "G1"]);
    let r = start(f, gw).await;
    r.send(Command::WindowFocus(false));
    r.event(new_message("D1", msg(C, "U1", "ping <@U0>")));
    r.event(new_message("G1", msg(D, "U2", "group ping")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
}

#[tokio::test(start_paused = true)]
async fn muted_row_not_bold_but_keeps_mentions() {
    let (f, gw) = fake_muted(&["C2"]);
    *f.counts.lock().unwrap() = counts(&[
        ("C1", true, 0, C, B),
        ("C2", true, 0, C, B),
        ("D1", false, 0, B, B),
        ("G1", false, 0, B, B),
    ]);
    let r = start(f, gw).await;
    let v = r.core.view();
    assert!(row(&v, "C1").unread && !row(&v, "C1").muted);
    let c2 = row(&v, "C2");
    assert!(c2.muted);
    assert!(!c2.unread, "a muted row is not bold for plain unreads");
    r.event(new_message("C2", msg(D, "U1", "<@U0> see this")));
    let v = r.until(|v| row(v, "C2").mentions == 1).await;
    let c2 = row(&v, "C2");
    assert!(
        c2.muted && !c2.unread,
        "the mention badge shows, the row stays dim"
    );
}

#[tokio::test(start_paused = true)]
async fn rail_badge_skips_muted_unread() {
    let (f, gw) = fake_muted(&["C2"]);
    *f.counts.lock().unwrap() = counts(&[
        ("C1", false, 0, B, B),
        ("C2", true, 0, C, B),
        ("D1", false, 0, B, B),
        ("G1", false, 0, B, B),
    ]);
    let r = start(f, gw).await;
    assert_eq!(r.core.view().rail_badge(), RailBadge::default());
    r.event(new_message("C2", msg(D, "U1", "<@U0> ping")));
    let v = r.until(|v| v.rail_badge().mentions == 1).await;
    assert!(!v.rail_badge().unread, "muted unreads leave the dot off");
    r.event(new_message("C1", msg(E, "U1", "plain")));
    let v = r.until(|v| v.rail_badge().unread).await;
    assert_eq!(v.rail_badge().mentions, 1);
}

fn pref(name: &str, value: serde_json::Value) -> Event {
    Event::PrefChange {
        name: name.into(),
        value,
    }
}

#[tokio::test(start_paused = true)]
async fn pref_change_updates_mute() {
    let (f, gw) = fake_muted(&["C2"]);
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    assert!(row(&r.core.view(), "C2").muted);
    r.event(pref("muted_channels", serde_json::json!("C1, D1")));
    let v = r.until(|v| row(v, "C1").muted).await;
    assert!(row(&v, "D1").muted && !row(&v, "C2").muted);
    r.event(new_message("D1", msg(C, "U1", "quiet")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
    // The newer form, as a JSON string; other prefs and unreadable values change nothing.
    r.event(pref(
        "all_notifications_prefs",
        serde_json::json!(r#"{"channels":{"C2":{"muted":true},"C1":{"muted":false}}}"#),
    ));
    let v = r.until(|v| row(v, "C2").muted).await;
    assert!(
        row(&v, "C1").muted && row(&v, "D1").muted,
        "muted_channels still lists them"
    );
    r.event(pref("muted_channels", serde_json::json!(42)));
    r.event(pref(
        "all_notifications_prefs",
        serde_json::json!("{broken"),
    ));
    r.event(pref("dnd_enabled", serde_json::json!(true)));
    r.settle().await;
    assert!(row(&r.core.view(), "C2").muted);
    // A sync takes boot's list again.
    boot.lock().unwrap().muted = mute_list(&["G1"]);
    r.send(Command::Refresh);
    let v = r.until(|v| row(v, "G1").muted).await;
    assert!(!row(&v, "C2").muted);
}

#[tokio::test(start_paused = true)]
async fn im_created_triggers_sync_and_shows_dm() {
    let (f, gw) = fake();
    let boot = f.boot.clone();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    calls.lock().unwrap().clear();
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
        let mut g2 = api_conv("G2", "mpdm-u3--u4-1", ApiKind::Mpim, None);
        g2.members = vec![ME.into(), "U3".into(), "U4".into()];
        b.mpims.push(g2);
        b.is_open.push("G2".into());
    }
    r.event(Event::ImCreated {
        channel: "D2".into(),
        user: Some("U3".into()),
    });
    let v = r.until(|v| has_row(v, "D2")).await;
    assert_eq!(row(&v, "D2").name, "Peer U3");
    assert!(calls.lock().unwrap().iter().any(|c| c == "counts"));
    r.event(Event::MpimJoined {
        channel: "G2".into(),
    });
    r.until(|v| has_row(v, "G2")).await;
    // A DM closed here and opened again shows again.
    close(&boot, "D1");
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.until(|v| !has_row(v, "D1")).await;
    {
        let mut b = boot.lock().unwrap();
        b.is_open.push("D1".into());
        b.ims[0].is_open = Some(true);
    }
    r.event(Event::ImCreated {
        channel: "D1".into(),
        user: Some("U1".into()),
    });
    r.until(|v| has_row(v, "D1")).await;
}

#[tokio::test(start_paused = true)]
async fn im_close_hides_dm_until_new_message() {
    let (f, gw) = fake();
    let (boot, live_counts) = (f.boot.clone(), f.counts.clone());
    let r = start(f, gw).await;
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    let v = r.until(|v| !has_row(v, "D1")).await;
    assert!(v.jump_items().iter().all(|j| j.id != "D1"));
    // Slack closes it too; a sync keeps it hidden.
    close(&boot, "D1");
    r.send(Command::Refresh);
    r.settle().await;
    assert!(!has_row(&r.core.view(), "D1"));
    // A new message makes it unread on Slack's side: the sync it starts lists it.
    *live_counts.lock().unwrap() = counts(&[
        ("C1", false, 0, B, B),
        ("C2", false, 0, B, B),
        ("D1", true, 0, C, B),
        ("G1", false, 0, B, B),
    ]);
    r.event(new_message("D1", msg(C, "U1", "back again")));
    let v = r.until(|v| has_row(v, "D1")).await;
    assert!(row(&v, "D1").unread);
}

/// Marks DM or group DM `id` closed in boot, as Slack does after `im_close`.
fn close(boot: &Mutex<UserBoot>, id: &str) {
    let mut b = boot.lock().unwrap();
    b.is_open.retain(|o| o != id);
    let b = &mut *b;
    for c in b.ims.iter_mut().chain(b.mpims.iter_mut()) {
        if c.id == id {
            c.is_open = Some(false);
        }
    }
}

/// Closed in another client, opened again there: the next sync lists it open and shows it.
#[tokio::test(start_paused = true)]
async fn sync_listing_dm_open_unhides_it() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.until(|v| !has_row(v, "D1")).await;
    r.send(Command::Refresh);
    r.until(|v| has_row(v, "D1")).await;
}

#[tokio::test(start_paused = true)]
async fn im_open_unhides_dm() {
    let (f, gw) = fake();
    let (boot, calls) = (f.boot.clone(), f.calls.clone());
    let r = start(f, gw).await;
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.until(|v| !has_row(v, "D1")).await;
    calls.lock().unwrap().clear();
    r.event(Event::ImOpen {
        channel: "D1".into(),
        user: Some("U1".into()),
    });
    r.until(|v| has_row(v, "D1")).await;
    r.settle().await;
    assert!(calls.lock().unwrap().is_empty(), "a known DM needs no sync");
    // One the sidebar lacks comes with a sync.
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
    }
    r.event(Event::ImOpen {
        channel: "D2".into(),
        user: Some("U3".into()),
    });
    r.until(|v| has_row(v, "D2")).await;
}

#[tokio::test(start_paused = true)]
async fn mpim_close_hides_group_dm() {
    let (f, gw) = fake();
    let boot = f.boot.clone();
    let r = start(f, gw).await;
    r.event(Event::MpimClose {
        channel: "G1".into(),
    });
    r.until(|v| !has_row(v, "G1")).await;
    close(&boot, "G1");
    r.send(Command::Refresh);
    r.settle().await;
    assert!(!has_row(&r.core.view(), "G1"));
}

#[tokio::test(start_paused = true)]
async fn im_created_during_sync_runs_another_sync() {
    let (f, gw) = fake();
    let (boot, gate) = (f.boot.clone(), f.boot_gate.clone());
    let r = start(f, gw).await;
    // A sync that read boot before the DM existed.
    hold(&gate);
    r.send(Command::Refresh);
    r.settle().await;
    {
        let mut b = boot.lock().unwrap();
        b.ims.push(api_conv("D2", "", ApiKind::Im, Some("U3")));
        b.is_open.push("D2".into());
    }
    r.event(Event::ImCreated {
        channel: "D2".into(),
        user: Some("U3".into()),
    });
    r.settle().await;
    release(&gate);
    r.until(|v| has_row(v, "D2")).await;
}

/// A DM closed while a sync waits for boot: boot, read while it was still open, does not
/// show it again.
#[tokio::test(start_paused = true)]
async fn im_close_during_sync_stays_hidden() {
    let (f, gw) = fake();
    let gate = f.boot_gate.clone();
    let r = start(f, gw).await;
    hold(&gate);
    r.send(Command::Refresh);
    r.settle().await;
    r.event(Event::ImClose {
        channel: "D1".into(),
    });
    r.until(|v| !has_row(v, "D1")).await;
    release(&gate);
    r.settle().await;
    assert!(!has_row(&r.core.view(), "D1"));
}

/// A mute changed while a sync waits for boot: boot's older list does not undo it.
#[tokio::test(start_paused = true)]
async fn pref_change_during_sync_is_kept() {
    let (f, gw) = fake();
    let gate = f.boot_gate.clone();
    let r = start(f, gw).await;
    hold(&gate);
    r.send(Command::Refresh);
    r.settle().await;
    r.event(pref("muted_channels", serde_json::json!("C1")));
    r.until(|v| row(v, "C1").muted).await;
    release(&gate);
    r.settle().await;
    assert!(row(&r.core.view(), "C1").muted);
}

#[tokio::test(start_paused = true)]
async fn pref_change_of_one_source_keeps_the_other() {
    let (f, gw) = fake();
    f.boot.lock().unwrap().muted = [
        ("muted_channels".to_string(), vec!["C1".to_string()]),
        (
            "all_notifications_prefs".to_string(),
            vec!["C2".to_string()],
        ),
    ]
    .into();
    let r = start(f, gw).await;
    let v = r.core.view();
    assert!(row(&v, "C1").muted && row(&v, "C2").muted);
    r.event(pref("muted_channels", serde_json::json!("D1")));
    let v = r.until(|v| row(v, "D1").muted).await;
    assert!(!row(&v, "C1").muted && row(&v, "C2").muted);
    r.event(pref(
        "all_notifications_prefs",
        serde_json::json!({"channels": {"C2": {"muted": false}}}),
    ));
    let v = r.until(|v| !row(v, "C2").muted).await;
    assert!(row(&v, "D1").muted);
}
