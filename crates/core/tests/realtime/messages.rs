//! Live messages, echoes of own sends, edits, reactions, read marks and notifications.

use crate::realtime_support::*;

#[tokio::test(start_paused = true)]
async fn new_message_in_open_channel_appends_row() {
    let (f, gw) = fake();
    let teams = f.realtime_teams.clone();
    let r = start(f, gw).await;
    assert_eq!(*teams.lock().unwrap(), ["T1"]);
    r.open("C1", 2).await;
    r.event(new_message("C1", msg(C, "U1", "three")));
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(texts(&v.messages), ["one", "two", "three"]);
    assert_eq!(v.messages[2].author, "Peer U1");
    // A message for a conversation the sidebar does not hold is not shown anywhere.
    r.event(new_message("C9", msg(D, "U1", "elsewhere")));
    r.settle().await;
    assert_eq!(r.core.view().messages.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn live_message_waits_while_jump_has_newer() {
    let (mut f, gw) = fake();
    // Around B: A and B up to it, C after it with more to load.
    f.older.insert(
        ("C1".into(), B.into()),
        page(&[(A, "U1", "one"), (B, "U2", "two")], false),
    );
    f.older.insert(
        ("C1".into(), String::new()),
        page(&[(C, "U1", "three")], true),
    );
    let r = start(f, gw).await;
    r.send(Command::JumpToMessage {
        channel: "C1".into(),
        ts: B.into(),
        thread_ts: None,
    });
    let v = r
        .until(|v| v.selected.as_deref() == Some("C1") && v.messages.len() == 3)
        .await;
    assert!(v.has_newer);

    r.event(new_message("C1", msg(E, "U1", "live")));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(texts(&v.messages), ["one", "two", "three"]);
    assert!(v.has_newer);
}

#[tokio::test(start_paused = true)]
async fn new_message_elsewhere_marks_unread() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    assert!(!row(&r.core.view(), "C2").unread);
    r.event(new_message("C2", msg(C, "U1", "news")));
    let v = r.until(|v| row(v, "C2").unread).await;
    assert_eq!(
        row(&v, "C2").mentions,
        0,
        "a plain channel message is no mention"
    );
    assert_eq!(texts(&v.messages), ["one", "two"]);
    // Your own message elsewhere never marks unread.
    r.event(new_message("C1", msg(D, ME, "from my phone")));
    r.send(Command::OpenChannel("D1".into()));
    r.until(|v| v.selected.as_deref() == Some("D1")).await;
    r.event(new_message("C1", msg(E, ME, "again")));
    r.settle().await;
    assert!(!row(&r.core.view(), "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn dm_message_counts_as_mention() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("D1", msg(C, "U1", "ping")));
    r.event(new_message("G1", msg(C, "U2", "group ping")));
    r.event(new_message("G1", msg(D, "U1", "and again")));
    let v = r
        .until(|v| row(v, "D1").mentions == 1 && row(v, "G1").mentions == 2)
        .await;
    assert!(row(&v, "D1").unread && row(&v, "G1").unread);
    // Your own message in a DM never counts.
    r.event(new_message("D1", msg(D, ME, "pong")));
    r.settle().await;
    assert_eq!(row(&r.core.view(), "D1").mentions, 1);
}

#[tokio::test(start_paused = true)]
async fn channel_message_with_self_mention_counts_mention() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    let texts = [
        ("1700000301.000100", "hey <@U0> look"),
        ("1700000302.000100", "<@U0|me> labelled"),
        ("1700000303.000100", "<!channel> all"),
        ("1700000304.000100", "<!here> here"),
        ("1700000305.000100", "<!everyone|everyone> everyone"),
        // None of these count.
        ("1700000306.000100", "<@U01> someone else"),
        ("1700000307.000100", "plain text @U0 <!subteam^S1>"),
    ];
    for (ts, text) in texts {
        r.event(new_message("C2", msg(ts, "U1", text)));
    }
    r.settle().await;
    assert_eq!(row(&r.core.view(), "C2").mentions, 5);
    // Your own message never counts, mention or not.
    r.event(new_message(
        "C2",
        msg("1700000308.000100", ME, "<!here> me"),
    ));
    r.settle().await;
    assert_eq!(row(&r.core.view(), "C2").mentions, 5);
}

fn own_rows(v: &ViewState, text: &str) -> usize {
    texts(&v.messages).iter().filter(|t| *t == text).count()
}

#[tokio::test(start_paused = true)]
async fn own_echo_before_response_does_not_duplicate() {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.post_gate = Some(gate.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "hello"));
    let v = r.until(|v| v.messages.len() == 3).await;
    assert_eq!(v.messages[2].send_state, SendState::Pending);

    // The echo arrives while chat.postMessage has not answered.
    r.event(new_message("C1", msg(&posted_ts(0), ME, "hello")));
    let v = r
        .until(|v| v.messages.last().is_some_and(|m| m.ts == posted_ts(0)))
        .await;
    assert_eq!(own_rows(&v, "hello"), 1, "{:?}", texts(&v.messages));
    assert_eq!(v.messages.last().unwrap().send_state, SendState::Sent);

    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(own_rows(&v, "hello"), 1, "{:?}", texts(&v.messages));
    assert_eq!(v.messages.len(), 3);
    assert!(v.messages.iter().all(|m| m.send_state == SendState::Sent));
    assert_eq!(v.last_own_ts.as_deref(), Some(posted_ts(0).as_str()));
}

#[tokio::test(start_paused = true)]
async fn own_echo_after_response_does_not_duplicate() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(send_text("C1", "hello"));
    r.until(|v| {
        v.messages.len() == 3 && v.messages.iter().all(|m| m.send_state == SendState::Sent)
    })
    .await;
    r.event(new_message("C1", msg(&posted_ts(0), ME, "hello")));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages.len(), 3);
    assert_eq!(own_rows(&v, "hello"), 1);
    assert!(!row(&v, "C1").unread);
}

