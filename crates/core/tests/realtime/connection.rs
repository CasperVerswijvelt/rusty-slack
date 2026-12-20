//! Threads, reconnects, store writes, user changes, refetch races and pending-send echoes.

use crate::realtime_support::*;

fn thread_page(root: (&str, &str), replies: &[(&str, &str)]) -> HistoryPage {
    let mut parent = msg(root.0, "U1", root.1);
    parent.thread_ts = Some(root.0.into());
    parent.reply_count = replies.len() as u32;
    parent.latest_reply = replies.last().map(|r| r.0.into());
    HistoryPage {
        messages: std::iter::once(parent)
            .chain(replies.iter().map(|(ts, t)| reply(ts, root.0, "U2", t)))
            .collect(),
        has_more: false,
        next_cursor: None,
    }
}

#[tokio::test(start_paused = true)]
async fn thread_reply_updates_open_thread_and_parent_count() {
    let (f, gw) = fake();
    let mut parent = msg(A, "U1", "one");
    parent.thread_ts = Some(A.into());
    parent.reply_count = 1;
    parent.latest_reply = Some("1700000150.000100".into());
    f.history.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages: vec![msg(B, "U2", "two"), parent],
            has_more: false,
            next_cursor: None,
        },
    );
    f.threads.lock().unwrap().insert(
        A.into(),
        thread_page((A, "one"), &[("1700000150.000100", "r1")]),
    );
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 2))
        .await;

    r.event(new_message("C1", reply(C, A, "U2", "r2")));
    let v = r
        .until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 3))
        .await;
    let t = v.thread.as_ref().unwrap();
    assert_eq!(texts(&t.rows), ["one", "r1", "r2"]);
    assert_eq!(t.rows[0].reply_count, 2);
    assert_eq!(v.messages[0].reply_count, 2);
    assert_eq!(
        texts(&v.messages),
        ["one", "two"],
        "a reply stays in the thread"
    );

    // The same reply again (a second delivery) counts once.
    r.event(new_message("C1", reply(C, A, "U2", "r2")));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages[0].reply_count, 2);
    assert_eq!(v.thread.as_ref().unwrap().rows.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn reconnect_refetches_counts_and_open_history() {
    let (f, gw) = fake();
    f.threads
        .lock()
        .unwrap()
        .insert(A.into(), thread_page((A, "one"), &[(C, "r1")]));
    let calls = f.calls.clone();
    let counts_now = f.counts.clone();
    let history = f.history.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 2))
        .await;

    *counts_now.lock().unwrap() = counts(&[("C2", true, 4, E, B)]);
    history.lock().unwrap().insert(
        "C1".into(),
        page(
            &[(A, "U1", "one"), (B, "U2", "two"), (D, "U1", "missed")],
            false,
        ),
    );
    calls.lock().unwrap().clear();
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    r.gateway(GatewayEvent::Connected);
    let v = r
        .until(|v| row(v, "C2").mentions == 4 && v.messages.len() == 3)
        .await;
    assert!(row(&v, "C2").unread);
    assert_eq!(texts(&v.messages), ["one", "two", "missed"]);
    let calls = calls.lock().unwrap().clone();
    for want in ["counts", "history C1", &format!("replies C1 {A}")] {
        assert!(calls.iter().any(|c| c == want), "{want} not in {calls:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn connecting_banner_after_three_seconds_offline() {
    let (f, gw) = fake();
    let n = Arc::new(Notify::new());
    let notify = n.clone();
    let core = Core::start_in_runtime(
        store_with_workspace(),
        f,
        chrono_tz::Europe::Brussels,
        MediaOptions::default(),
        move || notify.notify_one(),
    );
    let r = Run { core, n, gw };
    let ms = |n| tokio::time::sleep(Duration::from_millis(n));
    // Not connected yet at start.
    ms(2900).await;
    assert!(!r.core.view().connecting_banner);
    ms(200).await;
    assert!(r.core.view().connecting_banner);
    r.gateway(GatewayEvent::Connected);
    r.until(|v| !v.connecting_banner).await;

    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    ms(1000).await;
    // Retries do not restart the 3 s.
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(2),
    });
    ms(1900).await;
    assert!(!r.core.view().connecting_banner);
    ms(200).await;
    assert!(r.core.view().connecting_banner);

    // Back within 3 s: no banner.
    r.gateway(GatewayEvent::Connected);
    r.until(|v| !v.connecting_banner).await;
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    ms(2000).await;
    r.gateway(GatewayEvent::Connected);
    ms(5000).await;
    assert!(!r.core.view().connecting_banner);
}

