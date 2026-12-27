use super::*;
use crate::demo::DemoSource;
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
async fn started_in_file() -> (tempfile::TempDir, PathBuf, Core, Arc<Ctx<DemoSource>>) {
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
        let open = m.selected.clone().unwrap();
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
        tokio::task::spawn_blocking(move || quit.flush_drafts())
            .await
            .unwrap();
        let (drafts, mut sent) = next_start(&path);
        let want = [("C1", "before"), ("C2", "after")].map(|(k, t)| (k.into(), t.into()));
        assert_eq!(drafts, want, "at once: {at_once}");
        sent.sort();
        assert_eq!(sent, ["sent after", "sent before"], "at once: {at_once}");
    }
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
