use super::*;
use crate::demo::DemoSource;
use crate::sync::serve::serve;
use crate::{Command, DemoWorkspace, Prefs};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

type Demo = (Core, Arc<Ctx<DemoSource>>, UnboundedReceiver<Command>);

fn demo() -> Demo {
    let main = DemoWorkspace::Main;
    let (tz, prefs) = (chrono_tz::UTC, Prefs::default());
    Core::demo(false, main, tz, None.into(), prefs, || {})
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..100 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("never: {what}");
}

/// Drafts and unsent messages a full disk refused count; a choice does not, and nothing does
/// once there is room.
#[tokio::test(start_paused = true)]
async fn typed_text_a_full_disk_refuses_is_counted() {
    let (core, ctx, rx) = demo();
    tokio::spawn(serve(ctx.clone(), rx));
    let synced = ctx.clone();
    until("synced", move || synced.sync_ok.load(Ordering::SeqCst)).await;
    let open = core.view().selected.clone().unwrap();
    assert!(!core.text_at_risk());
    assert_eq!(count(&ctx), 0);

    let big = "words ".repeat(20_000);
    ctx.store.lock().unwrap().limit_pages(1);
    let _ = ctx.store.lock().unwrap().set_pref("choice", &big);
    core.send(Command::MarkAllRead);
    assert_eq!(count(&ctx), 0, "choices and read marks are not typed text");

    core.send(Command::SaveDraft {
        key: open.clone(),
        text: big.clone(),
    });
    assert!(core.text_at_risk());
    let unsaved = ctx.clone();
    until("the draft was tried", move || {
        crate::drafts::failed(&unsaved)
    })
    .await;
    assert_eq!(count(&ctx), 1);
    let id = {
        let mut m = ctx.model.lock().unwrap();
        m.add_local(open.clone(), None, big, false, "1.0".into(), None, None)
    };
    crate::outbox::keep(&ctx, id, None.into());
    assert_eq!(count(&ctx), 2, "an unsent message too");

    ctx.store.lock().unwrap().limit_pages(1_000_000);
    crate::sync::disk::write_again(&ctx);
    assert_eq!(count(&ctx), 0);
}

/// A message posted while its row does not fit on disk leaves no text unwritten.
#[tokio::test(start_paused = true)]
async fn a_posted_message_is_not_unwritten_text() {
    let (core, ctx, rx) = demo();
    tokio::spawn(serve(ctx.clone(), rx));
    let synced = ctx.clone();
    until("synced", move || synced.sync_ok.load(Ordering::SeqCst)).await;
    let open = core.view().selected.clone().unwrap();
    let big = "words ".repeat(20_000);
    ctx.store.lock().unwrap().limit_pages(1);
    core.send(Command::SaveDraft {
        key: open.clone(),
        text: big.clone(),
    });
    core.send(Command::Send {
        channel: open,
        thread_ts: None,
        text: big,
        broadcast: false,
    });
    let posted = ctx.clone();
    until("posted", move || {
        let m = posted.model.lock().unwrap();
        !m.recent_posts.is_empty() && m.local.is_empty()
    })
    .await;
    assert_eq!(count(&ctx), 0);
}

/// An unsent message whose draft still waits is one text, not two.
#[tokio::test(start_paused = true)]
async fn an_unsent_message_and_its_held_draft_count_once() {
    let (core, ctx, rx) = demo();
    tokio::spawn(serve(ctx.clone(), rx));
    let synced = ctx.clone();
    until("synced", move || synced.sync_ok.load(Ordering::SeqCst)).await;
    let open = core.view().selected.clone().unwrap();
    let big = "words ".repeat(20_000);
    ctx.store.lock().unwrap().limit_pages(1);
    core.send(Command::SaveDraft {
        key: open.clone(),
        text: big.clone(),
    });
    let unsaved = ctx.clone();
    until("the draft was tried", move || {
        crate::drafts::failed(&unsaved)
    })
    .await;
    let generation = crate::drafts::submit(&ctx, &open);
    let id = {
        let mut m = ctx.model.lock().unwrap();
        let ts = "1.0".into();
        m.add_local(open, None, big, false, ts, Some(generation), None)
    };
    crate::outbox::keep(&ctx, id, Some(generation).into());
    assert!(crate::outbox::unkept(&ctx));
    assert_eq!(count(&ctx), 1);
}

/// A core thread that does not answer holds no quit by itself.
#[test]
fn a_slow_core_thread_counts_nothing() {
    let (core, _ctx, _rx) = demo();
    core.send(Command::SaveDraft {
        key: "C1".into(),
        text: "typed".into(),
    });
    assert!(core.text_at_risk());
    assert_eq!(core.flush_for_quit(), 0);
}

/// A direct write that worked confirms nothing: the messages only the core holds are not in it.
#[test]
fn a_retry_the_core_does_not_answer_confirms_nothing() {
    let (core, _ctx, _rx) = demo();
    core.set_quit_wait(Duration::ZERO);
    assert_eq!(core.flush_for_retry(), None);
}

#[test]
fn the_question_says_how_many_and_why() {
    let (title, one, again) = quit_question(1, 0);
    assert_eq!(title, "Some text isn't saved");
    let why = "the disk is full or can't be written.";
    assert_eq!(one, format!("1 text you typed isn't saved yet: {why}"));
    assert_eq!(again, None);
    let (_, two, again) = quit_question(2, 1);
    assert_eq!(two, format!("2 texts you typed aren't saved yet: {why}"));
    assert_eq!(again.unwrap(), "Tried again: it still can't be saved.");
    let (.., third) = quit_question(2, 3);
    assert_eq!(third.unwrap(), "Tried 3 times: it still can't be saved.");
}
