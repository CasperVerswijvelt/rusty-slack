//! "Reply in thread" on a message nobody replied to yet: the pane opens in every kind of
//! conversation, also when Slack fails or the conversation is not in the sidebar (Casper's beta:
//! the click did nothing).

use crate::sync_support::*;
use slack_api::ConversationKind as ApiKind;
use slack_core::*;
use slack_store::Store;

const FIRST: &str = "1700000100.000100";
const SECOND: &str = "1700000110.000100";

fn fake_with_group() -> Fake {
    let mut f = fake(AuthResult::Ok);
    let mut group = api_conv("G1", "mpdm-me--u1--u2-1", ApiKind::Mpim, None);
    group.members = vec!["U0".into(), "U1".into(), "U2".into()];
    f.boot.is_open.push("G1".into());
    f.boot.mpims.push(group);
    for id in ["C1", "D1", "G1"] {
        // Two messages of one author a few seconds apart: the second has no header.
        f.history.insert(
            id.into(),
            page(&[(FIRST, "U1", "one"), (SECOND, "U1", "two")], false),
        );
    }
    f
}

/// What Slack answers for a message without replies: the message alone, no `thread_ts`.
fn unreplied(f: &mut Fake) {
    f.threads
        .insert(SECOND.into(), vec![page(&[(SECOND, "U1", "two")], false)]);
}

#[test]
fn an_unreplied_grouped_message_opens_its_thread_in_every_conversation_kind() {
    let mut f = fake_with_group();
    unreplied(&mut f);
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    for id in ["C1", "D1", "G1"] {
        let v = open(&core, &rx, id, 2);
        assert!(!v.messages[1].show_header, "{id}: a grouped follow-up");
        core.send(Command::OpenThread {
            channel: id.into(),
            ts: v.messages[1].thread_root().into(),
        });
        let v = wait_for(&core, &rx, |v| {
            v.thread
                .as_ref()
                .is_some_and(|t| t.channel == id && t.root_ts == SECOND && t.rows.len() == 1)
        });
        assert_eq!(v.thread.as_ref().unwrap().rows[0].ts, SECOND, "{id}");
        core.send(Command::CloseThread);
        wait_for(&core, &rx, |v| v.thread.is_none());
    }
}

#[test]
fn a_failed_thread_fetch_still_opens_the_pane() {
    let mut f = fake_with_group();
    f.replies_error = Some("thread_not_found".into());
    let (core, rx) = start(Store::open_in_memory().unwrap(), f);
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    open(&core, &rx, "D1", 2);
    core.send(Command::OpenThread {
        channel: "D1".into(),
        ts: SECOND.into(),
    });
    // The pane shows, and the failure is said (not swallowed): in a toast, as a deleted thread
    // is nothing wrong with the workspace.
    let v = wait_for(&core, &rx, |v| v.thread.is_some() && v.toast.is_some());
    assert_eq!(v.status, Status::Ready);
    assert_eq!(v.thread.as_ref().unwrap().root_ts, SECOND);
}

#[test]
fn a_thread_in_a_conversation_the_sidebar_lacks_is_not_ignored() {
    let (core, rx) = start(Store::open_in_memory().unwrap(), fake_with_group());
    wait_for(&core, &rx, |v| v.status == Status::Ready);
    core.send(Command::OpenThread {
        channel: "DGONE".into(),
        ts: SECOND.into(),
    });
    // Nothing to open it in: the click says so instead of doing nothing.
    let v = wait_for(&core, &rx, |v| v.toast.is_some());
    assert!(v.thread.is_none());
}