#[tokio::test(start_paused = true)]
async fn thread_reply_without_broadcast_does_not_mark_channel_unread() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("C2", reply(C, A, "U1", "in a thread <@U0>")));
    r.settle().await;
    let v = r.core.view();
    assert!(!row(&v, "C2").unread);
    assert_eq!(row(&v, "C2").mentions, 0);
    // A reply also sent to the channel does.
    let mut b = reply(D, A, "U1", "also here");
    b.subtype = Some("thread_broadcast".into());
    r.event(new_message("C2", b));
    r.until(|v| row(v, "C2").unread).await;
}

#[tokio::test(start_paused = true)]
async fn message_in_open_viewed_conversation_does_not_count_mention() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.open("D1", 1).await;
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    r.event(new_message("D1", msg(C, "U1", "while you watch")));
    let v = r.until(|v| v.messages.len() == 2).await;
    assert_eq!(row(&v, "D1").mentions, 0);
    assert!(!row(&v, "D1").unread);
    // Viewing the new latest marks it read after the delay (D9).
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(calls.lock().unwrap().contains(&format!("mark D1 {C}")));

    // Not at the latest: the user never viewed D, so E counts.
    r.event(new_message("D1", msg(D, "U1", "one")));
    r.until(|v| v.messages.len() == 3).await;
    r.event(new_message("D1", msg(E, "U1", "two")));
    let v = r.until(|v| v.messages.len() == 4).await;
    assert_eq!(row(&v, "D1").mentions, 1);
    assert!(row(&v, "D1").unread);
}

#[tokio::test(start_paused = true)]
async fn scrolled_away_message_counts_mention_and_no_auto_mark() {
    let (f, gw) = fake();
    let calls = f.calls.clone();
    let r = start(f, gw).await;
    r.open("D1", 1).await;
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    r.send(Command::ScrolledAway {
        channel: "D1".into(),
    });
    r.event(new_message("D1", msg(C, "U1", "while you read older")));
    let v = r.until(|v| v.messages.len() == 2).await;
    assert_eq!(row(&v, "D1").mentions, 1);
    assert!(row(&v, "D1").unread);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(!calls.lock().unwrap().iter().any(|c| c.starts_with("mark")));

    // Leaving the bottom within the viewing delay cancels the waiting mark (D9).
    r.send(Command::ViewedLatest {
        channel: "D1".into(),
    });
    r.settle().await;
    r.send(Command::ScrolledAway {
        channel: "D1".into(),
    });
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(!calls.lock().unwrap().iter().any(|c| c.starts_with("mark")));
    assert!(row(&r.core.view(), "D1").unread);
}