#[tokio::test(start_paused = true)]
async fn auth_failure_signs_out() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.gateway(GatewayEvent::AuthFailed);
    let v = r
        .until(|v| v.status == Status::SignedOut { by_user: false })
        .await;
    assert!(!v.connecting_banner);
    // The realtime stream is shut down.
    r.settle().await;
    assert!(r.gw.is_closed());
}

#[tokio::test(start_paused = true)]
async fn events_are_written_to_store() {
    let path = std::env::temp_dir().join(format!("rusty-slack-rt-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let (f, gw) = fake();
    let r = start_on(store, f, gw).await;
    r.open("C1", 2).await;
    r.event(new_message("C1", msg(C, "U1", "three")));
    let mut edit = msg(B, "U2", "two, edited");
    edit.edited = true;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: edit,
    });
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: A.into(),
    });
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: C.into(),
        name: "wave".into(),
        user: "U2".into(),
    });
    r.event(new_message("C2", msg(D, "U1", "<!here> elsewhere")));
    r.event(Event::Joined {
        conversation: api_conv("C3", "design", ApiKind::Channel, None),
    });
    r.event(Event::Marked {
        channel: "D1".into(),
        ts: C.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    r.until(|v| has_row(v, "C3") && row(v, "C2").unread).await;
    r.settle().await;

    let check = Store::open(&path).unwrap();
    let msgs = check.latest_messages("C1", 10).unwrap();
    let got: Vec<(&str, &str, bool)> = msgs
        .iter()
        .map(|m| (m.ts.as_str(), m.text.as_str(), m.edited))
        .collect();
    assert_eq!(got, [(B, "two, edited", true), (C, "three", false)]);
    assert_eq!(msgs[1].reactions[0].name, "wave");
    assert_eq!(
        check.latest_messages("C2", 10).unwrap()[0].text,
        "<!here> elsewhere"
    );
    let convs = check.conversations().unwrap();
    let conv = |id: &str| convs.iter().find(|c| c.id == id).unwrap().clone();
    assert!(conv("C2").unread);
    assert_eq!(conv("C2").mentions, 1);
    assert_eq!(conv("C3").name, "design");
    assert_eq!(conv("D1").last_read.as_deref(), Some(C));
    drop(r);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test(start_paused = true)]
async fn user_change_updates_name() {
    let path = std::env::temp_dir().join(format!("rusty-slack-uc-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    let (f, gw) = fake();
    let r = start_on(store, f, gw).await;
    let v = r.open("C1", 2).await;
    assert_eq!(v.messages[0].author, "Peer U1");
    r.settle().await;

    let mut changed = user_of("U1", "Alice");
    changed.avatar_url = Some("https://avatars.example/U1.png".into());
    r.event(Event::UserChange(changed));
    let v = r.until(|v| v.messages[0].author == "Alice").await;
    assert_eq!(v.messages[0].author, "Alice");
    r.settle().await;

    let check = Store::open(&path).unwrap();
    let u = check.users(&["U1".to_string()]).unwrap();
    assert_eq!(u[0].display_name, "Alice");
    assert_eq!(
        u[0].avatar_url.as_deref(),
        Some("https://avatars.example/U1.png")
    );
    drop(r);
    let _ = std::fs::remove_file(&path);
}

/// A store file holding the workspace, under a name unique to `tag` and this process.
fn file_store(tag: &str) -> (std::path::PathBuf, Store) {
    let path =
        std::env::temp_dir().join(format!("rusty-slack-{tag}-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let store = Store::open(&path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T1".into(),
            team_name: "Acme".into(),
            team_url: "https://acme.slack.com/".into(),
            self_user_id: ME.into(),
            icon_url: None,
        })
        .unwrap();
    (path, store)
}

/// Sends a known user's change and waits for it to show: every event sent before is handled.
async fn barrier(r: &Run) {
    r.event(Event::UserChange(user_of("U2", "Bob")));
    r.until(|v| v.messages.get(1).is_some_and(|m| m.author == "Bob"))
        .await;
}

#[tokio::test]
async fn user_change_without_handle_keeps_cached_name() {
    let (path, store) = file_store("uc-bare");
    let (f, gw) = fake();
    let r = start_on(store, f, gw).await;
    r.open("C1", 2).await;
    r.settle().await;

    let mut bare = user_of("U1", "");
    bare.name = String::new();
    bare.display_name = None;
    r.event(Event::UserChange(bare));
    barrier(&r).await;
    assert_eq!(r.core.view().messages[0].author, "Peer U1");

    let u = Store::open(&path)
        .unwrap()
        .users(&["U1".to_string()])
        .unwrap();
    assert_eq!(u[0].display_name, "Peer U1");
    drop(r);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn user_change_of_unknown_user_not_stored() {
    let (path, store) = file_store("uc-unknown");
    let (f, gw) = fake();
    let r = start_on(store, f, gw).await;
    r.open("C1", 2).await;
    r.settle().await;

    r.event(Event::UserChange(user_of("U9", "Stranger")));
    barrier(&r).await;

    let check = Store::open(&path).unwrap();
    assert!(check.users(&["U9".to_string()]).unwrap().is_empty());
    drop(r);
    let _ = std::fs::remove_file(&path);
}

/// Waits until the fake recorded `want`.
async fn called(r: &Run, calls: &Arc<Mutex<Vec<String>>>, want: &str) {
    for _ in 0..200 {
        if calls.lock().unwrap().iter().any(|c| c == want) {
            return;
        }
        r.settle().await;
    }
    panic!("{want} never called: {:?}", calls.lock().unwrap());
}

/// Opens `id` again with its refetch held: the view shows what the cache holds.
async fn cached_rows(r: &Run, gate: &Gate, id: &str) -> Vec<String> {
    r.open("C2", 0).await;
    hold(gate);
    r.send(Command::OpenChannel(id.into()));
    let v = r.until(|v| v.selected.as_deref() == Some(id)).await;
    release(gate);
    texts(&v.messages)
}

#[tokio::test(start_paused = true)]
async fn refetch_keeps_message_arriving_during_fetch() {
    let (f, gw) = fake();
    let (calls, gate) = (f.calls.clone(), f.history_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    hold(&gate);
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    called(&r, &calls, "history C1").await;

    // Slack's page, already read, lacks it.
    r.event(new_message("C1", msg(C, "U1", "three")));
    r.until(|v| v.messages.len() == 3).await;
    release(&gate);
    r.settle().await;
    assert_eq!(texts(&r.core.view().messages), ["one", "two", "three"]);
    assert_eq!(cached_rows(&r, &gate, "C1").await, ["one", "two", "three"]);
}

#[tokio::test(start_paused = true)]
async fn refetch_keeps_own_post_during_fetch() {
    let (f, gw) = fake();
    let (calls, gate) = (f.calls.clone(), f.history_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    hold(&gate);
    calls.lock().unwrap().clear();
    r.send(Command::Refresh);
    called(&r, &calls, "history C1").await;

    r.send(send_text("C1", "sent now"));
    r.until(|v| {
        v.messages.len() == 3 && v.messages.iter().all(|m| m.send_state == SendState::Sent)
    })
    .await;
    release(&gate);
    r.settle().await;
    assert_eq!(texts(&r.core.view().messages), ["one", "two", "sent now"]);
    assert_eq!(
        cached_rows(&r, &gate, "C1").await,
        ["one", "two", "sent now"]
    );
}

fn thread_rows(v: &ViewState) -> Vec<String> {
    texts(&v.thread.as_ref().expect("a thread").rows)
}

#[tokio::test(start_paused = true)]
async fn thread_refetch_keeps_reply_arriving_during_fetch() {
    let (f, gw) = fake();
    f.threads.lock().unwrap().insert(
        A.into(),
        thread_page((A, "one"), &[("1700000150.000100", "r1")]),
    );
    let (calls, gate) = (f.calls.clone(), f.replies_gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let open_thread = || Command::OpenThread {
        channel: "C1".into(),
        ts: A.into(),
    };
    r.send(open_thread());
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 2))
        .await;
    hold(&gate);
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    called(&r, &calls, &format!("replies C1 {A}")).await;

    r.event(new_message("C1", reply(C, A, "U2", "r2")));
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 3))
        .await;
    release(&gate);
    r.settle().await;
    assert_eq!(thread_rows(&r.core.view()), ["one", "r1", "r2"]);

    // Stored too: reopened with the refetch held, the cache shows it.
    r.send(Command::CloseThread);
    r.until(|v| v.thread.is_none()).await;
    hold(&gate);
    r.send(open_thread());
    let v = r.until(|v| v.thread.is_some()).await;
    release(&gate);
    assert_eq!(thread_rows(&v), ["one", "r1", "r2"]);
}

#[tokio::test(start_paused = true)]
async fn late_echo_with_two_in_flight_keeps_second_pending_and_its_failure() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    f.post_fail_texts.lock().unwrap().insert("second".into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "first"));
    r.send(send_text("C1", "second"));
    r.until(|v| v.messages.len() == 4).await;

    // "first" is answered; its echo comes after the answer.
    gate.add_permits(1);
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(0)))
        .await;
    r.event(new_message("C1", msg(&posted_ts(0), ME, "first")));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "first", "second"]);
    assert_eq!(v.messages[3].send_state, SendState::Pending);

    // "second" fails: its text stays.
    gate.add_permits(1);
    let v = r
        .until(|v| v.messages.last().unwrap().send_state == SendState::Failed)
        .await;
    assert_eq!(texts(&v.messages), ["one", "two", "first", "second"]);
}

