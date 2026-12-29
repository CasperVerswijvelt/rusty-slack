use super::*;
use crate::demo::DemoSource;
use crate::richtext::Doc;
use crate::sync::serve::serve;
use crate::{Command, Core, DemoWorkspace, Prefs};
use slack_store::Store;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// No page more than there is: what does not fit in one fails.
fn fill_disk(ctx: &Ctx<DemoSource>) {
    ctx.store.lock().unwrap().limit_pages(1);
}

fn free_disk(ctx: &Ctx<DemoSource>) {
    ctx.store.lock().unwrap().limit_pages(1_000_000);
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

async fn started() -> (Core, Arc<Ctx<DemoSource>>) {
    let main = DemoWorkspace::Main;
    let (core, ctx, rx) = Core::demo(
        false,
        main,
        chrono_tz::UTC,
        None.into(),
        Prefs::default(),
        || {},
    );
    tokio::spawn(serve(ctx.clone(), rx));
    let ok = ctx.clone();
    until("synced", move || ok.sync_ok.load(Ordering::SeqCst)).await;
    (core, ctx)
}

/// A draft, a choice and a message a full disk refused are said once and written when there is
/// room, with nothing pressed.
#[tokio::test(start_paused = true)]
async fn what_a_full_disk_refused_is_written_when_there_is_room() {
    let (core, ctx) = started().await;
    let open = core.view().selected.clone().unwrap();
    let big = "words ".repeat(20_000);
    fill_disk(&ctx);
    core.send(Command::SaveDraft {
        key: open.clone(),
        text: big.clone(),
    });
    let _ = ctx.store.lock().unwrap().set_pref("choice", &big);
    let id = {
        let mut m = ctx.model.lock().unwrap();
        m.add_local(
            open.clone(),
            None,
            big.clone(),
            false,
            "1.0".into(),
            None,
            None,
        )
    };
    outbox::keep(&ctx, id, None.into());
    let full = Status::Error(words(Trouble::Full).into());
    until("said", || core.view().status == full).await;
    // Dismissed by a sync, it is not said again for the same trouble.
    ctx.model.lock().unwrap().status = Status::Ready;
    ctx.publish();
    tokio::time::sleep(RETRY * 3).await;
    assert_eq!(core.view().status, Status::Ready);
    assert!(waits(&ctx));
    ctx.model.lock().unwrap().status = full;

    free_disk(&ctx);
    until("written", || !waits(&ctx)).await;
    {
        let store = ctx.store.lock().unwrap();
        let drafts = store.drafts_timed().unwrap();
        assert!(drafts.iter().any(|d| d.0 == open && d.1 == big));
        assert_eq!(store.pref("choice").unwrap(), Some(big.clone()));
        let rows = store.outbox().unwrap();
        assert_eq!(rows.iter().filter(|r| r.1.text == big).count(), 1);
    }
    until("ready", || core.view().status == Status::Ready).await;
}

/// The next episode is said again.
#[tokio::test(start_paused = true)]
async fn each_full_disk_is_said() {
    let (core, ctx) = started().await;
    let full = Status::Error(words(Trouble::Full).into());
    for name in ["one", "two"] {
        fill_disk(&ctx);
        let big = name.repeat(40_000);
        let _ = ctx.store.lock().unwrap().set_pref(name, &big);
        ctx.publish();
        until("said", || core.view().status == full).await;
        free_disk(&ctx);
        until("ready", || core.view().status == Status::Ready).await;
    }
}

/// "Offline" from before the trouble is back after it, and a sync looks whether it still is.
#[tokio::test(start_paused = true)]
async fn the_end_of_a_full_disk_does_not_hide_offline() {
    let (core, ctx) = started().await;
    // The sync asked for waits, so the status stays to be read.
    ctx.syncing.store(true, Ordering::SeqCst);
    ctx.model.lock().unwrap().status = Status::Offline;
    fill_disk(&ctx);
    let big = "words ".repeat(20_000);
    let _ = ctx.store.lock().unwrap().set_pref("choice", &big);
    ctx.disk.met(Trouble::Full);
    let full = Status::Error(words(Trouble::Full).into());
    until("said", || core.view().status == full).await;
    free_disk(&ctx);
    until("offline", || core.view().status == Status::Offline).await;
    until("asked", || ctx.sync_again.load(Ordering::SeqCst)).await;
}

/// A New message the disk refused is stored later, and a second one kept since stays.
#[tokio::test(start_paused = true)]
async fn a_refused_new_message_leaves_the_next_one() {
    let (_tmp, _path, _core, ctx) = started_in_file().await;
    let id = {
        let mut m = ctx.model.lock().unwrap();
        let open = m.open.selected.clone().unwrap();
        m.add_local(open, None, "first".into(), false, "1.0".into(), None, None)
    };
    ctx.store.lock().unwrap().read_only(true);
    outbox::keep(&ctx, id, outbox::Held::NewMessage);
    assert!(outbox::unkept(&ctx));
    ctx.store.lock().unwrap().read_only(false);
    ctx.unsaved().sending_new_message("second".into());
    unsent::write_waiting(&ctx);
    outbox::keep_again(&ctx);
    let store = ctx.store.lock().unwrap();
    let rows = store.unsent().unwrap();
    assert!(rows.contains(&(unsent::NEW_MESSAGE.into(), "second".into())));
    let sent = store.outbox().unwrap();
    assert!(sent.iter().any(|(_, o)| o.text == "first"));
}

/// The message is posted but its row could not go: the draft it came from does not stay either.
#[tokio::test(start_paused = true)]
async fn a_draft_that_could_not_be_deleted_goes_later() {
    let (core, ctx) = started().await;
    let key = core.view().selected.clone().unwrap();
    let save = |text: &str| Command::SaveDraft {
        key: key.clone(),
        text: text.into(),
    };
    core.send(save("sent"));
    let stored = || {
        let drafts = ctx.store.lock().unwrap().drafts_timed().unwrap();
        drafts.iter().any(|d| d.0 == key)
    };
    until("stored", stored).await;
    ctx.store.lock().unwrap().read_only(true);
    let generation = ctx.drafts.lock().unwrap().generation(&key);
    drafts::sent(&ctx, &key, generation).unwrap_err();
    assert!(stored() && waits(&ctx));
    ctx.store.lock().unwrap().read_only(false);
    ctx.disk.met(Trouble::Unwritable);
    until("gone", || !stored()).await;
}

/// [`started`] with its cache in a file.
pub(crate) async fn started_in_file() -> (tempfile::TempDir, PathBuf, Core, Arc<Ctx<DemoSource>>) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let (core, ctx) = started().await;
    *ctx.store.lock().unwrap() = Store::open(&path).unwrap();
    ctx.unsaved().set_path(Some(path.clone()));
    // The demo's own were never in it.
    ctx.model.lock().unwrap().load_drafts(Vec::new());
    (tmp, path, core, ctx)
}