#[tokio::test(start_paused = true)]
async fn reconnect_refetch_keeps_older_pages_and_local_rows() {
    let (mut f, gw) = fake();
    f.history.lock().unwrap().insert(
        "C1".into(),
        page(&[(C, "U1", "three"), (D, "U2", "four")], true),
    );
    f.older.insert(
        ("C1".into(), C.into()),
        page(&[(A, "U1", "one"), (B, "U2", "two")], false),
    );
    f.post_fails = true;
    let history = f.history.clone();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::LoadOlder);
    r.until(|v| v.messages.len() == 4).await;
    r.send(send_text("C1", "unsent"));
    r.until(|v| v.messages.last().unwrap().send_state == SendState::Failed)
        .await;

    // Missed while offline: E. The latest page reaches the shown rows.
    history.lock().unwrap().insert(
        "C1".into(),
        page(
            &[(C, "U1", "three"), (D, "U2", "four"), (E, "U1", "five")],
            true,
        ),
    );
    r.gateway(GatewayEvent::Disconnected {
        retry_in: Duration::from_secs(1),
    });
    r.gateway(GatewayEvent::Connected);
    let v = r.until(|v| v.messages.len() == 6).await;
    assert_eq!(
        texts(&v.messages),
        ["one", "two", "three", "four", "five", "unsent"]
    );
    assert_eq!(v.messages[5].send_state, SendState::Failed);
    assert!(!v.has_older);
}

#[tokio::test(start_paused = true)]
async fn message_changed_updates_row() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let mut m = msg(A, "U1", "one, edited");
    m.edited = true;
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: m,
    });
    let v = r.until(|v| v.messages[0].edited).await;
    assert_eq!(texts(&v.messages), ["one, edited", "two"]);
}

/// An app message's `Approve` control goes with an edit: new blocks replace it, an empty list or
/// new text without blocks removes it, and a partial parent with the same text keeps it.
#[tokio::test(start_paused = true)]
async fn edit_replaces_or_removes_controls() {
    let actions = |label: &str| slack_api::Block::Actions {
        elements: vec![slack_api::Element::from_value(
            &serde_json::json!({"type": "button", "text": label}),
            None,
        )],
    };
    let labels = |v: &ViewState| -> Vec<String> {
        let blocks = v.messages[0].blocks.iter();
        blocks
            .flat_map(|b| match b {
                BlockRow::Actions(c) => c.iter().map(|c| c.control.label.clone()).collect(),
                _ => Vec::new(),
            })
            .collect()
    };
    let changed = |text: &str, blocks: Option<Vec<slack_api::Block>>, replies: u32| {
        let mut m = msg(A, "U1", text);
        m.blocks = blocks;
        m.reply_count = replies;
        Event::MessageChanged {
            channel: "C1".into(),
            message: m,
        }
    };
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.event(changed("Deploy?", Some(vec![actions("Approve")]), 1));
    let v = r.until(|v| v.messages[0].reply_count == 1).await;
    assert_eq!(labels(&v), ["Approve"]);

    // The same text without a `blocks` key, as `message_replied` sends a parent.
    r.event(changed("Deploy?", None, 2));
    let v = r.until(|v| v.messages[0].reply_count == 2).await;
    assert_eq!(labels(&v), ["Approve"]);

    r.event(changed("Deploying", Some(vec![actions("Cancel")]), 3));
    let v = r.until(|v| v.messages[0].reply_count == 3).await;
    assert_eq!(labels(&v), ["Cancel"]);

    r.event(changed("Approved by ann", None, 4));
    let v = r.until(|v| v.messages[0].reply_count == 4).await;
    assert!(v.messages[0].blocks.is_empty());

    r.event(changed("Again?", Some(vec![actions("Approve")]), 5));
    let v = r.until(|v| v.messages[0].reply_count == 5).await;
    assert_eq!(labels(&v), ["Approve"]);
    r.event(changed("Again?", Some(Vec::new()), 6));
    let v = r.until(|v| v.messages[0].reply_count == 6).await;
    assert!(v.messages[0].blocks.is_empty());
}