#[tokio::test(start_paused = true)]
async fn early_echo_with_rewritten_text_hides_pending_row() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    let sent = "see https://example.com";
    f.post_fail_texts.lock().unwrap().insert(sent.into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", sent));
    r.until(|v| v.messages.len() == 3).await;

    // Slack auto-links the URL in the echo, before chat.postMessage answers.
    r.event(new_message(
        "C1",
        msg(&posted_ts(0), ME, "see <https://example.com>"),
    ));
    let v = r
        .until(|v| v.messages.last().is_some_and(|m| m.ts == posted_ts(0)))
        .await;
    assert_eq!(v.messages.len(), 3);

    // The answer is lost: no failed row beside the real message, nothing to retry.
    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages.len(), 3);
    assert!(v.messages.iter().all(|m| m.send_state == SendState::Sent));
}

#[tokio::test(start_paused = true)]
async fn fallback_echo_then_failure_shows_failed_row() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    f.post_fail_texts.lock().unwrap().insert("from here".into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "from here"));
    r.until(|v| v.messages.len() == 3).await;

    // An own message sent from the phone arrives while the send is pending.
    r.event(new_message("C1", msg(&posted_ts(5), ME, "from my phone")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(5)))
        .await;

    // The send fails: its text stays, beside the phone message.
    gate.add_permits(1);
    let v = r
        .until(|v| v.messages.iter().any(|m| m.send_state == SendState::Failed))
        .await;
    assert_eq!(
        texts(&v.messages),
        ["one", "two", "from my phone", "from here"]
    );
    assert_eq!(v.messages[2].ts, posted_ts(5));
    assert_eq!(v.messages[2].send_state, SendState::Sent);
    assert_eq!(v.messages[3].send_state, SendState::Failed);
}