/// Overwrites the first page of each of `names`, and says that the file changed, so the open
/// connection reads it again.
pub(crate) fn damage(path: &Path, names: &[&str]) {
    let db = rusqlite::Connection::open(path).unwrap();
    let size: u64 = db.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
    let sql = "SELECT rootpage FROM sqlite_master WHERE name = ?1";
    let root = |name: &&str| db.query_row(sql, [name], |r| r.get::<_, u64>(0)).unwrap();
    let pages: Vec<u64> = names.iter().map(root).collect();
    drop(db);
    let mut file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    for page in pages {
        file.seek(SeekFrom::Start((page - 1) * size)).unwrap();
        file.write_all(&vec![0xff; size as usize]).unwrap();
    }
    file.seek(SeekFrom::Start(24)).unwrap();
    file.write_all(&[0x7f; 4]).unwrap();
}

fn aside(path: &Path) -> PathBuf {
    path.with_extension("sqlite.damaged")
}

/// A message in the open conversation that did not go.
fn failed_send(ctx: &Ctx<DemoSource>, text: &str) {
    let id = {
        let mut m = ctx.model.lock().unwrap();
        let open = m.open.selected.clone().unwrap();
        let id = m.add_local(open, None, text.into(), false, "1.0".into(), None, None);
        m.local_mut(id).unwrap().failed = true;
        id
    };
    outbox::keep(ctx, id, None.into());
}

/// The drafts and messages the next start finds.
fn next_start(path: &Path) -> (Vec<(String, String)>, Vec<String>) {
    let (store, _) = Store::open_repaired(path).unwrap();
    let drafts = store.drafts_timed().unwrap().into_iter();
    let sent = store.outbox().unwrap().into_iter();
    (
        drafts.map(|(key, text, _)| (key, text)).collect(),
        sent.map(|(_, o)| o.text).collect(),
    )
}

