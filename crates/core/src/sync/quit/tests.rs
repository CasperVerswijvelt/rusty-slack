use super::*;
use crate::compose::Outgoing;
use crate::demo::DemoSource;
use crate::drafts::Unsaved;
use crate::sync::disk::started_in_file;
use crate::sync::serve::serve;
use crate::uploads::{PendingFile, SendJob, Source};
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

/// A core whose cache file has the draft `text` of C1, typed in this run, and takes no write.
async fn draft_then_full(
    text: &str,
) -> (
    tempfile::TempDir,
    std::path::PathBuf,
    Core,
    Arc<Ctx<DemoSource>>,
) {
    let (tmp, path, core, ctx) = started_in_file().await;
    type_draft(&core, &ctx, text).await;
    ctx.store.lock().unwrap().read_only(true);
    (tmp, path, core, ctx)
}

async fn type_draft(core: &Core, ctx: &Ctx<DemoSource>, text: &str) {
    core.send(Command::SaveDraft {
        key: "C1".into(),
        text: text.into(),
    });
    until("the draft is stored", || {
        draft(&ctx.store.lock().unwrap(), "C1").as_deref() == Some(text)
    })
    .await;
}

/// A Send from C1 as the core takes it, which no post follows.
fn send_unposted(ctx: &Ctx<DemoSource>, text: &str) {
    let generation = crate::drafts::submit(ctx, "C1");
    let id = {
        let mut m = ctx.model.lock().unwrap();
        let (wire, ts) = (format!("wire of {text}"), "1.0".into());
        let id = m.add_local("C1".into(), None, wire, false, ts, Some(generation), None);
        m.local_mut(id).unwrap().out = Some(Outgoing::Text(text.into()));
        id
    };
    crate::outbox::keep(ctx, id, Some(generation).into());
}

/// [`send_unposted`] with a file that waits in C1.
fn send_with_file(ctx: &Ctx<DemoSource>, text: &str) {
    let draft = Some(ctx.drafts.lock().unwrap().generation("C1"));
    let mut m = ctx.model.lock().unwrap();
    m.uploads.composers.get_mut("C1").unwrap().send = Some(SendJob {
        channel: "C1".into(),
        thread_ts: None,
        broadcast: false,
        out: Outgoing::Text(text.into()),
        draft,
        stored: None,
        unkept: false,
        completing: false,
        posting: Vec::new(),
        recording: None,
    });
    drop(m);
    crate::outbox::keep_files(ctx, "C1", false);
}

/// What a quit counts, after its flush.
fn at_quit(ctx: &Ctx<DemoSource>) -> usize {
    crate::sync::disk::flush(ctx);
    count(ctx)
}

/// The outbox refused a message whose draft was written before: the next start has the text,
/// and the files it was to go with.
#[tokio::test(start_paused = true)]
async fn an_unsent_message_whose_draft_is_on_disk_does_not_count() {
    for file in [false, true] {
        let (_tmp, path, _core, ctx) = draft_then_full("thanks :)").await;
        // It goes out with its emoticon as an emoji.
        let sent = crate::emoticons::sent(&crate::Doc::from_draft("thanks :)")).to_draft();
        assert_ne!(sent, "thanks :)");
        if file {
            ctx.store.lock().unwrap().read_only(false);
            {
                let mut m = ctx.model.lock().unwrap();
                let source = Source::Path("a.txt".into());
                let f = PendingFile::new(m.uploads.next_id(), "a.txt".into(), 3, None, source);
                m.uploads
                    .composers
                    .entry("C1".into())
                    .or_default()
                    .files
                    .push(f);
            }
            crate::unsent::files::keep(&ctx, &["C1"], None);
            ctx.store.lock().unwrap().read_only(true);
            send_with_file(&ctx, &sent);
        } else {
            send_unposted(&ctx, &sent);
        }
        assert!(crate::outbox::unkept(&ctx));
        assert_eq!(at_quit(&ctx), 0, "file: {file}");

        let (store, _) = Store::open_repaired(&path).unwrap();
        let mut m = crate::model::Model::default();
        m.load_drafts(store.drafts_timed().unwrap());
        crate::outbox::load(&store, &mut m);
        crate::unsent::load(&store, &mut m);
        assert_eq!(m.drafts.get("C1").map(String::as_str), Some("thanks :)"));
        let files = m.uploads.composers.get("C1").map_or(0, |c| c.files.len());
        assert_eq!(files, usize::from(file));
    }
}

