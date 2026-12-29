//! The "Drafts & sent" view: the Drafts tab, its sidebar count and history.

use crate::sync_support::*;
use slack_core::*;
use slack_store::Store;

const DRAFTS: ViewKind = ViewKind::Drafts(DraftsTab::Drafts);
const SENT: ViewKind = ViewKind::Drafts(DraftsTab::Sent);

fn save(key: &str, text: &str) -> Command {
    Command::SaveDraft {
        key: key.into(),
        text: text.into(),
    }
}

fn rows(v: &ViewState) -> &[DraftRow] {
    v.view.as_ref().map_or(&[], |d| d.drafts())
}

fn keys(v: &ViewState) -> Vec<&str> {
    rows(v).iter().map(|r| r.key.as_str()).collect()
}

fn count(v: &ViewState) -> usize {
    let item = v.top_items.iter().find(|t| t.title == "Drafts & sent");
    item.expect("always listed").plain
}

#[test]
fn drafts_are_newest_first_and_an_edit_moves_up() {
    let store = cached_store();
    store.save_draft("C1", "old", 1_000).unwrap();
    store.save_draft("C2", "newer", 2_000).unwrap();
    store.save_draft("D1", "tie b", 500).unwrap();
    store.save_draft("C9", "tie a", 500).unwrap();
    store.save_draft("new-message", "stray", 9_000).unwrap();
    let (core, rx) = ready_on(store, writes_fake(), "C1", 2);
    core.send(Command::OpenView(DRAFTS));
    let v = wait_for(&core, &rx, |v| rows(v).len() == 4);
    assert_eq!(keys(&v), ["C2", "C1", "C9", "D1"]);
    assert_eq!(count(&v), 4);
    core.send(save("C9", "tie a, edited"));
    let v = wait_for(&core, &rx, |v| keys(v).first() == Some(&"C9"));
    assert_eq!(rows(&v)[0].text, "tie a, edited");
}

#[test]
fn drafts_are_titled_by_destination() {
    let store = cached_store();
    let thread = composer_key("C1", Some(HELLO));
    store.save_draft("C1", "in the channel", 4_000).unwrap();
    let mention = Doc::from_mrkdwn("to <@U2>\nsecond line").to_draft();
    store.save_draft("D1", &mention, 3_000).unwrap();
    store.save_draft(&thread, "/shrug reply", 2_000).unwrap();
    store.save_draft("C9", "nowhere", 1_000).unwrap();
    let (core, rx) = ready_on(store, writes_fake(), "C1", 2);
    core.send(Command::OpenView(DRAFTS));
    let v = wait_for(&core, &rx, |v| {
        rows(v).len() == 4 && rows(v)[0].title == "#general" && rows(v)[1].title == "Peer U1"
    });
    let got: Vec<_> = rows(&v)
        .iter()
        .map(|r| {
            (
                r.title.as_str(),
                r.channel.as_deref(),
                r.thread_ts.as_deref(),
                r.can_send,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("#general", Some("C1"), None, true),
            ("Peer U1", Some("D1"), None, true),
            ("Thread in #general", Some("C1"), Some(HELLO), true),
            ("Unknown conversation", None, None, false),
        ]
    );
    wait_for(&core, &rx, |v| {
        rows(v)
            .get(1)
            .is_some_and(|r| r.text == "to @Peer U2 second line")
    });
}

#[test]
fn a_blank_save_during_the_debounce_stays_gone() {
    let (_tmp, store, path) = file_store();
    store.save_draft("C2", "keeps", 1_000).unwrap();
    let (core, rx) = start(store, fake(AuthResult::Ok));
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenView(DRAFTS));
    core.send(save("C1", "typed"));
    wait_for(&core, &rx, |v| rows(v).len() == 2);
    core.send(save("C1", "  "));
    let v = wait_for(&core, &rx, |v| rows(v).len() == 1);
    assert_eq!(count(&v), 1);
    core.flush_drafts();
    drop(core);
    let (core, _rx) = start(Store::open(&path).unwrap(), fake(AuthResult::Ok));
    let view = core.view();
    assert_eq!(view.drafts.keys().collect::<Vec<_>>(), ["C2"]);
}