/// Damage met during a run: what was typed before it and after is there at the next start, with
/// a quit at once and one after the repair.
#[tokio::test(start_paused = true)]
async fn damage_during_a_run_costs_no_draft_and_no_message() {
    for at_once in [false, true] {
        let (_tmp, path, core, ctx) = started_in_file().await;
        let save = |key: &str, text: &str| {
            core.send(Command::SaveDraft {
                key: key.into(),
                text: text.into(),
            })
        };
        save("C1", "before");
        let stored = || !ctx.store.lock().unwrap().drafts_timed().unwrap().is_empty();
        until("stored", stored).await;
        failed_send(&ctx, "sent before");
        damage(&path, &["drafts", "outbox"]);
        save("C2", "after");
        failed_send(&ctx, "sent after");
        if !at_once {
            until("repaired", || aside(&path).exists() && !waits(&ctx)).await;
            until("said", || {
                let v = core.view();
                v.toast.as_ref().is_some_and(|t| t.text == REBUILT)
            })
            .await;
            until("ready", || core.view().status == Status::Ready).await;
        }
        let core = Arc::new(core);
        let quit = core.clone();
        crate::idle::counted_blocking(move || quit.flush_drafts())
            .await
            .unwrap();
        let (drafts, mut sent) = next_start(&path);
        let want = [("C1", "before"), ("C2", "after")].map(|(k, t)| (k.into(), t.into()));
        assert_eq!(drafts, want, "at once: {at_once}");
        sent.sort();
        assert_eq!(sent, ["sent after", "sent before"], "at once: {at_once}");
    }
}

/// A draft on disk whose page the rebuild could not read is written again at quit, by the
/// rebuild of the quit itself and after one that just ended.
#[test]
fn a_quit_write_after_a_rebuild_writes_what_it_lost() {
    for just_ended in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("cache.sqlite");
        let mut store = Store::open(&path).unwrap();
        let unsaved = drafts::Unsaved::default();
        unsaved.edited("C1", "on disk");
        unsaved.sending_new_message("pane".into());
        unsaved.write_into(&store).unwrap();
        damage(&path, &["drafts", "unsent"]);
        if just_ended {
            assert!(store.repair().unwrap());
            unsaved.lost(&store);
        } else {
            unsaved.edited("C2", "typed since");
        }
        drop(store);
        unsaved.write_direct(&Some(path.clone()));
        let drafts = next_start(&path).0;
        let kept = drafts.contains(&("C1".into(), "on disk".into()));
        assert!(kept, "just ended: {just_ended}, {drafts:?}");
        let (store, _) = Store::open_repaired(&path).unwrap();
        assert_eq!(
            store.unsent().unwrap(),
            [(unsent::NEW_MESSAGE.into(), "pane".into())]
        );
    }
}

/// A repair writes the saved drafts again from memory, under their ids.
#[tokio::test(start_paused = true)]
async fn a_repair_keeps_the_saved_drafts() {
    let (_tmp, path, core, ctx) = started_in_file().await;
    for text in ["one", "two"] {
        let swap = crate::SavedDraftCommand::Swap {
            key: "C1".into(),
            text: text.into(),
            open: None,
        };
        core.send(Command::Drafts(crate::DraftsCommand::Saved(swap)));
    }
    let stored = || ctx.store.lock().unwrap().saved_drafts().unwrap();
    until("stored", || stored().len() == 2).await;
    let before = stored();
    damage(&path, &["saved_drafts"]);
    ctx.disk.met(Trouble::Damaged);
    until("repaired", || aside(&path).exists() && !waits(&ctx)).await;
    assert_eq!(stored(), before);
}

/// The disk was full when the damage showed: both end.
#[tokio::test(start_paused = true)]
async fn damage_met_while_the_disk_is_full_is_repaired() {
    let (_tmp, path, core, ctx) = started_in_file().await;
    fill_disk(&ctx);
    let big = "words ".repeat(20_000);
    core.send(Command::SaveDraft {
        key: "C1".into(),
        text: big.clone(),
    });
    let full = Status::Error(words(Trouble::Full).into());
    until("said", || core.view().status == full).await;
    ctx.disk.met(Trouble::Damaged);
    ctx.disk.met(Trouble::Full);
    until("repaired", || aside(&path).exists() && !waits(&ctx)).await;
    assert_eq!(next_start(&path).0, [("C1".into(), big)]);
}