/// The draft on disk is not that of the refused message, or not of it alone.
#[tokio::test(start_paused = true)]
async fn an_unsent_message_the_draft_on_disk_does_not_hold_counts() {
    // Typed on, which overwrote the draft.
    let (_tmp, _path, core, ctx) = draft_then_full("one").await;
    send_unposted(&ctx, "one");
    assert_eq!(at_quit(&ctx), 0);
    ctx.store.lock().unwrap().read_only(false);
    type_draft(&core, &ctx, "two").await;
    ctx.store.lock().unwrap().read_only(true);
    assert_eq!(at_quit(&ctx), 1, "typed on");
    // The new text is refused as well.
    core.send(Command::SaveDraft {
        key: "C1".into(),
        text: "three".into(),
    });
    until("refused", || crate::drafts::failed(&ctx)).await;
    assert_eq!(at_quit(&ctx), 2, "typed on, refused");

    // One draft gives one of two messages back.
    let (_tmp, _path, _core, ctx) = draft_then_full("one").await;
    send_unposted(&ctx, "one");
    send_unposted(&ctx, "one");
    assert_eq!(at_quit(&ctx), 1, "sent twice");
    send_unposted(&ctx, "other");
    assert_eq!(at_quit(&ctx), 2, "another text");

    // The same words again, still on their way to the core.
    let (_tmp, _path, _core, ctx) = draft_then_full("one").await;
    send_unposted(&ctx, "one");
    ctx.unsaved().sending("C1", "one".into());
    assert_eq!(count(&ctx), 1, "queued again");
    ctx.unsaved().taken("C1", "one");
    assert_eq!(count(&ctx), 0);
    ctx.unsaved().edited("C1", "one");
    assert_eq!(count(&ctx), 1, "typed again");
}

/// The row went, or may have: a refused message counts again.
#[tokio::test(start_paused = true)]
async fn an_unsent_message_counts_when_its_draft_is_gone_or_in_doubt() {
    // Another message of that text was posted, which deleted the draft.
    let (_tmp, _path, _core, ctx) = draft_then_full("one").await;
    send_unposted(&ctx, "one");
    ctx.store.lock().unwrap().read_only(false);
    let generation = ctx.drafts.lock().unwrap().generation("C1");
    crate::drafts::sent(&ctx, "C1", generation).unwrap();
    ctx.store.lock().unwrap().read_only(true);
    assert_eq!(at_quit(&ctx), 1, "deleted");

    let (_tmp, _path, _core, ctx) = draft_then_full("one").await;
    send_unposted(&ctx, "one");
    assert_eq!(count(&ctx), 0);
    ctx.unsaved().doubt_stored();
    assert_eq!(count(&ctx), 1, "rebuilt");

    // Damage no repair has ended.
    let (_tmp, _path, _core, ctx) = draft_then_full("one").await;
    send_unposted(&ctx, "one");
    ctx.disk.met(slack_store::Trouble::Damaged);
    assert_eq!(count(&ctx), 1, "damaged");
}

/// A core whose cache file has the draft `text` of C1 from an earlier run, and takes no write.
async fn restored_then_full(
    text: &str,
) -> (
    tempfile::TempDir,
    std::path::PathBuf,
    Core,
    Arc<Ctx<DemoSource>>,
) {
    let (tmp, path, core, ctx) = started_in_file().await;
    {
        let store = ctx.store.lock().unwrap();
        store.save_draft("C1", text, 1).unwrap();
        store.read_only(true);
    }
    (tmp, path, core, ctx)
}