#[test]
fn a_recording_merges_with_a_draft_and_makes_its_own_row() {
    let store = cached_store();
    store.save_draft("C1", "with sound", 1_000).unwrap();
    let (core, rx) = ready_on(store, writes_fake(), "C1", 2);
    core.send(Command::OpenView(DRAFTS));
    wait_for(&core, &rx, |v| rows(v).len() == 1);
    // Ids start with the time they were recorded at, in milliseconds.
    let recording = |key: &str, id: &str| UnsentRecording {
        key: key.into(),
        id: id.into(),
        seconds: 12,
        label: "Voice clip, 0:12".into(),
        busy: false,
    };
    let list = vec![
        recording("C1", "0000000009000-1-000000"),
        recording("D1", "0000000005000-1-000001"),
        recording("new-message", "0000000007000-1-000002"),
    ];
    core.send(Command::Drafts(DraftsCommand::Recordings(list)));
    let v = wait_for(&core, &rx, |v| rows(v).len() == 2);
    // The recording alone is newer than the text's edit.
    assert_eq!(keys(&v), ["D1", "C1"]);
    assert_eq!(count(&v), 2);
    assert_eq!(rows(&v)[0].text, "");
    assert_eq!(rows(&v)[1].text, "with sound");
    assert_eq!(rows(&v)[1].recording.as_ref().unwrap().seconds, 12);
    core.send(Command::Drafts(DraftsCommand::Recordings(vec![])));
    let v = wait_for(&core, &rx, |v| rows(v).len() == 1);
    assert_eq!((count(&v), rows(&v)[0].recording.is_none()), (1, true));
}

#[test]
fn the_demo_has_its_drafts_and_lists_what_you_sent() {
    let (core, rx) = start_demo();
    core.send(Command::OpenView(DRAFTS));
    // Four in their boxes and two saved.
    let v = wait_for(&core, &rx, |v| rows(v).len() == 6);
    let threads = rows(&v).iter().filter(|r| r.thread_ts.is_some()).count();
    let saved = rows(&v).iter().filter(|r| r.saved.is_some()).count();
    assert_eq!((threads, saved, count(&v)), (1, 2, 6));
    assert!(rows(&v).iter().all(|r| r.can_send));
    core.send(Command::OpenView(SENT));
    let v = wait_for(&core, &rx, |v| {
        let sent = v.view.as_ref().and_then(|d| d.sent());
        sent.is_some_and(|s| !s.rows.is_empty())
    });
    let sent = v.view.as_ref().and_then(|d| d.sent()).unwrap();
    assert!(sent.rows.iter().all(|r| r.author == "You"));
}

#[test]
fn the_tabs_are_one_step_of_history_and_the_row_keeps_the_last() {
    let (core, rx) = ready_on(cached_store(), writes_fake(), "C1", 2);
    let top = |v: &ViewState| {
        let mut items = v.top_items.iter();
        items.find(|t| t.title == "Drafts & sent").unwrap().kind
    };
    let shown = |v: &ViewState| v.view.as_ref().map(|d| d.kind);
    assert_eq!(top(&core.view()), DRAFTS);
    core.send(Command::OpenView(DRAFTS));
    core.send(Command::OpenView(SENT));
    let v = wait_for(&core, &rx, |v| shown(v) == Some(SENT));
    assert_eq!(top(&v), SENT);
    core.send(Command::Back);
    let v = wait_for(&core, &rx, |v| shown(v).is_none());
    assert_eq!(v.selected.as_deref(), Some("C1"));
    core.send(Command::Forward);
    wait_for(&core, &rx, |v| shown(v) == Some(SENT));
}