#[tokio::test(start_paused = true)]
async fn own_echo_upgrades_fallback_match_then_failure_drops_row() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    f.post_fail_texts.lock().unwrap().insert("a".into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "a"));
    r.until(|v| v.messages.len() == 3).await;

    // A phone message takes the pending row by fallback, then the send's own echo arrives.
    r.event(new_message("C1", msg(&posted_ts(5), ME, "p")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(5)))
        .await;
    r.event(new_message("C1", msg(&posted_ts(6), ME, "a")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(6)))
        .await;

    // The answer is lost after Slack took it: one "a", nothing to retry.
    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "p", "a"]);
    assert!(v.messages.iter().all(|m| m.send_state == SendState::Sent));
}

#[tokio::test(start_paused = true)]
async fn same_text_sends_second_echo_does_not_hide_first_failure() {
    let (mut f, gw) = fake();
    let gates = [Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0))];
    f.post_call_gates = gates.to_vec();
    f.post_fail_calls.insert(0);
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "x"));
    r.send(send_text("C1", "x"));
    r.until(|v| v.messages.len() == 4).await;

    // The second send's echo comes first and takes the first row by text.
    r.event(new_message("C1", msg(&posted_ts(0), ME, "x")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(0)))
        .await;

    // The second send is answered, then the first really fails: its text stays.
    gates[1].add_permits(1);
    r.settle().await;
    gates[0].add_permits(1);
    let v = r
        .until(|v| v.messages.iter().any(|m| m.send_state == SendState::Failed))
        .await;
    assert_eq!(texts(&v.messages), ["one", "two", "x", "x"]);
    assert_eq!(v.messages[2].ts, posted_ts(0));
    assert_eq!(v.messages[2].send_state, SendState::Sent);
    assert_eq!(v.messages[3].send_state, SendState::Failed);
}