/// A store-backed core with message `A` in C1 holding one file `F1`.
async fn with_file(tag: &str) -> (Run, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "rusty-slack-rt-{tag}-{}.sqlite",
        std::process::id()
    ));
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
    let mut parent = msg(A, "U1", "one");
    parent.files = Some(vec![slack_api::File {
        id: "F1".into(),
        name: Some("spec.pdf".into()),
        mimetype: Some("application/pdf".into()),
        ..slack_api::File::default()
    }]);
    f.history.lock().unwrap().insert(
        "C1".into(),
        HistoryPage {
            messages: vec![msg(B, "U2", "two"), parent],
            has_more: false,
            next_cursor: None,
        },
    );
    let r = start_on(store, f, gw).await;
    let v = r.open("C1", 2).await;
    assert_eq!(v.messages[0].files.len(), 1);
    (r, path)
}

/// `message_replied` carries a partial parent without its files.
#[tokio::test(start_paused = true)]
async fn message_replied_keeps_files() {
    let (r, path) = with_file("files").await;
    let mut replied = msg(A, "U1", "one");
    replied.thread_ts = Some(A.into());
    replied.reply_count = 2;
    replied.latest_reply = Some(C.into());
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: replied,
    });
    let v = r.until(|v| v.messages[0].reply_count == 2).await;
    assert_eq!(v.messages[0].files.len(), 1);
    r.settle().await;
    let check = Store::open(&path).unwrap();
    assert_eq!(check.latest_messages("C1", 10).unwrap()[0].files.len(), 1);
    drop(r);
    let _ = std::fs::remove_file(&path);
}

/// An edit names the bot's team and workflow step, which a press sends; one without them keeps
/// the known ones.
#[tokio::test(start_paused = true)]
async fn an_edit_updates_and_keeps_the_bots_team() {
    let (r, path) = with_file("bot-team").await;
    for (text, team, step, want) in [
        ("two", Some("T1"), Some("Fx1"), ("T1", "Fx1")),
        ("three", None, None, ("T1", "Fx1")),
        ("four", Some("T2"), None, ("T2", "Fx1")),
    ] {
        let mut m = msg(A, "U1", text);
        m.bot_id = Some("B1".into());
        m.bot_team_id = team.map(Into::into);
        m.function_execution_id = step.map(Into::into);
        r.event(Event::MessageChanged {
            channel: "C1".into(),
            message: m,
        });
        r.settle().await;
        let stored = Store::open(&path).unwrap().latest_messages("C1", 10);
        let stored = stored.unwrap().remove(0);
        let bot = stored.bot.unwrap();
        let known = (bot.team_id.as_deref(), bot.function_execution_id.as_deref());
        assert_eq!(
            (stored.text.as_str(), known),
            (text, (Some(want.0), Some(want.1)))
        );
    }
    drop(r);
    let _ = std::fs::remove_file(&path);
}

/// Deleting the only file sends `files: [tombstone]`, which parses as an empty list.
#[tokio::test(start_paused = true)]
async fn deleted_only_file_clears_files() {
    let (r, path) = with_file("files-del").await;
    let mut changed = msg(A, "U1", "one");
    changed.edited = true;
    changed.files = Some(Vec::new());
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message: changed,
    });
    let v = r.until(|v| v.messages[0].edited).await;
    assert!(v.messages[0].files.is_empty());
    r.settle().await;
    let check = Store::open(&path).unwrap();
    assert!(check.latest_messages("C1", 10).unwrap()[0].files.is_empty());
    drop(r);
    let _ = std::fs::remove_file(&path);
}

#[tokio::test(start_paused = true)]
async fn message_deleted_removes_row() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: A.into(),
    });
    let v = r.until(|v| v.messages.len() == 1).await;
    assert_eq!(texts(&v.messages), ["two"]);
}

#[tokio::test(start_paused = true)]
async fn reaction_events_update_counts_and_mine() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    let react = |user: &str, add: bool| {
        let (channel, ts, name, user) = ("C1".into(), A.into(), "+1".into(), user.into());
        if add {
            Event::ReactionAdded {
                channel,
                ts,
                name,
                user,
            }
        } else {
            Event::ReactionRemoved {
                channel,
                ts,
                name,
                user,
            }
        }
    };
    r.event(react("U1", true));
    let v = r.until(|v| !v.messages[0].reactions.is_empty()).await;
    assert_eq!(v.messages[0].reactions[0].count, 1);
    assert!(!v.messages[0].reactions[0].mine);

    r.event(react(ME, true));
    let v = r.until(|v| v.messages[0].reactions[0].count == 2).await;
    assert!(v.messages[0].reactions[0].mine);
    // The same event twice counts once.
    r.event(react(ME, true));
    r.settle().await;
    assert_eq!(r.core.view().messages[0].reactions[0].count, 2);

    r.event(react(ME, false));
    let v = r.until(|v| v.messages[0].reactions[0].count == 1).await;
    assert!(!v.messages[0].reactions[0].mine);
    r.event(react("U1", false));
    r.until(|v| v.messages[0].reactions.is_empty()).await;

    // Your own toggle and its echo count once.
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: A.into(),
        name: "eyes".into(),
    });
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: A.into(),
        name: "eyes".into(),
        user: ME.into(),
    });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages[0].reactions.len(), 1);
    assert_eq!(v.messages[0].reactions[0].count, 1);
    assert!(v.messages[0].reactions[0].mine);
}

