//! What the core's work per event costs, by workspace size. Numbers only, no assertions.
//! Invented data, no network. Run all of it with:
//!
//! `cargo test -p slack-core --release --lib sync::launch::bench -- --ignored --nocapture
//! --test-threads=1`
//!
//! `BENCH_SIZES=S,M,L` picks sizes (also `Lc`, `Lu`, `Lr`: medium with one axis large).
//! Times are this thread's CPU time (median of the repeats); allocations and bytes count the
//! whole process, so run it alone.

mod queries;

use super::load_cache;
use crate::autocomplete::{Autocomplete, FieldText};
use crate::model::{Model, Names};
use crate::realtime::{Realtime, handle_event, run as realtime_run};
use crate::rows::RowKey;
use crate::sync::{Core, Ctx, ViewState, history, users, writes};
use crate::view::RowContext;
use crate::view_sidebar::sidebar;
use crate::views::ViewKind;
use crate::{MediaOptions, MenuOpen, composer_key, jump_results};
use slack_api::{ConversationCounts, Counts, Event, GatewayEvent, Presence};
use slack_store::{
    ConversationKind, ConversationRecord, MessageRecord, ReactionRecord, SectionRecord, Store,
    UserRecord, WorkspaceRecord,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicI64 = AtomicI64::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(l.size() as u64, Relaxed);
        LIVE.fetch_add(l.size() as i64, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as i64, Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(n as u64, Relaxed);
        LIVE.fetch_add(n as i64 - l.size() as i64, Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn cpu_ns() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

#[derive(Clone, Copy, Default)]
struct Cost {
    cpu_us: f64,
    wall_us: f64,
    allocs: u64,
    bytes: u64,
}

/// Measures the closure the caller hands to it, once per repeat.
#[derive(Default)]
struct Meter(Vec<Cost>);

impl Meter {
    fn run<R>(&mut self, f: impl FnOnce() -> R) -> R {
        let (a, b) = (ALLOCS.load(Relaxed), BYTES.load(Relaxed));
        let (w, c) = (Instant::now(), cpu_ns());
        let out = black_box(f());
        let cost = Cost {
            cpu_us: (cpu_ns() - c) as f64 / 1e3,
            wall_us: w.elapsed().as_nanos() as f64 / 1e3,
            allocs: ALLOCS.load(Relaxed) - a,
            bytes: BYTES.load(Relaxed) - b,
        };
        self.0.push(cost);
        out
    }
}

/// Prints the median repeat: at least 5, then until 0.4 s of CPU or 30.
fn bench(size: &str, name: &str, mut f: impl FnMut(usize, &mut Meter)) -> Cost {
    let mut m = Meter::default();
    let began = cpu_ns();
    for i in 0..30 {
        f(i, &mut m);
        if i >= 4 && cpu_ns() - began > 400_000_000 {
            break;
        }
    }
    m.0.sort_by(|a, b| a.cpu_us.total_cmp(&b.cpu_us));
    let c = m.0[m.0.len() / 2];
    println!(
        "{size:<3}| {name:<44}| cpu {:>10.1} us | wall {:>10.1} us | {:>8} allocs | {:>9.1} KB",
        c.cpu_us,
        c.wall_us,
        c.allocs,
        c.bytes as f64 / 1024.0
    );
    c
}

#[derive(Clone, Copy)]
struct Size {
    name: &'static str,
    convs: usize,
    users: usize,
    rows: usize,
}

const fn size(name: &'static str, convs: usize, users: usize, rows: usize) -> Size {
    Size {
        name,
        convs,
        users,
        rows,
    }
}

const SIZES: [Size; 6] = [
    size("S", 50, 100, 50),
    size("M", 500, 3_000, 1_000),
    size("L", 5_000, 30_000, 10_000),
    size("Lc", 5_000, 3_000, 1_000),
    size("Lu", 500, 30_000, 1_000),
    size("Lr", 500, 3_000, 10_000),
];

const T0: i64 = 1_700_000_000;
const OPEN: &str = "C000000";
/// A channel that is not the open one.
const OTHER: &str = "C000001";

fn ts(i: usize) -> String {
    format!("{}.000100", T0 + 60 * i as i64)
}

fn uid(i: usize) -> String {
    format!("U{i:06}")
}

fn user(i: usize) -> UserRecord {
    UserRecord {
        id: uid(i),
        name: format!("user{i}"),
        real_name: format!("Test Person {i}"),
        display_name: format!("person{i}"),
        avatar_url: Some(format!("https://example.invalid/avatar/{i}_72.png")),
        image_192: Some(format!("https://example.invalid/avatar/{i}_192.png")),
        title: Some("Invented role".into()),
        tz: Some("Europe/Brussels".into()),
        status_emoji: i.is_multiple_of(10).then(|| ":palm_tree:".into()),
        status_text: i.is_multiple_of(10).then(|| "Away for a while".into()),
        ..Default::default()
    }
}

/// Six in ten are channels, three DMs, one a group DM.
fn conv(i: usize, users: usize) -> ConversationRecord {
    let kind = match i % 10 {
        0..=5 => ConversationKind::Channel,
        6..=8 => ConversationKind::Im,
        _ => ConversationKind::Mpim,
    };
    let unread = i % 7 == 3;
    ConversationRecord {
        id: format!("C{i:06}"),
        name: match kind {
            ConversationKind::Channel => format!("project-{i}-updates"),
            _ => String::new(),
        },
        kind,
        is_private: i.is_multiple_of(4),
        unread,
        mentions: u32::from(unread && i.is_multiple_of(3)),
        latest_ts: Some(ts(i % 90 + if unread { 100 } else { 0 })),
        dm_peer: (kind == ConversationKind::Im).then(|| uid(1 + i % (users - 1))),
        mpim_members: match kind {
            ConversationKind::Mpim => (1..4).map(|k| uid(1 + (i + k) % (users - 1))).collect(),
            _ => Vec::new(),
        },
        last_read: Some(ts(99)),
    }
}

fn message(channel: &str, i: usize, users: usize) -> MessageRecord {
    let author = uid((i * 7) % users.min(200));
    let text = match i % 8 {
        0 => format!("Can <@{}> take a look at item {i} before lunch?", uid(1)),
        1 => format!("Notes are at <https://example.invalid/notes/{i}|the notes page> now."),
        2 => format!("*Done* with step {i}, `cargo test` passes :tada:"),
        _ => format!("Update {i}: the invented report is ready, nothing else changed since."),
    };
    MessageRecord {
        root: None,
        channel: channel.into(),
        ts: ts(i),
        user: Some(author),
        text,
        edited: false,
        reply_count: 0,
        subtype: None,
        author_name: None,
        bot_id: None,
        app_id: None,
        bot: None,
        thread_ts: None,
        latest_reply: None,
        reply_users: Vec::new(),
        reactions: if i.is_multiple_of(10) {
            vec![ReactionRecord {
                name: "eyes".into(),
                count: 2,
                users: vec![uid(1), uid(2)],
            }]
        } else {
            Vec::new()
        },
        files: Vec::new(),
        files_deleted: false,
        attachments: Vec::new(),
        blocks: Vec::new(),
        pinned_to: Vec::new(),
        rich_text: Vec::new(),
    }
}

fn sections(convs: usize) -> Vec<SectionRecord> {
    let custom = (0..8).map(|s| SectionRecord {
        id: format!("L{s}"),
        name: format!("Section {s}"),
        emoji: String::new(),
        kind: "standard".into(),
        next_id: None,
        channel_ids: (0..convs / 40)
            .map(|k| format!("C{:06}", (s + 8 * k) * 5 % convs))
            .collect(),
    });
    let built_in = ["channels", "direct_messages"].map(|kind| SectionRecord {
        id: kind.into(),
        name: String::new(),
        emoji: String::new(),
        kind: kind.into(),
        next_id: None,
        channel_ids: Vec::new(),
    });
    custom.chain(built_in).collect()
}

/// A cache file as a sync would leave it, `rows` messages in the open channel.
fn fill(path: &std::path::Path, s: Size) -> Store {
    let store = Store::open(path).unwrap();
    store
        .put_workspace(&WorkspaceRecord {
            team_id: "T0".into(),
            team_name: "Invented".into(),
            team_url: "https://example.invalid/".into(),
            self_user_id: uid(0),
            icon_url: None,
        })
        .unwrap();
    let convs: Vec<_> = (0..s.convs).map(|i| conv(i, s.users)).collect();
    store.replace_conversations(&convs).unwrap();
    let all: Vec<_> = (0..s.users).map(user).collect();
    store.put_users(&all).unwrap();
    let msgs: Vec<_> = (0..s.rows).map(|i| message(OPEN, i, s.users)).collect();
    store.put_messages(OPEN, &msgs).unwrap();
    for c in [OTHER, "C000002"] {
        let msgs: Vec<_> = (0..100).map(|i| message(c, i, s.users)).collect();
        store.put_messages(c, &msgs).unwrap();
    }
    store
}

/// The model of a long session: every user loaded, the open channel's rows all paged in.
fn model(store: &Store, s: Size) -> Model {
    let mut m = load_cache(store);
    for i in 0..s.users {
        m.users.insert(uid(i), user(i));
    }
    m.layout.sections = Some(sections(s.convs));
    let msgs = store.latest_messages(OPEN, usize::MAX).unwrap();
    m.open(OPEN.into(), msgs, false);
    m.connected = true;
    m
}

struct World {
    ctx: Arc<Ctx<crate::demo::DemoSource>>,
    publishes: Arc<AtomicUsize>,
    rt: tokio::runtime::Runtime,
    core: Core,
    /// The next message number: every new one is the latest.
    next: AtomicUsize,
    s: Size,
    /// Last, so it drops after everything that has files in it.
    _dir: tempfile::TempDir,
}

const TZ: chrono_tz::Tz = chrono_tz::Europe::Brussels;

fn world(s: Size) -> World {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite");
    let store = fill(&path, s);

    bench(s.name, "start: load_cache", |_, t| {
        drop(t.run(|| load_cache(&store)));
    });
    bench(
        s.name,
        "start: load_cache + 100 rows + first view",
        |_, t| {
            t.run(|| {
                let mut m = load_cache(&store);
                let msgs = store.latest_messages(OPEN, 100).unwrap();
                let ids: Vec<_> = users::authors(&msgs).into_iter().collect();
                for u in store.users(&ids).unwrap() {
                    m.users.insert(u.id.clone(), u);
                }
                m.open(OPEN.into(), msgs, false);
                let v = m.view(TZ);
                (m, v)
            });
        },
    );

    let mut m = model(&store, s);
    let publishes = Arc::new(AtomicUsize::new(0));
    let count = publishes.clone();
    let (core, _rx) = Core::new(m.view(TZ), MediaOptions::default(), move || {
        count.fetch_add(1, Relaxed);
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    let demo = crate::demo::build_for(crate::DemoWorkspace::Main);
    let source = crate::demo::DemoSource::new(&demo, false, TZ);
    let ctx = Ctx::new(store, m, source, core.shared.clone(), TZ);
    World {
        ctx,
        publishes,
        rt,
        core,
        next: AtomicUsize::new(s.rows.max(200)),
        s,
        _dir: dir,
    }
}

impl World {
    fn new_message(&self, channel: &str) -> Event {
        let i = self.next.fetch_add(1, Relaxed);
        let mut rec = message(channel, i, self.s.users);
        rec.user = Some(uid(1));
        Event::Message {
            channel: channel.into(),
            message: crate::demo::api_message(rec),
        }
    }

    /// One live event as the realtime loop takes it: handled, then published.
    fn event(&self, name: &str, mut make: impl FnMut(usize) -> Event) {
        let _rt = self.rt.enter();
        bench(self.s.name, &format!("{name}: handle"), |i, t| {
            let e = make(i);
            t.run(|| handle_event(&self.ctx, e));
            self.ctx.publish();
        });
        bench(self.s.name, &format!("{name}: publish after"), |i, t| {
            handle_event(&self.ctx, make(i + 100));
            t.run(|| self.ctx.publish());
        });
    }
}

/// The parts `Model::view` calls, each on its own on the same model.
fn parts(w: &World) {
    let n = w.s.name;
    let mut guard = w.ctx.model.lock().unwrap();
    let m = &mut *guard;
    bench(n, "view() total, nothing changed", |_, t| {
        drop(t.run(|| m.view(TZ)));
    });
    bench(n, "drop one ViewState", |_, t| {
        let v: ViewState = m.view(TZ);
        t.run(|| drop(v));
    });
    bench(n, "part: Names::new (channel map)", |_, t| {
        t.run(|| drop(black_box(m.names())));
    });
    let closed = m.closed.ids();
    bench(n, "part: sidebar()", |_, t| {
        let names = m.names();
        let sel = m.selected.as_deref();
        t.run(|| sidebar(&m.convs, &m.layout, sel, &closed, &names));
    });
    let built = sidebar(&m.convs, &m.layout, None, &closed, &m.names());
    bench(
        n,
        "part: sidebar per row (draft key, mute, label)",
        |_, t| {
            let mut rows: Vec<_> = built.iter().flat_map(|s| s.rows.clone()).collect();
            t.run(|| {
                for r in &mut rows {
                    r.has_draft = m.drafts.contains_key(&composer_key(&r.id, None));
                    r.muted = m.is_muted(&r.id);
                    r.a11y_label = r.read_label();
                }
            });
        },
    );
    bench(n, "part: vip.lift, no VIPs", |_, t| {
        let mut rows = built.clone();
        t.run(|| m.vip.lift(&mut rows, &m.convs, None));
    });
    for (name, bump) in [
        ("part: rows of open channel, cached", false),
        ("part: rows of open channel, all rebuilt", true),
    ] {
        bench(n, name, |i, t| {
            let status = m.status_key(TZ);
            let key = RowKey {
                names: (m.users.generation, m.channel_names.1),
                // Another emoji generation builds every row again, as a user change does.
                emoji: m.emoji_gen + if bump { 1000 + i as u64 } else { 0 },
                groups: m.groups_gen,
                self_id: m.self_id.clone(),
                tz: TZ,
                saved: m.views.saved.generation,
                status,
                pins: m.pins.generation,
                keywords: m.notify.keywords.clone(),
                display: m.display_gen,
                hidden_files: m.hidden_files.generation,
            };
            let names = Names::new(
                &m.users,
                &m.convs,
                &m.groups,
                &m.emoji,
                m.self_id.as_deref(),
                m.display,
            );
            let ctx = RowContext {
                self_id: m.self_id.as_deref(),
                read_cursor: m.divider_cursor.as_deref(),
                saved: Some(m.views.saved.open()),
                uses: Some(&m.uses),
                texts: Some(&m.texts),
                hidden_files: Some(&m.hidden_files),
            };
            drop(t.run(|| m.messages.rows(&[], &names, key, ctx)));
        });
    }
    bench(n, "part: known_conversations (id set)", |_, t| {
        drop(t.run(|| m.known_conversations().into_ids()));
    });
    bench(n, "part: ac_data, rebuilt", |_, t| {
        m.ac_cache = Default::default();
        drop(t.run(|| m.ac_data()));
    });
    bench(n, "part: ac_data, cached", |_, t| {
        drop(t.run(|| m.ac_data()));
    });
    bench(n, "part: PillNames::build (users changed)", |_, t| {
        drop(t.run(|| crate::PillNames::build(&m.users, &m.convs, m.display.names)));
    });
    bench(n, "part: joined_names", |_, t| {
        drop(t.run(|| crate::channels::joined_names(&m.convs)));
    });
    bench(n, "part: bar, top items, header, details, bell", |_, t| {
        t.run(|| {
            let top = (m.unread_bar(), m.top_items(), m.to_mark_all().next());
            let head = (m.header_people(), m.details_view(TZ), m.bell(OPEN, T0, TZ));
            let rest = (m.composer_bar(OPEN), m.channel_topic(), m.notify_pane());
            drop((top, head, rest, m.vip_view()));
        });
    });
}

/// What one changed user can change: a status with an emoji, or a name that sorts elsewhere.
type UserChange = (&'static str, fn(&mut UserRecord, usize));
const USER_CHANGES: [UserChange; 2] = [
    ("status", |u, i| {
        u.status_emoji = Some(":palm_tree:".into());
        u.status_text = Some(format!("status {i}"));
    }),
    ("name", |u, i| {
        u.display_name = format!("{}{i}", if i % 2 == 0 { "aaron" } else { "zoe" });
    }),
];

fn events(w: &World) {
    let n = w.s.name;
    bench(n, "publish, nothing changed", |_, t| {
        t.run(|| w.ctx.publish())
    });
    w.event("message in open channel", |_| w.new_message(OPEN));
    w.event("message in other channel", |_| w.new_message(OTHER));
    w.event("presence change", |i| Event::PresenceChange {
        users: vec![uid(1 + i % 5)],
        presence: if i % 2 == 0 {
            Presence::Active
        } else {
            Presence::Away
        },
    });
    w.event("typing", |i| Event::UserTyping {
        channel: OPEN.into(),
        user: uid(1 + i),
        thread_ts: None,
    });
    let _rt = w.rt.enter();
    for (name, set) in USER_CHANGES {
        let change = |i: usize| {
            let mut u = user(3);
            set(&mut u, i);
            w.ctx.update_users(vec![u]).unwrap();
        };
        bench(n, &format!("one user's {name} changed: handle"), |i, t| {
            t.run(|| change(i));
            w.ctx.publish();
        });
        bench(
            n,
            &format!("one user's {name} changed: publish after"),
            |i, t| {
                change(i + 100);
                t.run(|| w.ctx.publish());
            },
        );
    }

    // These lists are built whole for any changed user.
    for (name, kind) in [("DMs", ViewKind::Dms), ("People", ViewKind::People)] {
        w.ctx.model.lock().unwrap().views.shown = Some(kind);
        bench(
            n,
            &format!("one user's status changed, {name} open"),
            |i, t| {
                let mut u = user(3);
                u.status_text = Some(format!("status {i}"));
                w.ctx.update_users(vec![u]).unwrap();
                t.run(|| w.ctx.publish());
            },
        );
    }
    w.ctx.model.lock().unwrap().views.shown = None;
    w.ctx.publish();

    let view = w.core.view();
    bench(n, "keystroke: search box menu", |_, t| {
        drop(t.run(|| view.search_menu("proj", 4, MenuOpen::Shortcut, Default::default())));
    });
    bench(n, "keystroke: quick switcher", |_, t| {
        drop(t.run(|| jump_results("proj", &view.jump_items(), &view.recents, 10)));
    });
    bench(n, "keystroke: @ autocomplete", |_, t| {
        let mut ac = Autocomplete::new(OPEN);
        let field = FieldText {
            text: "hi @pers".into(),
            caret: 8,
            in_code: false,
        };
        t.run(|| {
            ac.update(
                crate::autocomplete::trigger(&field),
                &w.core.view().autocomplete,
            )
        });
    });
    drop(view);

    bench(n, "mark read (click to publish)", |i, t| {
        let id = format!("C{:06}", 3 + 7 * (i % 4));
        {
            let mut m = w.ctx.model.lock().unwrap();
            let c = m.convs.iter_mut().find(|c| c.id == id).unwrap();
            (c.unread, c.last_read) = (true, Some(ts(1)));
        }
        t.run(|| writes::mark(&w.ctx, id.clone(), ts(500 + i)));
    });

    burst(w);

    bench(n, "open a cached channel (100 rows)", |i, t| {
        let id = if i % 2 == 0 { OTHER } else { "C000002" };
        t.run(|| history::show_cached(&w.ctx, id));
    });
}

/// 100 messages: all waiting at once through the realtime loop, then one at a time.
fn burst(w: &World) {
    let n = w.s.name;
    for channel in [OPEN, OTHER] {
        let mut published = 0;
        let name = format!("burst of 100 queued, {channel}");
        bench(n, &name, |_, t| {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            for _ in 0..100 {
                tx.send(GatewayEvent::Event(w.new_message(channel)))
                    .unwrap();
            }
            drop(tx);
            let before = w.publishes.load(Relaxed);
            let rt = Realtime::from_channel(rx);
            t.run(|| w.rt.block_on(realtime_run(w.ctx.clone(), rt)));
            published = w.publishes.load(Relaxed) - before;
        });
        println!("{n:<3}| {name}: {published} publishes");
    }
    let _rt = w.rt.enter();
    let before = w.publishes.load(Relaxed);
    let (mut handled, mut locked) = (0, 0);
    bench(n, "burst of 100, one at a time, open channel", |_, t| {
        let events: Vec<_> = (0..100).map(|_| w.new_message(OPEN)).collect();
        t.run(|| {
            for e in events {
                let a = cpu_ns();
                handle_event(&w.ctx, e);
                let b = cpu_ns();
                w.ctx.publish();
                handled += b - a;
                locked += cpu_ns() - b;
            }
        });
    });
    let count = w.publishes.load(Relaxed) - before;
    println!(
        "{n:<3}| one at a time: {count} publishes, per message handle {:.0} us, publish {:.0} us",
        handled as f64 / 1e3 / count as f64,
        locked as f64 / 1e3 / count as f64
    );
}

/// What a sync does with the model and the cache once Slack answered.
fn sync_work(w: &World) {
    let n = w.s.name;
    let _rt = w.rt.enter();
    let convs: Vec<_> = (0..w.s.convs).map(|i| conv(i, w.s.users)).collect();
    let peers = users::peers(&convs);
    {
        let mut m = w.ctx.model.lock().unwrap();
        m.convs = convs.clone();
        bench(n, "sync: keep_membership + keep_last_read", |_, t| {
            let mut fetched = convs.clone();
            t.run(|| {
                m.keep_membership(&mut fetched, 0);
                users::keep_last_read(&mut fetched, &m, 0);
            });
        });
        bench(n, "sync: read_elsewhere for every conversation", |_, t| {
            t.run(|| {
                for c in &convs {
                    m.read_elsewhere(&c.id, c.last_read.as_deref());
                }
            });
        });
        bench(n, "sync: apply_counts (every reconnect)", |_, t| {
            let count = |c: &ConversationRecord| ConversationCounts {
                id: c.id.clone(),
                has_unreads: c.unread,
                mention_count: c.mentions,
                latest: c.latest_ts.clone(),
                last_read: c.last_read.clone(),
            };
            let counts = Counts {
                channels: convs.iter().map(count).collect(),
                mpims: Vec::new(),
                ims: Vec::new(),
                threads: Default::default(),
            };
            t.run(|| m.apply_counts(&counts, 0));
        });
    }
    bench(n, "sync: replace_conversations (file)", |_, t| {
        let store = w.ctx.store.lock().unwrap();
        t.run(|| store.replace_conversations(&convs).unwrap());
    });
    bench(n, "sync: known_users(peers), all loaded", |_, t| {
        let ids = peers.iter().cloned().collect();
        t.run(|| w.ctx.known_users(ids).unwrap());
    });
    bench(n, "sync: store.users(peers) (cache read)", |_, t| {
        let store = w.ctx.store.lock().unwrap();
        drop(t.run(|| store.users(&peers).unwrap()));
    });
    bench(n, "per message: put_messages(1) (file)", |i, t| {
        let store = w.ctx.store.lock().unwrap();
        let rec = message(OTHER, 1_000_000 + i, w.s.users);
        t.run(|| {
            store
                .put_messages(OTHER, std::slice::from_ref(&rec))
                .unwrap()
        });
    });
    bench(n, "per message: put_conversations(1) (file)", |i, t| {
        let store = w.ctx.store.lock().unwrap();
        t.run(|| store.put_conversations(&convs[i..i + 1]).unwrap());
    });
}

/// Heap bytes the open channel's records and rows hold, and what stays after leaving it.
fn memory(s: Size) {
    println!(
        "{:<3}| struct sizes: MessageRecord {} B, MessageRow {} B",
        s.name,
        size_of::<MessageRecord>(),
        size_of::<crate::view::MessageRow>()
    );
    let store = Store::open_in_memory().unwrap();
    store
        .put_messages(
            OPEN,
            &(0..s.rows)
                .map(|i| message(OPEN, i, s.users))
                .collect::<Vec<_>>(),
        )
        .unwrap();
    let mut m = Model::default();
    for i in 0..s.users.min(200) {
        m.users.insert(uid(i), user(i));
    }
    m.self_id = Some(uid(0));
    m.open(OTHER.into(), Vec::new(), false);
    drop(m.view(TZ));
    let live = || LIVE.load(Relaxed);
    let start = live();
    let recs = store.latest_messages(OPEN, usize::MAX).unwrap();
    let records = live() - start;
    let text: usize = recs.iter().map(|r| r.text.len()).sum();
    m.open(OPEN.into(), recs, false);
    drop(m.view(TZ));
    let with_rows = live() - start;
    let view = m.view(TZ);
    let with_view = live() - start;
    drop(view);
    m.open(OTHER.into(), Vec::new(), false);
    drop(m.view(TZ));
    let left = live() - start;
    let rows = s.rows as i64;
    println!(
        "{:<3}| memory per row: record {} B, row {} B, one held ViewState adds {} B; text {} B; \
         {} KB still held after leaving",
        s.name,
        records / rows,
        (with_rows - records) / rows,
        (with_view - with_rows) / rows,
        text as i64 / rows,
        left / 1024
    );
}

#[test]
#[ignore]
fn core_costs_by_size() {
    let want = std::env::var("BENCH_SIZES").unwrap_or_else(|_| "S,M,L,Lc,Lu,Lr".into());
    for s in SIZES {
        if !want.split(',').any(|w| w == s.name) {
            continue;
        }
        println!(
            "== {}: {} conversations, {} users, {} rows",
            s.name, s.convs, s.users, s.rows
        );
        memory(s);
        let w = world(s);
        parts(&w);
        events(&w);
        sync_work(&w);
    }
}