/// A Send from C1 through the queue to the core, which no post follows.
fn send_queued(ctx: &Ctx<DemoSource>, text: &str) {
    ctx.unsaved().sending("C1", text.into());
    ctx.unsaved().taken("C1", text);
    send_unposted(ctx, text);
}

/// The draft of an earlier run, sent as it was and refused: the next start has it.
#[tokio::test(start_paused = true)]
async fn a_restored_draft_sent_unedited_does_not_count() {
    let (_tmp, path, _core, ctx) = restored_then_full("hello").await;
    send_queued(&ctx, "hello");
    assert!(crate::outbox::unkept(&ctx));
    assert_eq!(at_quit(&ctx), 0);
    let (store, _) = Store::open_repaired(&path).unwrap();
    assert_eq!(draft(&store, "C1").as_deref(), Some("hello"));

    // A core that takes nothing: the quit writes by itself.
    let (_tmp, store, unsaved) = queued();
    store.save_draft("C1", "hello", 1).unwrap();
    store.read_only(true);
    unsaved.sending("C1", "hello".into());
    unsaved.write_into(&store).expect("nothing to write");
    assert_eq!(unsaved.texts(), 0);
}

/// The draft of an earlier run does not hold the refused message, or may not.
#[tokio::test(start_paused = true)]
async fn a_restored_draft_edited_gone_or_in_doubt_counts() {
    let (_tmp, _path, core, ctx) = restored_then_full("hello").await;
    core.send(Command::SaveDraft {
        key: "C1".into(),
        text: "hello you".into(),
    });
    until("refused", || crate::drafts::failed(&ctx)).await;
    send_queued(&ctx, "hello you");
    assert_eq!(at_quit(&ctx), 1, "edited");

    // Another message of that text was posted, which deleted the draft: before the first
    // count, and after it.
    for counted in [false, true] {
        let (_tmp, _path, _core, ctx) = restored_then_full("hello").await;
        send_queued(&ctx, "hello");
        if counted {
            assert_eq!(at_quit(&ctx), 0);
        }
        ctx.store.lock().unwrap().read_only(false);
        crate::drafts::sent(&ctx, "C1", 0).unwrap();
        ctx.store.lock().unwrap().read_only(true);
        assert_eq!(at_quit(&ctx), 1, "deleted, counted: {counted}");
    }

    // Damage no repair has ended.
    let (_tmp, _path, _core, ctx) = restored_then_full("hello").await;
    send_queued(&ctx, "hello");
    ctx.disk.met(slack_store::Trouble::Damaged);
    assert_eq!(count(&ctx), 1, "damaged");

    // A text given back that the disk refused.
    let (_tmp, _path, _core, ctx) = restored_then_full("hello").await;
    send_queued(&ctx, "hello");
    crate::drafts::take_over(&ctx, "C1", "back", false).unwrap_err();
    assert_eq!(at_quit(&ctx), 1, "taken over");
}

/// A cache file and the texts sent to a core that takes nothing off its queue.
fn queued() -> (tempfile::TempDir, Store, Unsaved) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(&tmp.path().join("cache.sqlite")).unwrap();
    (tmp, store, Unsaved::default())
}

fn draft(store: &Store, key: &str) -> Option<String> {
    let mut drafts = store.drafts_timed().unwrap().into_iter();
    drafts.find(|d| d.0 == key).map(|d| d.1)
}

/// A message the core has not taken is no unsaved text while its draft is on disk, whether the
/// draft was written before the Send or for it.
#[test]
fn a_queued_message_whose_draft_is_on_disk_does_not_count() {
    for edited in [false, true] {
        let (_tmp, store, unsaved) = queued();
        if edited {
            unsaved.edited("C1", "sent");
            unsaved.write_into(&store).unwrap();
        }
        unsaved.sending("C1", "sent".into());
        if !edited {
            assert_eq!(unsaved.texts(), 1, "not on disk yet");
            unsaved.write_into(&store).unwrap();
        }
        assert_eq!(unsaved.texts(), 0, "edited: {edited}");
        store.read_only(true);
        unsaved.write_into(&store).expect("nothing to write");
        unsaved.edited("C2", "refused");
        unsaved.write_into(&store).unwrap_err();
        assert_eq!(unsaved.texts(), 1, "only the other text");
    }
}

