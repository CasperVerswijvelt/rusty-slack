//! A loaded clip whose message or file is deleted says so, shown or not.

use crate::realtime_support::*;
use slack_api::File;

/// A run with C1 open and the clip `F1` of message `ts` in C2, which is not, asked for. It has
/// no media cache, so the load ends as `Failed` and stays in its slot.
async fn loaded(ts: &str) -> Run {
    let (f, gw) = fake();
    let run = start(f, gw).await;
    run.open("C1", 2).await;
    load(&run, ts).await;
    run
}

fn clip_key(ts: &str) -> ClipKey {
    ClipKey {
        channel: "C2".into(),
        ts: ts.into(),
        file_id: "F1".into(),
    }
}

async fn load(run: &Run, ts: &str) {
    run.send(Command::LoadClip(clip_key(ts)));
    run.until(|v| state(v) == Some(ClipLoadState::Failed)).await;
}

fn state(v: &ViewState) -> Option<ClipLoadState> {
    v.clip_load.as_ref().map(|l| l.state.clone())
}

async fn gone(run: &Run, e: Event) {
    run.event(e);
    run.until(|v| state(v) == Some(ClipLoadState::Gone)).await;
}

fn deleted(channel: &str, ts: &str) -> Event {
    Event::MessageDeleted {
        channel: channel.into(),
        ts: ts.into(),
    }
}

fn changed(message: Message) -> Event {
    Event::MessageChanged {
        channel: "C2".into(),
        message,
    }
}

fn with_files(ids: &[&str]) -> Message {
    let file = |id: &&str| File {
        id: (*id).into(),
        ..File::default()
    };
    Message {
        files: Some(ids.iter().map(file).collect()),
        ..msg(A, "U1", "clip")
    }
}

#[tokio::test(start_paused = true)]
async fn a_delete_in_a_conversation_not_open_is_gone() {
    let r = loaded(A).await;
    gone(&r, deleted("C2", A)).await;
    // Asked again it loads as before, and a cancel clears it.
    load(&r, A).await;
    r.send(Command::CancelClip(clip_key(A)));
    r.until(|v| v.clip_load.is_none()).await;
}

#[tokio::test(start_paused = true)]
async fn a_deleted_thread_reply_is_gone() {
    let r = loaded(C).await;
    gone(&r, deleted("C2", C)).await;
}

#[tokio::test(start_paused = true)]
async fn a_deleted_file_is_gone() {
    let r = loaded(A).await;
    gone(
        &r,
        Event::FileDeleted {
            file_id: "F1".into(),
        },
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn an_edit_that_loses_the_file_is_gone() {
    let r = loaded(A).await;
    gone(&r, changed(with_files(&["F2"]))).await;
}

#[tokio::test(start_paused = true)]
async fn a_tombstone_is_gone_without_a_files_key() {
    let r = loaded(A).await;
    let tombstone = Message {
        subtype: Some("tombstone".into()),
        ..msg(A, "U1", "This message was deleted.")
    };
    gone(&r, changed(tombstone)).await;
}

#[tokio::test(start_paused = true)]
async fn what_leaves_the_clip_alone() {
    let r = loaded(A).await;
    r.event(deleted("C2", B));
    r.event(deleted("C1", A));
    r.event(changed(with_files(&["F1"])));
    // An unfurl or a reply count comes without a `files` key.
    r.event(changed(msg(A, "U1", "clip")));
    r.event(Event::FileDeleted {
        file_id: "F2".into(),
    });
    r.settle().await;
    assert_eq!(state(&r.core.view()), Some(ClipLoadState::Failed));
}
