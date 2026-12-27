use super::*;
use crate::demo::DemoSource;
use crate::sync::serve::serve;
use crate::{Command, Core, DemoWorkspace, Prefs};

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