#[tokio::test(start_paused = true)]
async fn echo_after_failure_clears_failed_row() {
    let (f, gw) = fake();
    f.post_fail_texts.lock().unwrap().insert("lost".into());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "lost"));
    r.until(|v| v.messages.iter().any(|m| m.send_state == SendState::Failed))
        .await;

    // Slack took it after all: its echo replaces the failed row, nothing to retry.
    r.event(new_message("C1", msg(&posted_ts(5), ME, "lost")));
    r.until(|v| v.messages.iter().any(|m| m.ts == posted_ts(5)))
        .await;
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "lost"]);
    assert!(v.messages.iter().all(|m| m.send_state == SendState::Sent));
}

#[tokio::test(start_paused = true)]
async fn unknown_conversation_syncs_once_per_few_minutes() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    calls.lock().unwrap().clear();
    let syncs = || {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| *c == "counts")
            .count()
    };
    for ts in [C, D, E] {
        r.event(new_message("C9", msg(ts, "U1", "new dm")));
        r.settle().await;
    }
    assert_eq!(syncs(), 1);
    tokio::time::sleep(Duration::from_secs(301)).await;
    r.event(new_message("C9", msg("1700000600.000100", "U1", "later")));
    r.settle().await;
    assert_eq!(syncs(), 2);
}

#[tokio::test(start_paused = true)]
async fn own_reaction_removal_echo_counts_once() {
    let (f, gw) = fake();
    let mut a = msg(A, "U1", "one");
    // Slack lists only some of the users who reacted.
    a.reactions = vec![slack_api::Reaction {
        name: "+1".into(),
        count: 3,
        users: vec!["U1".into(), ME.into()],
    }];
    f.history.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages: vec![msg(B, "U2", "two"), a],
            has_more: false,
            next_cursor: None,
        },
    );
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: A.into(),
        name: "+1".into(),
    });
    r.until(|v| v.messages[0].reactions[0].count == 2).await;
    r.event(Event::ReactionRemoved {
        channel: "C1".into(),
        ts: A.into(),
        name: "+1".into(),
        user: ME.into(),
    });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages[0].reactions[0].count, 2);
    assert!(!v.messages[0].reactions[0].mine);
}

#[tokio::test(start_paused = true)]
async fn mark_unread_from_another_client_moves_cursor_back() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("C2", msg(D, "U1", "one")));
    r.event(new_message("C2", msg(E, "U1", "two")));
    r.until(|v| row(v, "C2").unread).await;
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: E.into(),
        unread_count: None,
        mention_count: None,
    });
    r.until(|v| !row(v, "C2").unread).await;
    // "Mark unread" on the phone: the cursor goes back, with counts.
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: D.into(),
        unread_count: Some(1),
        mention_count: Some(1),
    });
    let v = r.until(|v| row(v, "C2").unread).await;
    assert_eq!(row(&v, "C2").mentions, 1);
    // A later echo of the newer cursor still marks it read again.
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: E.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    r.until(|v| !row(v, "C2").unread).await;
}

#[tokio::test(start_paused = true)]
async fn rate_limited_catch_up_stays_connected_and_retries() {
    let (f, gw) = fake();
    let (calls, limits, counts_now) = (f.calls.clone(), f.counts_limits.clone(), f.counts.clone());
    let r = start(f, gw).await;
    let count = || {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| *c == "counts")
            .count()
    };
    // Limited once: still connected, the whole catch-up again after Retry-After.
    *limits.lock().unwrap() = vec![Duration::from_secs(30)];
    *counts_now.lock().unwrap() = counts(&[("C2", true, 4, E, B)]);
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    r.settle().await;
    assert_eq!(count(), 1);
    assert_eq!(r.core.view().status, Status::Ready);
    tokio::time::sleep(Duration::from_secs(29)).await;
    assert_eq!(count(), 1);
    let v = r.until(|v| row(v, "C2").mentions == 4).await;
    assert_eq!(count(), 2);
    assert_eq!(v.status, Status::Ready);
    // Limited twice: stays connected and gives up quietly.
    *limits.lock().unwrap() = vec![Duration::from_secs(30); 2];
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(count(), 2);
    let v = r.core.view();
    assert_eq!(v.status, Status::Ready);
    assert!(!v.connecting_banner);
    // A reconnect cancels a pending retry: its own catch-up is the only one.
    *limits.lock().unwrap() = vec![Duration::from_secs(30)];
    calls.lock().unwrap().clear();
    reconnect(&r).await;
    r.settle().await;
    reconnect(&r).await;
    tokio::time::sleep(Duration::from_secs(120)).await;
    assert_eq!(count(), 2);
    assert_eq!(r.core.view().status, Status::Ready);
}
