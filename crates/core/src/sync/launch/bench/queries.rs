//! The store's hot queries on 100,000 cached messages. Run with the command in `bench.rs`.

use super::{bench, message, ts};
use slack_store::Store;

/// The hot queries' plans and times on 100,000 cached messages.
#[test]
#[ignore]
fn store_queries() {
    let dir = std::env::temp_dir().join(format!("core-bench-{}-sql", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cache.sqlite");
    let store = Store::open(&path).unwrap();
    // Half in one channel, half over 100 others; every tenth message is a thread reply.
    for c in 0..101 {
        let id = format!("C{c:06}");
        let count = if c == 0 { 50_000 } else { 500 };
        let msgs: Vec<_> = (0..count)
            .map(|i| {
                let mut r = message(&id, i, 100);
                if i % 10 == 9 {
                    r.thread_ts = Some(ts(i - 9));
                }
                r
            })
            .collect();
        store.put_messages(&id, &msgs).unwrap();
    }
    let db = rusqlite::Connection::open(&path).unwrap();
    let pragma = |p: &str| -> String {
        db.query_row(&format!("PRAGMA {p}"), [], |r| {
            r.get::<_, rusqlite::types::Value>(0)
        })
        .map(|v| format!("{v:?}"))
        .unwrap()
    };
    println!(
        "journal_mode {}, synchronous {}",
        pragma("journal_mode"),
        pragma("synchronous")
    );
    let top = "(thread_ts IS NULL OR thread_ts = ts OR subtype = 'thread_broadcast')";
    for sql in [
        format!(
            "SELECT * FROM messages WHERE channel = 'C000000' AND ts_key < 9e18 AND {top} \
             ORDER BY ts_key DESC LIMIT 100"
        ),
        "SELECT * FROM messages WHERE channel = 'C000000' AND (ts = '1' OR thread_ts = '1') \
         ORDER BY ts_key"
            .into(),
        "SELECT * FROM messages WHERE channel = 'C000000' AND ts = '1'".into(),
        "DELETE FROM messages WHERE channel = 'C000000' AND thread_ts = '1' AND ts != '1'".into(),
    ] {
        let mut st = db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let plan: Vec<String> = st
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        println!("{sql}\n    {}", plan.join("; "));
    }
    bench("sql", "latest_messages(100) of 50,000", |_, t| {
        drop(t.run(|| store.latest_messages("C000000", 100).unwrap()));
    });
    bench("sql", "thread_messages in a 50,000 channel", |_, t| {
        drop(t.run(|| store.thread_messages("C000000", &ts(20_000)).unwrap()));
    });
    bench("sql", "thread_messages in a 500 channel", |_, t| {
        drop(t.run(|| store.thread_messages("C000001", &ts(200)).unwrap()));
    });
    bench("sql", "message(ts)", |_, t| {
        drop(t.run(|| store.message("C000000", &ts(20_000)).unwrap()));
    });
    drop((store, db));
    let _ = std::fs::remove_dir_all(dir);
}
