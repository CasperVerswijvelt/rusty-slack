//! The store's hot queries on 100,000 cached messages. Run with the command in `bench.rs`.

use super::{bench, message, ts};
use slack_store::Store;

/// The hot queries' plans and times on 100,000 cached messages.
#[test]
#[ignore]
fn store_queries() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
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
    // Without the thread index, then with it.
    for indexed in [false, true] {
        println!("-- thread index: {indexed}");
        if indexed {
            let used = || -> i64 {
                let sql = "SELECT (page_count - freelist_count) * page_size FROM \
                           pragma_page_count, pragma_freelist_count, pragma_page_size";
                db.query_row(sql, [], |r| r.get(0)).unwrap()
            };
            let before = used();
            bench("sql", "open, building the index", |_, t| {
                db.execute_batch(DROP).unwrap();
                drop(t.run(|| Store::open(&path).unwrap()));
            });
            println!("file: {before} bytes, with the index {}", used());
            bench("sql", "open, the index is there", |_, t| {
                drop(t.run(|| Store::open(&path).unwrap()));
            });
        } else {
            db.execute_batch(DROP).unwrap();
        }
        queries(&store, &db);
        for (what, replies) in [("messages", false), ("replies", true)] {
            // New rows each time, in a channel of its own.
            let id = format!("C9{}{}", u8::from(indexed), u8::from(replies));
            bench("sql", &format!("put_messages, 100 {what}"), |n, t| {
                let page: Vec<_> = (0..100)
                    .map(|i| {
                        let mut r = message(&id, n * 100 + i, 100);
                        r.thread_ts = replies.then(|| ts(n * 100));
                        r
                    })
                    .collect();
                t.run(|| store.put_messages(&id, &page).unwrap());
            });
        }
    }
    drop((store, db));
}

const DROP: &str = "DROP INDEX IF EXISTS messages_thread";

fn queries(store: &Store, db: &rusqlite::Connection) {
    let top = "(thread_ts IS NULL OR thread_ts = ts OR subtype = 'thread_broadcast')";
    for sql in [
        format!(
            "SELECT * FROM messages WHERE channel = 'C000000' AND ts_key < 9e18 AND {top} \
             ORDER BY ts_key DESC LIMIT 100"
        ),
        "SELECT * FROM messages WHERE rowid IN (\
         SELECT rowid FROM messages WHERE channel = 'C000000' AND ts = '1' UNION ALL \
         SELECT rowid FROM messages WHERE channel = 'C000000' AND thread_ts = '1') \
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
    let page = store.thread_messages("C000000", &ts(20_000)).unwrap();
    bench("sql", "replace_thread in a 50,000 channel", |_, t| {
        t.run(|| store.replace_thread("C000000", &ts(20_000), &page).unwrap());
    });
}
