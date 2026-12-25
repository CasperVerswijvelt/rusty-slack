//! A failed cache write frees the store before it reports: the report locks the model, and
//! others lock the store while they hold the model.

use std::sync::TryLockError;
use std::time::{Duration, Instant};

use super::*;

fn wait_until(what: &str, ready: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !ready() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_failed_write_frees_the_store_before_it_reports() {
    let (_core, ctx, _rx) = Core::demo(
        false,
        DemoWorkspace::Main,
        chrono_tz::UTC,
        None.into(),
        Prefs::default(),
        || {},
    );
    let dir = std::env::temp_dir().join(format!("slack-lock-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cache.db");
    *ctx.store.lock().unwrap() = Store::open(&path).unwrap();
    // Another writer: the write below waits for it, then fails.
    let other = rusqlite::Connection::open(&path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let rec = ctx.model.lock().unwrap().convs[0].clone();
    let held = || matches!(ctx.store.try_lock(), Err(TryLockError::WouldBlock));
    std::thread::scope(|s| {
        let model = ctx.model.lock().unwrap();
        s.spawn(|| crate::sync::channels::put_conv(&ctx, rec));
        wait_until("the write never started", held);
        wait_until("the store is held while reporting", || !held());
        drop(model);
    });
    assert!(matches!(ctx.model.lock().unwrap().status, Status::Error(_)));
    let _ = std::fs::remove_dir_all(&dir);
}