#[tokio::test(start_paused = true)]
async fn an_alias_reaction_and_its_echo_are_one_pill() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.send(Command::ToggleReaction {
        channel: "C1".into(),
        ts: A.into(),
        name: "thumbsup".into(),
    });
    r.until(|v| !v.messages[0].reactions.is_empty()).await;
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: A.into(),
        name: "+1".into(),
        user: ME.into(),
    });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.messages[0].reactions.len(), 1);
    assert_eq!(v.messages[0].reactions[0].emoji.name, "+1");
    assert_eq!(v.messages[0].reactions[0].count, 1);
}

#[tokio::test(start_paused = true)]
async fn an_unknown_reactor_is_named_when_asked() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: A.into(),
        name: "eyes".into(),
        user: "U77".into(),
    });
    let v = r.until(|v| !v.messages[0].reactions.is_empty()).await;
    assert!(v.messages[0].reactions[0].unnamed);
    r.send(Command::NameReactors {
        channel: "C1".into(),
        ts: A.into(),
        name: "eyes".into(),
    });
    let v = r.until(|v| !v.messages[0].reactions[0].unnamed).await;
    let tip = &v.messages[0].reactions[0].who;
    assert_eq!(tip, "Peer U77");
}

#[tokio::test(start_paused = true)]
async fn a_second_hover_does_not_ask_again_while_in_flight() {
    let (f, gw) = fake();
    let (gate, calls) = (f.user_gate.clone(), f.user_calls.clone());
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    r.event(Event::ReactionAdded {
        channel: "C1".into(),
        ts: A.into(),
        name: "eyes".into(),
        user: "U77".into(),
    });
    r.until(|v| !v.messages[0].reactions.is_empty()).await;
    hold(&gate);
    for _ in 0..2 {
        r.send(Command::NameReactors {
            channel: "C1".into(),
            ts: A.into(),
            name: "eyes".into(),
        });
        r.settle().await;
    }
    let asked = calls.lock().unwrap().iter().filter(|u| *u == "U77").count();
    assert_eq!(asked, 1);
    release(&gate);
    r.until(|v| !v.messages[0].reactions[0].unnamed).await;
}

#[tokio::test(start_paused = true)]
async fn marked_event_clears_unread_from_another_client() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("D1", msg(C, "U1", "ping")));
    r.until(|v| row(v, "D1").mentions == 1).await;
    r.event(Event::Marked {
        channel: "D1".into(),
        ts: C.into(),
        unread_count: Some(0),
        mention_count: Some(0),
    });
    let v = r.until(|v| !row(v, "D1").unread).await;
    assert_eq!(row(&v, "D1").mentions, 0);

    // Without counts: unread while the latest is newer than the cursor.
    r.event(new_message("C2", msg(D, "U1", "<!here> two")));
    r.event(new_message("C2", msg(E, "U1", "three")));
    r.until(|v| row(v, "C2").mentions == 1).await;
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: D.into(),
        unread_count: None,
        mention_count: None,
    });
    r.settle().await;
    assert!(row(&r.core.view(), "C2").unread);
    r.event(Event::Marked {
        channel: "C2".into(),
        ts: E.into(),
        unread_count: None,
        mention_count: None,
    });
    let v = r.until(|v| !row(v, "C2").unread).await;
    assert_eq!(row(&v, "C2").mentions, 0);
}