/// What the draft on disk does not hold exactly counts, and is written once there is room.
#[test]
fn a_queued_message_the_disk_does_not_hold_counts() {
    let (_tmp, store, unsaved) = queued();
    unsaved.edited("C1", "one");
    unsaved.write_into(&store).unwrap();
    unsaved.sending("C1", "one".into());
    unsaved.edited("C1", "two");
    unsaved.sending("C2", "never written".into());
    store.read_only(true);
    unsaved.write_into(&store).unwrap_err();
    assert_eq!(unsaved.texts(), 2);
    store.read_only(false);
    unsaved.write_into(&store).unwrap();
    assert_eq!(unsaved.texts(), 0);
    assert_eq!(
        draft(&store, "C1").unwrap(),
        crate::drafts::joined("one", "two")
    );
    // The same words sent again are one more message.
    unsaved.sending("C2", "never written".into());
    assert_eq!(unsaved.texts(), 1);
}

/// A rebuilt cache may have lost the draft of a queued message: it is written again.
#[test]
fn a_queued_message_counts_again_after_a_rebuild() {
    let (_tmp, store, unsaved) = queued();
    unsaved.sending("C1", "sent".into());
    unsaved.write_into(&store).unwrap();
    assert_eq!(unsaved.texts(), 0);
    store.delete_draft("C1").unwrap();
    unsaved.lost(&store);
    assert_eq!(unsaved.texts(), 1);
    unsaved.write_into(&store).unwrap();
    assert_eq!(draft(&store, "C1").as_deref(), Some("sent"));
}

/// The first of two messages was posted, which wrote the draft anew: the second counts only
/// when that did not leave it on disk.
#[tokio::test(start_paused = true)]
async fn a_post_leaves_the_next_queued_message_on_disk() {
    let (_core, ctx, _rx) = demo();
    let (_tmp, store, _) = queued();
    *ctx.store.lock().unwrap() = store;
    let unsaved = ctx.unsaved();
    for text in ["one", "two"] {
        unsaved.sending("C1", text.into());
    }
    let write = || unsaved.write_into(&ctx.store.lock().unwrap());
    write().unwrap();
    unsaved.taken("C1", "one");
    crate::drafts::sent(&ctx, "C1", 0).unwrap();
    assert_eq!(
        draft(&ctx.store.lock().unwrap(), "C1").as_deref(),
        Some("two")
    );
    assert_eq!(unsaved.texts(), 0);
    // Its draft goes with it: the same text sent again is not on disk.
    unsaved.taken("C1", "two");
    crate::drafts::sent(&ctx, "C1", 0).unwrap();
    assert_eq!(draft(&ctx.store.lock().unwrap(), "C1"), None);
    unsaved.sending("C1", "two".into());
    assert_eq!(unsaved.texts(), 1);
    // A refused post write leaves what is on disk in doubt.
    write().unwrap();
    assert_eq!(unsaved.texts(), 0);
    ctx.store.lock().unwrap().read_only(true);
    crate::drafts::sent(&ctx, "C1", 0).unwrap_err();
    assert_eq!(unsaved.texts(), 1);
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
    assert_eq!(title, "Quit without saving?");
    let why = "the disk is full or can't be written.";
    assert_eq!(one, format!("Something you typed isn't saved yet: {why}"));
    assert_eq!(again, None);
    let (_, two, again) = quit_question(2, 1);
    assert_eq!(two, format!("2 things you typed aren't saved yet: {why}"));
    assert_eq!(again.unwrap(), "Tried again: it still can't be saved.");
    let (.., third) = quit_question(2, 3);
    assert_eq!(third.unwrap(), "Tried 3 times: it still can't be saved.");
}