/// An edit of message `ts` in C1, as the row it is kept as.
fn edit_of(ts: &str, text: &str) -> (String, String) {
    let Command::SaveDraft { key, text } =
        crate::kept_edits::as_draft("C1", ts, false, Some(&Doc::from_draft(text)))
    else {
        unreachable!()
    };
    (key, text)
}

/// Fills `store` as an earlier run did: a New message, two edits and a draft.
fn earlier_run(store: &Store) {
    let pane = unsent::message_value(&["U1".into()], &Doc::from_draft("old pane")).unwrap();
    unsent::write_message(store, &pane).unwrap();
    for ts in ["1.000001", "2.000001"] {
        let (_, value) = edit_of(ts, "old edit");
        store.set_edit("C1", ts, Some(&value)).unwrap();
    }
    store.save_draft("C1", "old draft", 1).unwrap();
}

/// The New message pane and the edits the next start finds.
fn kept(path: &Path) -> (Option<Doc>, Vec<(String, Doc)>) {
    let (store, _) = Store::open_repaired(path).unwrap();
    let mut m = crate::model::Model::default();
    unsent::load(&store, &mut m);
    let edits = crate::kept_edits::load(&store);
    let mut edits: Vec<_> = edits
        .iter()
        .map(|e| (e.ts.clone(), e.doc.clone()))
        .collect();
    edits.sort_by(|a, b| a.0.cmp(&b.0));
    (m.kept_new_message.map(|k| k.doc.clone()), edits)
}

/// [`started_in_file`] on what an earlier run left.
async fn started_again() -> (tempfile::TempDir, PathBuf, Core, Arc<Ctx<DemoSource>>) {
    let (tmp, path, core, ctx) = started_in_file().await;
    {
        let mut m = ctx.model.lock().unwrap();
        let store = ctx.store.lock().unwrap();
        earlier_run(&store);
        unsent::load(&store, &mut m);
        m.kept_edits = crate::kept_edits::load(&store);
        m.load_drafts(store.drafts_timed().unwrap());
    }
    (tmp, path, core, ctx)
}

async fn damaged_and_repaired(path: &Path, ctx: &Ctx<DemoSource>) {
    damage(path, &["unsent", "edits"]);
    ctx.disk.met(Trouble::Damaged);
    until("repaired", || aside(path).exists() && !waits(ctx)).await;
}

/// The New message pane an earlier run left is there after a repair: as it was, as changed since,
/// or gone when it was emptied.
#[tokio::test(start_paused = true)]
async fn a_repair_keeps_the_new_message_of_an_earlier_run() {
    for typed in [None, Some("new pane"), Some("")] {
        let (_tmp, path, core, ctx) = started_again().await;
        if let Some(text) = typed {
            let users = (!text.is_empty()).then(|| "U1".to_string());
            core.send(Command::KeepNewMessage {
                users: users.into_iter().collect(),
                doc: Doc::from_draft(text),
            });
            let old = || kept(&path).0 == Some(Doc::from_draft("old pane"));
            until("written", || !old()).await;
        }
        damaged_and_repaired(&path, &ctx).await;
        let want = Some(typed.unwrap_or("old pane")).filter(|t| !t.is_empty());
        assert_eq!(kept(&path).0, want.map(Doc::from_draft), "{typed:?}");
    }
}

/// The edits an earlier run left are there after a repair, but not one ended since or one whose
/// message was deleted.
#[tokio::test(start_paused = true)]
async fn a_repair_keeps_the_edits_of_an_earlier_run() {
    let old = |ts: &str| (ts.to_string(), Doc::from_draft("old edit"));
    let (_tmp, path, _core, ctx) = started_again().await;
    damaged_and_repaired(&path, &ctx).await;
    assert_eq!(kept(&path).1, [old("1.000001"), old("2.000001")]);

    let (_tmp, path, core, ctx) = started_again().await;
    core.send(Command::KeepEdit {
        channel: "C1".into(),
        ts: "1.000001".into(),
        in_thread: false,
        doc: None,
    });
    until("ended", || kept(&path).1 == [old("2.000001")]).await;
    crate::kept_edits::forget(&ctx, "C1", "2.000001");
    damaged_and_repaired(&path, &ctx).await;
    assert_eq!(kept(&path).1, []);
}