#[tokio::test(start_paused = true)]
async fn joined_adds_conversation_left_removes_it() {
    let (f, gw) = fake();
    f.history
        .lock()
        .unwrap()
        .insert("C3".into(), page(&[(A, "U1", "welcome")], false));
    let r = start(f, gw).await;
    r.event(Event::Joined {
        conversation: api_conv("C3", "design", ApiKind::Channel, None),
    });
    let v = r.until(|v| has_row(v, "C3")).await;
    assert_eq!(row(&v, "C3").name, "design");

    r.open("C3", 1).await;
    r.send(Command::OpenThread {
        channel: "C3".into(),
        ts: A.into(),
    });
    r.until(|v| v.thread.is_some()).await;
    r.event(Event::Left {
        channel: "C3".into(),
    });
    let v = r.until(|v| !has_row(v, "C3")).await;
    assert_eq!(v.selected, None);
    assert!(v.messages.is_empty());
    assert!(v.thread.is_none());
    assert_eq!(v.channel_title, "");

    // Left elsewhere keeps the open conversation.
    r.open("C1", 2).await;
    r.event(Event::Left {
        channel: "C2".into(),
    });
    let v = r.until(|v| !has_row(v, "C2")).await;
    assert_eq!(v.selected.as_deref(), Some("C1"));
}

#[tokio::test(start_paused = true)]
async fn notifications_queue_drains_once() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert!(r.core.take_notifications().is_empty());
    r.event(new_message("D1", msg(C, "U1", "ping")));
    // Your own message, and a channel message without a mention, notify nobody.
    r.event(new_message("D1", msg(D, ME, "pong")));
    r.event(new_message("C2", msg(D, "U1", "news")));
    r.event(new_message("C2", msg(E, "U1", "<@U0> look")));
    r.settle().await;
    let got = r.core.take_notifications();
    let titles: Vec<_> = got
        .iter()
        .map(|n| (n.title.as_str(), n.body.as_str()))
        .collect();
    assert_eq!(
        titles,
        [("Peer U1", "Peer U1: ping"), ("#news", "Peer U1: @me look")]
    );
    assert!(r.core.take_notifications().is_empty());
    // The open conversation notifies only once the window lost focus.
    r.open("D1", 1).await;
    r.event(new_message("D1", msg("1700000401.000100", "U1", "open")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
    r.send(Command::WindowFocus(false));
    r.event(new_message("D1", msg("1700000402.000100", "U1", "away")));
    r.settle().await;
    assert_eq!(r.core.take_notifications().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn notification_carries_team_id() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(r.core.view().team_id, "T1");
    r.event(new_message("D1", msg(C, "U1", "ping")));
    r.settle().await;
    let got = r.core.take_notifications();
    let teams: Vec<_> = got.iter().map(|n| n.team_id.as_str()).collect();
    assert_eq!(teams, ["T1"]);
}

#[tokio::test(start_paused = true)]
async fn first_dm_from_new_person_notifies() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert!(r.core.take_notifications().is_empty());
    let mut m = msg(C, "U9", "hello there");
    m.username = Some("Newbie".into());
    r.event(new_message("D9", m));
    // A channel the sidebar lacks notifies only on a mention.
    r.event(new_message("C9", msg(D, "U1", "plain")));
    r.event(new_message("C9", msg(E, "U1", "<@U0> hi")));
    r.settle().await;
    let got = r.core.take_notifications();
    let got: Vec<_> = got
        .iter()
        .map(|n| (n.title.as_str(), n.channel.as_str()))
        .collect();
    assert_eq!(got, [("Newbie", "D9"), ("#C9", "C9")]);
}

#[tokio::test(start_paused = true)]
async fn duplicate_message_notifies_once() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.event(new_message("D1", msg(C, "U1", "ping")));
    // The same message again, as after a reconnect.
    r.event(new_message("D1", msg(C, "U1", "ping")));
    r.event(new_message("D1", msg(D, "U1", "next")));
    r.settle().await;
    assert_eq!(r.core.take_notifications().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn notify_redelivered_seen_message_no() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.open("D1", 1).await;
    // Seen in the focused open conversation: no notification.
    r.event(new_message("D1", msg("1700000401.000100", "U1", "open")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
    // Delivered again after the focus is lost (as after a reconnect): still none.
    r.send(Command::WindowFocus(false));
    r.event(new_message("D1", msg("1700000401.000100", "U1", "open")));
    r.settle().await;
    assert!(r.core.take_notifications().is_empty());
}