#[test]
fn a_submitted_draft_leaves_until_it_is_edited() {
    let (_tmp, store, path) = file_store();
    store.save_draft("C1", "going out", 1_000).unwrap();
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenView(DRAFTS));
    wait_for(&core, &rx, |v| rows(v).len() == 1 && count(v) == 1);
    core.send(send("C1", "going out"));
    // The post fails: the message is listed as not sent and its draft is gone.
    wait_for(&core, &rx, |v| {
        rows(v).len() == 1 && rows(v)[0].failed.is_some() && count(v) == 1
    });
    settle(&core, &rx);
    core.send(Command::OpenView(DRAFTS));
    let v = wait_for(&core, &rx, |v| v.view.is_some());
    assert_eq!((rows(&v).len(), v.drafts.len()), (1, 0));
    assert_eq!(Store::open(&path).unwrap().drafts_timed().unwrap(), []);
    // The same text, as its composer saves it when it comes back.
    core.send(save("C1", "going out"));
    wait_for(&core, &rx, |v| rows(v).len() == 2 && count(v) == 2);
    core.flush_drafts();
}

#[test]
fn a_failed_message_is_listed_as_not_sent_after_a_restart() {
    let (_tmp, store, path) = file_store();
    let thread = composer_key("C1", Some(HELLO));
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::Send {
        channel: "C1".into(),
        thread_ts: Some(HELLO.into()),
        text: "the reply".into(),
        broadcast: false,
    });
    core.send(save(&thread, "typed since"));
    core.send(send("D1", "a < b"));
    wait_for(&core, &rx, |v| count(v) == 3);
    core.flush_drafts();
    drop(core);
    // The places are not open.
    let (core, rx) = ready_on(Store::open(&path).unwrap(), writes_fake(), "C2", 0);
    core.send(Command::OpenView(DRAFTS));
    let v = wait_for(&core, &rx, |v| rows(v).len() == 3);
    assert_eq!(count(&v), 3);
    let row = |text: &str| rows(&v).iter().find(|r| r.text == text).unwrap();
    let (reply, dm) = (row("the reply"), row("a < b"));
    assert!(reply.failed.is_some() && dm.failed.is_some());
    assert_eq!(row("typed since").failed, None);
    assert_eq!(reply.title, "Thread in #general");
    let place = (reply.channel.as_deref(), reply.thread_ts.as_deref());
    assert_eq!(place, (Some("C1"), Some(HELLO)));
    assert_eq!(dm.channel.as_deref(), Some("D1"));
    let pencil = |id: &str| {
        let mut all = v.sections.iter().flat_map(|s| &s.rows);
        all.find(|r| r.id == id).unwrap().has_draft
    };
    assert_eq!((pencil("D1"), pencil("C1")), (true, false));
    // Sent from its place, it leaves the list.
    core.send(Command::RetrySend {
        local_id: dm.failed.unwrap(),
    });
    wait_for(&core, &rx, |v| rows(v).len() == 2 && count(v) == 2);
}

#[test]
fn discarding_the_failed_message_drops_its_unedited_draft() {
    let (_tmp, store, path) = file_store();
    store.save_draft("C1", "going out", 1_000).unwrap();
    let f = writes_fake();
    f.write_errors.lock().unwrap().insert("post");
    let (core, rx) = start(store, f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenChannel("C1".into()));
    core.send(send("C1", "going out"));
    let failed = |m: &MessageRow| m.send_state == SendState::Failed;
    let v = wait_for(&core, &rx, |v| v.messages.iter().any(|m| failed(m)));
    let local_id = v.messages.iter().find(|m| failed(m)).unwrap().local_id;
    core.send(Command::DiscardFailed {
        local_id: local_id.unwrap(),
    });
    wait_for(&core, &rx, |v| v.drafts.is_empty());
    assert!(
        Store::open(&path)
            .unwrap()
            .drafts_timed()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_failed_load_names_its_conversation() {
    let mut f = writes_fake();
    f.history_errors.insert("C1".into(), "boom".into());
    let (core, rx) = start(cached_store(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenChannel("C1".into()));
    let failed = |v: &ViewState| v.failed_load.clone().filter(|f| f.0 == "C1");
    let first = failed(&wait_for(&core, &rx, |v| failed(v).is_some()))
        .unwrap()
        .1;
    core.send(Command::OpenChannel("C2".into()));
    core.send(Command::OpenChannel("C1".into()));
    wait_for(&core, &rx, |v| failed(v).is_some_and(|f| f.1 > first));
}
