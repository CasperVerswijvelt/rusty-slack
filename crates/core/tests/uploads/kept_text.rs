//! The text of a Send that waits for its files is in the cache from the Send on, whatever is typed
//! next, and goes when the message is posted, handed back or removed.

use super::*;

struct Cache(tempfile::TempDir);

impl Cache {
    fn open(&self) -> Store {
        Store::open(&self.0.path().join("cache.sqlite")).unwrap()
    }

    fn outbox(&self) -> Vec<String> {
        let rows = self.open().outbox().unwrap().into_iter();
        rows.map(|(_, m)| m.text).collect()
    }

    fn draft(&self) -> Option<String> {
        let mut drafts = self.open().drafts_timed().unwrap().into_iter();
        drafts.find(|d| d.0 == "C1").map(|d| d.1)
    }

    async fn run(&self, f: Fake) -> Run {
        Run::start_on(with_workspace(self.open()), f, MediaOptions::default()).await
    }
}

fn type_on(r: &Run, text: &str) {
    r.core.send(Command::SaveDraft {
        key: "C1".into(),
        text: text.into(),
    });
}

/// A Send of "report" with a file whose upload waits for the gate, then "next" typed.
async fn sending(cache: &Cache, f: Fake) -> Run {
    let r = cache.run(f).await;
    r.attach("C1", vec![write(cache.0.path(), "a.txt", b"abc")]);
    r.until(|v| v.pending_files.contains_key("C1")).await;
    type_on(&r, "report");
    r.send(None, "report");
    r.until(|v| v.pending_files.get("C1").is_some_and(|s| s.sending))
        .await;
    type_on(&r, "next");
    r.core.flush_drafts();
    tokio::time::sleep(Duration::from_secs(1)).await;
    r
}

fn gated() -> (Fake, Arc<Semaphore>) {
    let gate = Arc::new(Semaphore::new(0));
    let f = Fake {
        gate: Some(gate.clone()),
        ..Fake::default()
    };
    (f, gate)
}

#[tokio::test(start_paused = true)]
async fn a_quit_while_files_go_up_keeps_the_text_as_a_draft() {
    let cache = Cache(tempfile::tempdir().unwrap());
    let r = sending(&cache, gated().0).await;
    assert_eq!(cache.outbox(), ["report"]);
    assert_eq!(cache.draft().as_deref(), Some("next"));
    drop(r);
    let r = cache.run(Fake::default()).await;
    let v = r.core.view();
    let both = Doc::from_draft("next\n\nreport").to_draft();
    assert_eq!(v.drafts.get("C1"), Some(&both));
    assert!(v.messages.iter().all(|m| m.local_id.is_none()));
    assert!(cache.outbox().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_kept_text_goes_once_posted() {
    let cache = Cache(tempfile::tempdir().unwrap());
    let (f, gate) = gated();
    let r = sending(&cache, f).await;
    gate.add_permits(9);
    r.until(|v| !v.pending_files.contains_key("C1")).await;
    r.settle().await;
    assert!(cache.outbox().is_empty());
    assert_eq!(cache.draft().as_deref(), Some("next"));
}

#[tokio::test(start_paused = true)]
async fn a_text_handed_back_is_in_the_draft_before_its_row_goes() {
    for (name, fail) in [("upload", false), ("complete", true)] {
        let cache = Cache(tempfile::tempdir().unwrap());
        let (mut f, gate) = gated();
        f.fail_complete = fail;
        if !fail {
            f.fail_always.insert("a.txt".into());
        }
        let r = sending(&cache, f).await;
        gate.add_permits(9);
        r.until(|v| v.composer_restores.len() == 1).await;
        r.settle().await;
        assert!(cache.outbox().is_empty(), "{name}");
        let both = Doc::from_draft("next\n\nreport").to_draft();
        assert_eq!(cache.draft(), Some(both), "{name}");
    }
}

#[tokio::test(start_paused = true)]
async fn without_its_files_the_text_goes_alone_and_is_kept_once() {
    let cache = Cache(tempfile::tempdir().unwrap());
    let r = sending(&cache, gated().0).await;
    let local_id = r.strip("C1").unwrap().files[0].local_id;
    r.core.send(Command::RemovePending {
        key: "C1".into(),
        local_id,
    });
    r.until(|v| !v.pending_files.contains_key("C1")).await;
    r.settle().await;
    let rows = cache.open().outbox().unwrap();
    assert!(rows.iter().all(|(_, m)| !m.files), "{rows:?}");
}

#[tokio::test(start_paused = true)]
async fn a_send_given_up_with_its_files_leaves_no_text() {
    let cache = Cache(tempfile::tempdir().unwrap());
    let r = sending(&cache, gated().0).await;
    r.core.send(Command::DiscardPending { key: "C1".into() });
    r.until(|v| !v.pending_files.contains_key("C1")).await;
    r.settle().await;
    assert!(cache.outbox().is_empty());
}
