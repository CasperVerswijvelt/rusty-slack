//! What a very large workspace adds to `bench.rs`: the keystrokes, the views that walk every
//! conversation, a full sync and the memory held.

use super::data::{OPEN, T0, conv, emoji, fill, ts, uid, user};
use super::{LIVE, TZ, World, bench, load_cache, model};
use crate::autocomplete::{Autocomplete, FieldText, trigger};
use crate::custom_emoji::CustomEmoji;
use crate::model::Model;
use crate::sync::{Ctx, full, views};
use crate::views::{ViewKind, ViewStatus};
use crate::{BrowseChoices, MediaOptions, jump_results};
use slack_api::{ChannelInfo, Event};
use std::sync::atomic::Ordering::Relaxed;

pub(super) fn run(w: &World) {
    // The benches before this one left another conversation open.
    {
        let msgs = w
            .ctx
            .store
            .lock()
            .unwrap()
            .latest_messages(OPEN, usize::MAX);
        let mut m = w.ctx.model.lock().unwrap();
        m.open(OPEN.into(), msgs.unwrap(), false);
    }
    w.ctx.publish();
    keystrokes(w);
    changes(w);
    unreads(w);
    browser(w);
    full_sync(w);
    held(w);
}

fn keystrokes(w: &World) {
    let n = w.s.name;
    let view = w.core.view();
    for (name, text) in [("#", "hi #proj"), (":", "hi :team"), ("@", "hi @person1")] {
        let field = FieldText {
            text: text.into(),
            caret: text.len(),
            in_code: false,
        };
        bench(n, &format!("keystroke: {name} autocomplete"), |_, t| {
            let mut ac = Autocomplete::new(OPEN);
            t.run(|| ac.update(trigger(&field), &view.autocomplete));
        });
    }
    bench(n, "Cmd+K: jump_items (one clone per call)", |_, t| {
        drop(t.run(|| view.jump_items()));
    });
    let items = view.jump_items();
    for query in ["p", "project", "person12"] {
        bench(n, &format!("Cmd+K: jump_results \"{query}\""), |_, t| {
            drop(t.run(|| jump_results(query, &items, &view.recents, 10)));
        });
    }
}

fn changes(w: &World) {
    let _rt = w.rt.enter();
    w.event("reaction on a message in view", |i| Event::ReactionAdded {
        channel: OPEN.into(),
        ts: ts(w.s.rows - 1 - i % 50),
        name: "tada".into(),
        user: uid(1),
    });
    let n = w.s.name;
    let pairs = emoji(w.s.emoji);
    bench(n, "emoji set changed: build and apply", |i, t| {
        let mut pairs = pairs.clone();
        pairs.push((format!("new-{i}"), "alias:team-emoji-00001".into()));
        t.run(|| {
            let set = CustomEmoji::from_pairs(pairs);
            w.ctx.model.lock().unwrap().set_emoji(set);
        });
        w.ctx.publish();
    });
    bench(n, "emoji set changed: publish after", |i, t| {
        let mut pairs = pairs.clone();
        pairs.push((format!("more-{i}"), "alias:team-emoji-00001".into()));
        let set = CustomEmoji::from_pairs(pairs);
        w.ctx.model.lock().unwrap().set_emoji(set);
        t.run(|| w.ctx.publish());
    });
}

/// Opening Unreads as the command does it, its groups filled from memory instead of Slack.
fn unreads(w: &World) {
    let n = w.s.name;
    bench(n, "Unreads: choose the groups", |_, t| {
        let mut m = w.ctx.model.lock().unwrap();
        t.run(|| drop(views::regroup(&mut m, false)));
    });
    let fill_groups = |m: &mut Model| {
        for g in &mut m.views.unreads {
            let msgs = (0..5).map(|i| super::message(&g.channel, i, w.s.users));
            g.msgs.set(msgs.collect());
            g.state = ViewStatus::Ready;
        }
        m.views.touch();
    };
    w.ctx.model.lock().unwrap().views.shown = Some(ViewKind::Unreads);
    bench(n, "Unreads: first publish with its rows", |_, t| {
        {
            let mut m = w.ctx.model.lock().unwrap();
            drop(views::regroup(&mut m, false));
            fill_groups(&mut m);
        }
        t.run(|| w.ctx.publish());
    });
    let shown = w.core.view();
    let groups = shown.view.as_ref().map_or(0, |v| v.unreads().len());
    println!("{n:<4}| Unreads shows {groups} groups");
    bench(n, "Unreads open: publish, nothing changed", |_, t| {
        t.run(|| w.ctx.publish());
    });
    w.ctx.model.lock().unwrap().views.shown = None;
    w.ctx.publish();
}

fn channels(n: usize) -> Vec<ChannelInfo> {
    (0..n)
        .map(|i| ChannelInfo {
            id: format!("C{i:06}"),
            name: format!("project-{i}-updates"),
            is_private: false,
            is_archived: false,
            is_member: false,
            num_members: Some((i % 500) as u32),
            topic: (i % 3 == 0).then(|| "What this invented channel is about".into()),
            purpose: None,
            created: Some(T0 + i as i64),
        })
        .collect()
}

fn browser(w: &World) {
    let n = w.s.name;
    let list = channels(w.s.browser);
    let m = w.ctx.model.lock().unwrap();
    let joined = crate::channels::joined_names(&m.convs);
    for (name, query) in [("open (no query)", ""), ("key in the field", "proj")] {
        bench(n, &format!("browser: {name}"), |_, t| {
            t.run(|| {
                let rows =
                    crate::channels::browser_rows(&list, query, &joined, BrowseChoices::default());
                // The core keeps the rows and hands the view a copy.
                (rows.clone(), rows)
            });
        });
    }
}

/// `sync::full` against a source holding this workspace, less what the source takes to answer.
fn full_sync(w: &World) {
    let n = w.s.name;
    let s = w.s;
    let mut data = crate::demo::build_for(crate::DemoWorkspace::Main);
    data.convs = (0..s.convs).map(|i| conv(i, s)).collect();
    data.users = (0..s.users).map(user).collect();
    let mut me = user(0);
    me.id = data.profile.self_id().into();
    data.users.push(me);
    data.messages = Vec::new();
    let source = crate::demo::DemoSource::new(&data, false, TZ);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite");
    let store = fill(&path, s);
    let mut m = model(&store, s);
    let (core, _rx) = crate::sync::Core::new(m.view(TZ), MediaOptions::default(), || {});
    let ctx = Ctx::new(store, m, source, core.shared.clone(), TZ);
    bench(n, "full sync: the source's answers alone", |_, t| {
        use crate::source::SlackSource;
        t.run(|| {
            w.rt.block_on(async {
                drop(ctx.source.user_boot().await.unwrap());
                drop(ctx.source.counts().await.unwrap());
            })
        });
    });
    bench(n, "full sync: apply, answers and publishes", |_, t| {
        t.run(|| w.rt.block_on(full::sync(ctx.clone(), false)));
    });
}

/// Heap bytes the loaded model and one view of it hold.
fn held(w: &World) {
    let dir = tempfile::tempdir().unwrap();
    let store = fill(&dir.path().join("cache.sqlite"), w.s);
    let live = || LIVE.load(Relaxed);
    let start = live();
    let mut m = load_cache(&store);
    let loaded = live() - start;
    let view = m.view(TZ);
    let with_view = live() - start;
    drop(view);
    println!(
        "{:<4}| memory held: loaded model {} KB, with one view {} KB",
        w.s.name,
        loaded / 1024,
        with_view / 1024
    );
}