/// Damage that only the next try of a draft meets is repaired too.
#[tokio::test(start_paused = true)]
async fn damage_met_by_a_retried_draft_is_noted() {
    let (_tmp, path, _core, ctx) = started_in_file().await;
    let key = "C1".to_string();
    ctx.store.lock().unwrap().read_only(true);
    drafts::save(&ctx, key.clone(), "typed".into());
    until("refused", || drafts::failed(&ctx)).await;
    ctx.store.lock().unwrap().read_only(false);
    damage(&path, &["drafts"]);
    drafts::write_failed(&ctx);
    assert!(ctx.disk.damaged.load(Ordering::SeqCst));
    until("repaired", || aside(&path).exists() && !waits(&ctx)).await;
    assert_eq!(next_start(&path).0, [(key, "typed".into())]);
}

/// The sync that runs during a repair may have written to the old file: another follows it.
#[tokio::test(start_paused = true)]
async fn a_repair_during_a_sync_asks_for_another() {
    let (_tmp, path, _core, ctx) = started_in_file().await;
    ctx.syncing.store(true, Ordering::SeqCst);
    ctx.disk.met(Trouble::Damaged);
    until("repaired", || aside(&path).exists()).await;
    until("asked", || ctx.sync_again.load(Ordering::SeqCst)).await;
}

/// Without a session: what an earlier run left and this one typed is all in the rebuilt file.
#[test]
fn a_repair_without_a_session_keeps_what_an_earlier_run_left() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let mut store = Store::open(&path).unwrap();
    earlier_run(&store);
    store.save_draft("C2", "older", 1).unwrap();
    let unsent_message = slack_store::OutboxRecord {
        channel: "C1".into(),
        thread_ts: None,
        user: None,
        ts: "1.0".into(),
        text: "not sent".into(),
        broadcast: false,
        files: false,
        rich: None,
    };
    store.put_outbox(&unsent_message).unwrap();
    let mut m = crate::model::Model::default();
    m.load_drafts(store.drafts_timed().unwrap());
    outbox::load(&store, &mut m);
    unsent::load(&store, &mut m);
    m.kept_edits = crate::kept_edits::load(&store);
    damage(&path, &["drafts", "outbox", "unsent", "edits"]);

    let unsaved = drafts::Unsaved::default();
    unsaved.edited("C2", "newer");
    unsaved.write_or_repair(&mut store, &mut m);
    drop(store);
    let want = [("C1", "old draft"), ("C2", "newer")].map(|(k, t)| (k.into(), t.into()));
    assert_eq!(next_start(&path), (want.into(), vec!["not sent".into()]));
    let (pane, edits) = kept(&path);
    assert_eq!(pane, Some(Doc::from_draft("old pane")));
    assert_eq!(edits.len(), 2);
}

/// A rebuild that fails leaves what is on disk in doubt: a queued message counts again, with a
/// session and without one.
#[tokio::test(start_paused = true)]
async fn a_queued_message_counts_again_after_a_failed_rebuild() {
    let (_tmp, path, _core, ctx) = started_in_file().await;
    let unsaved = ctx.unsaved();
    unsaved.sending("C1", "sent".into());
    unsaved.write_into(&ctx.store.lock().unwrap()).unwrap();
    assert_eq!(unsaved.texts(), 0);
    // No file can take the name of a folder.
    std::fs::create_dir(aside(&path)).unwrap();
    ctx.disk.damaged.store(true, Ordering::SeqCst);
    repair(&ctx);
    assert!(ctx.store.lock().unwrap().broken());
    assert_eq!(unsaved.texts(), 1);

    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("cache.sqlite");
    let mut store = Store::open(&path).unwrap();
    let unsaved = drafts::Unsaved::default();
    unsaved.sending("C1", "sent".into());
    unsaved.write_into(&store).unwrap();
    std::fs::create_dir(aside(&path)).unwrap();
    damage(&path, &["drafts"]);
    unsaved.edited("C2", "typed since");
    unsaved.write_or_repair(&mut store, &mut crate::model::Model::default());
    assert!(store.broken());
    assert_eq!(unsaved.texts(), 2);
}

/// A text given back that the disk refused leaves the draft in doubt: a queued message counts.
#[tokio::test(start_paused = true)]
async fn a_queued_message_counts_again_after_a_refused_take_over() {
    let (_tmp, _path, _core, ctx) = started_in_file().await;
    let unsaved = ctx.unsaved();
    unsaved.sending("C1", "sent".into());
    unsaved.write_into(&ctx.store.lock().unwrap()).unwrap();
    assert_eq!(unsaved.texts(), 0);
    ctx.store.lock().unwrap().read_only(true);
    drafts::take_over(&ctx, "C1", "back", false).unwrap_err();
    assert_eq!(unsaved.texts(), 1);
}
