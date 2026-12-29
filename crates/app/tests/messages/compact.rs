//! The compact message layout, picked in Preferences. Headless, on demo data.

use crate::support;
use rune::{ElementInfo, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Doc, MessageLayout, MessageRow, Span, ViewBody, ViewStatus};
use std::sync::Arc;
use support::{demo_state, hover, info, launch, pointer_away, press, settle, step, wait};

const LIST: &str = "message-list";

/// A press that does not settle first: `Runtime::click` does, and a list scrolled away from its
/// end would glide home.
fn tap(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    step(rt, 1.0 / 60.0);
}

/// Picks `layout` in Preferences and closes them again.
pub(crate) fn pick(rt: &mut Runtime<State>, layout: MessageLayout) {
    let key = match layout {
        MessageLayout::Clean => "prefs-layout-clean",
        MessageLayout::Compact => "prefs-layout-compact",
    };
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    tap(rt, "prefs-nav-messages");
    settle(rt);
    tap(rt, key);
    settle(rt);
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

fn rows(rt: &Runtime<State>) -> &[Arc<MessageRow>] {
    &rt.state.view_state().messages
}

/// The elements on screen inside the channel's row of message `ts`.
fn in_row(rt: &Runtime<State>, ts: &str) -> Vec<ElementInfo> {
    let line = info(rt, &format!("line-{ts}")).expect("the row");
    let inside = format!("{}/", line.path);
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside))
        .collect()
}

fn with_text(rt: &Runtime<State>, ts: &str, f: impl Fn(&str) -> bool) -> Option<ElementInfo> {
    in_row(rt, ts)
        .into_iter()
        .find(|e| e.text.as_deref().is_some_and(&f))
}

/// The newest message with plain text whose row shows and which starts a group, or follows one.
fn shown(rt: &Runtime<State>, header: bool) -> Arc<MessageRow> {
    rows(rt)
        .iter()
        .rev()
        .find(|m| {
            m.show_header == header
                && matches!(m.spans.first(), Some(Span::Text { .. }))
                && info(rt, &format!("line-{}", m.ts)).is_some()
        })
        .expect("such a message shows")
        .clone()
}

fn compact() -> Runtime<State> {
    let mut rt = launch(demo_state(), true);
    settle(&mut rt);
    pick(&mut rt, MessageLayout::Compact);
    rt
}

fn mid_y(e: &ElementInfo) -> f32 {
    e.rect[1] + e.rect[3] / 2.0
}

#[test]
fn compact_row_has_time_then_name_then_text_on_one_line() {
    let rt = compact();
    let m = shown(&rt, true);
    let time = with_text(&rt, &m.ts, |t| t == m.time_label).expect("the time");
    let body =
        with_text(&rt, &m.ts, |t| t.starts_with(&format!("{} ", m.author))).expect("name and text");
    let Some(Span::Text { text, .. }) = m.spans.first() else {
        unreachable!()
    };
    let text = text.lines().next().unwrap_or_default();
    assert!(body.text.as_deref().unwrap().contains(text), "one element");
    assert!(time.rect[0] + time.rect[2] <= body.rect[0], "time first");
    // Level with the first line of the text.
    let first_line = body.rect[1] + 25.0 / 2.0;
    assert!((mid_y(&time) - first_line).abs() < 3.0, "{time:?} {body:?}");
    assert!(info(&rt, &format!("author-{}", m.ts)).is_none());
}

#[test]
fn follow_up_has_no_name() {
    let mut rt = compact();
    let head = shown(&rt, true);
    let m = shown(&rt, false);
    assert!(with_text(&rt, &m.ts, |t| t.starts_with(&m.author)).is_none());
    assert!(with_text(&rt, &m.ts, |t| t == m.time_label).is_none());
    let body = |rt: &Runtime<State>| {
        let Some(Span::Text { text, .. }) = m.spans.first() else {
            unreachable!()
        };
        with_text(rt, &m.ts, |t| t.starts_with(text.as_str()))
            .expect("the text")
            .rect
    };
    let before = body(&rt);
    let start = with_text(&rt, &head.ts, |t| t.starts_with(&head.author)).unwrap();
    assert!((before[0] - start.rect[0]).abs() < 0.5, "one content edge");
    hover(&mut rt, &format!("line-{}", m.ts));
    settle(&mut rt);
    let time = with_text(&rt, &m.ts, |t| t == m.time_label).expect("the time on hover");
    assert!(time.rect[0] + time.rect[2] <= before[0]);
    assert_eq!(body(&rt), before, "nothing moves");
}

#[test]
fn code_first_message_puts_name_on_its_own_line() {
    let mut rt = compact();
    let ts = shown(&rt, true).ts.clone();
    rt.state.edit_view(|v| {
        let m = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
        Arc::make_mut(m).spans = vec![Span::CodeBlock("cargo build".into())];
    });
    rt.invalidate();
    settle(&mut rt);
    let author = rows(&rt)
        .iter()
        .find(|m| m.ts == ts)
        .unwrap()
        .author
        .clone();
    let name = with_text(&rt, &ts, |t| t == author).expect("the name alone");
    let code = with_text(&rt, &ts, |t| t == "cargo build").expect("the code");
    assert!(name.rect[1] + name.rect[3] <= code.rect[1]);
}

/// The first message row of list `list` (its lines keyed `prefix`) whose top is in sight.
fn top_row(rt: &Runtime<State>, list: &str, prefix: &str) -> ElementInfo {
    let viewport = info(rt, list).expect("the list");
    let inside = format!("{}/", viewport.path);
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside) && e.rect[1] >= viewport.rect[1])
        .filter(|e| e.key.as_ref().is_some_and(|k| k.starts_with(prefix)))
        .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .expect("a row that shows")
}

fn top(rt: &Runtime<State>, list: &str, prefix: &str) -> (String, f32) {
    let row = top_row(rt, list, prefix);
    (row.key.unwrap(), row.rect[1])
}

fn y(rt: &Runtime<State>, key: &str) -> f32 {
    info(rt, key).unwrap_or_else(|| panic!("{key} gone")).rect[1]
}

/// A long channel with a thread open in a short window, so that both lists scroll. Returns the
/// thread list's key.
fn with_thread() -> (Runtime<State>, String) {
    let mut rt = launch(demo_state(), false);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    wait(&mut rt, "the bookmarks", |s| {
        !s.view_state().bookmarks.is_empty()
    });
    let root = rows(&rt)
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.rows.len() > 1)
    });
    rt.set_viewport((1200.0, 420.0), 1.0);
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    settle(&mut rt);
    let thread = format!("thread-list-{root}");
    (rt, thread)
}

/// Scrolls the list up by `by` with the wheel, as a reader does.
fn scroll_up(rt: &mut Runtime<State>, list: &str, by: f32) {
    let r = info(rt, list).expect("the list").rect;
    rt.wheel(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, by);
    settle(rt);
    let max = rt.scroll_max_f64(list).expect("it scrolls").1;
    let offset = rt.scroll_offset_f64(list).unwrap().1;
    assert!(
        max - offset > 50.0,
        "{list} did not scroll up: {offset} of {max}"
    );
}

#[test]
fn switching_layout_keeps_the_top_message() {
    let (mut rt, thread) = with_thread();
    // Far enough from both ends that either layout can hold the row.
    scroll_up(&mut rt, LIST, 350.0);
    scroll_up(&mut rt, &thread, 120.0);
    for layout in [MessageLayout::Compact, MessageLayout::Clean] {
        let (channel, at) = top(&rt, LIST, "line-");
        let (reply, reply_at) = top(&rt, &thread, "thread-line-");
        pick(&mut rt, layout);
        assert!(
            (y(&rt, &channel) - at).abs() <= 1.0,
            "{layout:?}: channel {at} to {}",
            y(&rt, &channel)
        );
        assert!(
            (y(&rt, &reply) - reply_at).abs() <= 1.0,
            "{layout:?}: thread {reply_at} to {}",
            y(&rt, &reply)
        );
    }
}

/// The Threads view repeats its threads as other conversations', so that it scrolls well: their
/// messages have the same ts.
fn more_threads(rt: &mut Runtime<State>) {
    let mut v = rt.state.view_state().clone();
    let mut data = (**v.view.as_ref().unwrap()).clone();
    let ViewBody::Threads(list) = &mut data.body else {
        return;
    };
    let items = list.items.clone();
    for n in 0..3 {
        list.items.extend(items.iter().cloned().map(|mut item| {
            item.channel = format!("{}-{n}", item.channel);
            item
        }));
    }
    v.view = Some(Arc::new(data));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
}

/// Unreads and Threads draw their messages in the layout too.
#[test]
fn switching_layout_keeps_the_top_message_of_a_view() {
    let shift = Mods {
        shift: true,
        ..Mods::CMD
    };
    for (key, by) in [('a', 260.0), ('a', 600.0), ('t', 150.0), ('t', 900.0)] {
        let mut rt = launch(demo_state(), true);
        // The launch channel is marked read after a delay, and then leaves Unreads: before
        // the view opens, so the list is the same on any machine.
        wait(&mut rt, "the launch channel read", |s| {
            let v = s.view_state();
            let mut rows = v.sections.iter().flat_map(|x| &x.rows);
            rows.any(|r| Some(&r.id) == v.selected.as_ref() && !r.unread)
        });
        press(&mut rt, Key::Command(key), shift);
        wait(&mut rt, "the view", |s| {
            s.view_state().view.as_ref().is_some_and(|d| {
                let groups = d.unreads();
                d.threads().is_some_and(|t| !t.items.is_empty())
                    || groups.len() > 2 && groups.iter().all(|g| g.state == ViewStatus::Ready)
            })
        });
        more_threads(&mut rt);
        rt.set_viewport((1200.0, 420.0), 1.0);
        rt.frame(1.0 / 60.0);
        settle(&mut rt);
        let r = info(&rt, "list").expect("the view's list").rect;
        rt.wheel(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, -by);
        settle(&mut rt);
        assert_eq!(rt.scroll_offset_f64("list").unwrap().1, f64::from(by));
        // A card's rows are keyed as their pane's.
        let line = if key == 't' { "card-line-" } else { "line-" };
        for layout in [MessageLayout::Compact, MessageLayout::Clean] {
            let before = top_row(&rt, "list", line);
            pick(&mut rt, layout);
            let now = rt.elements().into_iter().find(|e| e.path == before.path);
            let (at, now) = (before.rect[1], now.expect("the message").rect[1]);
            assert!(
                (now - at).abs() <= 1.0,
                "{key} {by} {layout:?}: {at} to {now}"
            );
        }
    }
}

#[test]
fn switching_at_the_bottom_stays_at_the_bottom() {
    let (mut rt, thread) = with_thread();
    for layout in [MessageLayout::Compact, MessageLayout::Clean] {
        pick(&mut rt, layout);
        for list in [LIST, thread.as_str()] {
            let max = rt.scroll_max_f64(list).unwrap().1;
            let offset = rt.scroll_offset_f64(list).unwrap().1;
            assert!(
                (max - offset).abs() < 1.0,
                "{layout:?} {list}: {offset} of {max}"
            );
        }
    }
}

#[test]
fn edit_box_opens_and_saves_in_compact() {
    let mut rt = compact();
    let ts = shown(&rt, true).ts.clone();
    rt.state.edit_view(|v| {
        let m = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
        let m = Arc::make_mut(m);
        m.is_own = true;
        m.edit_text = Some("my words".into());
        m.edit_doc = Some(Doc::from_mrkdwn("my words"));
        v.last_own_ts = Some(ts.clone());
    });
    rt.invalidate();
    settle(&mut rt);
    let author = rows(&rt)
        .iter()
        .find(|m| m.ts == ts)
        .unwrap()
        .author
        .clone();
    press(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(ts.as_str()));
    assert!(info(&rt, "edit-input").is_some());
    assert!(
        with_text(&rt, &ts, |t| t.starts_with(&author)).is_none(),
        "no name"
    );
    press(&mut rt, Key::Text("!".into()), Mods::NONE);
    tap(&mut rt, "edit-save");
    wait(&mut rt, "the box to close", |s| s.editing().is_none());
    assert!(
        rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, slack_core::Command::EditDoc { .. }))
    );
}

/// How far above its row the toolbar of message `ts` sits.
fn rise(rt: &Runtime<State>, ts: &str) -> f32 {
    y(rt, &format!("line-{ts}")) - y(rt, &format!("actions-{ts}"))
}

/// Also after going up past the list's top. The picker opened with R takes the focus: the
/// toolbar stays.
#[test]
fn a_focused_row_has_its_toolbar_where_a_hovered_one_has_it() {
    let mut rt = compact();
    for up in [0, 3, 11, 25] {
        press(
            &mut rt,
            Key::Up,
            Mods {
                shift: true,
                ..Mods::NONE
            },
        );
        for _ in 0..up {
            press(&mut rt, Key::Up, Mods::NONE);
        }
        settle(&mut rt);
        let ts = rt.state.focused_message().expect("a message").to_string();
        let focused = rise(&rt, &ts);
        press(&mut rt, Key::Text("r".into()), Mods::NONE);
        settle(&mut rt);
        assert_eq!(rt.state.picker_message(), Some(ts.as_str()));
        assert_eq!(rise(&rt, &ts), focused, "{up}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
        assert_eq!(rt.state.focused_message(), None);
        hover(&mut rt, &format!("line-{ts}"));
        settle(&mut rt);
        let hovered = rise(&rt, &ts);
        assert!((focused - hovered).abs() < 1.0, "{up}: {focused} {hovered}");
        pointer_away(&mut rt);
    }
}

/// A row with the keyboard focus follows the scroll too, hovered or not: at the list's top its
/// toolbar goes below it, and back above once there is room again. Past either edge the toolbar
/// is gone with its row.
#[test]
fn a_focused_row_scrolled_to_the_top_keeps_its_toolbar_in_sight() {
    for hovered in [false, true] {
        let mut rt = compact();
        press(
            &mut rt,
            Key::Up,
            Mods {
                shift: true,
                ..Mods::NONE
            },
        );
        for _ in 0..25 {
            press(&mut rt, Key::Up, Mods::NONE);
        }
        settle(&mut rt);
        let ts = rt.state.focused_message().expect("a message").to_string();
        let list = info(&rt, LIST).expect("the list").rect;
        let line = |rt: &Runtime<State>| info(rt, &format!("line-{ts}")).expect("the row").rect;
        let start = line(&rt)[1];
        // The unread bar lies over the list's top.
        let top = info(&rt, "unread-bar").map_or(list[1], |b| b.rect[1] + b.rect[3]);
        for to in [top + 2.0, start] {
            let by = line(&rt)[1] - to;
            rt.wheel(500.0, list[1] + list[3] / 2.0, -by);
            settle(&mut rt);
            let row = line(&rt);
            if hovered {
                rt.pointer_move(500.0, row[1] + row[3] / 2.0);
            } else {
                pointer_away(&mut rt);
            }
            settle(&mut rt);
            settle(&mut rt);
            assert_eq!(rt.state.focused_message(), Some(ts.as_str()));
            let bar = info(&rt, &format!("actions-{ts}")).expect("its toolbar");
            let [_, top, _, height] = bar.rect;
            assert!(top >= list[1] - 0.5, "{hovered} {to}: {top} over {list:?}");
            let above = top + height <= row[1] + 1.5;
            assert_eq!(above, to == start, "{hovered}: {:?} {row:?}", bar.rect);
            assert!(
                above || top >= row[1] + row[3] - 1.5,
                "{hovered}: {:?} hides {row:?}",
                bar.rect
            );
        }
        pointer_away(&mut rt);
        settle(&mut rt);
        let scroll = |rt: &mut Runtime<State>, by: f32| {
            rt.wheel(500.0, list[1] + list[3] / 2.0, -by);
            settle(rt);
            settle(rt);
        };
        let bar = |rt: &Runtime<State>| info(rt, &format!("actions-{ts}"));
        // Just above the list's top and just below its bottom.
        for to in [list[1] - line(&rt)[3] - 2.0, list[1] + list[3]] {
            let by = line(&rt)[1] - to;
            scroll(&mut rt, by);
            assert!(bar(&rt).is_none(), "{hovered} {to}: {:?}", bar(&rt));
            let by = line(&rt)[1] - start;
            scroll(&mut rt, by);
            assert!(bar(&rt).is_some(), "{hovered} {to}: it comes back");
        }
    }
}

/// How many views each of a few wheel steps runs while message 25 up from the end is just past
/// an edge of the list, with the keyboard focus or without.
fn views_run_past_an_edge(focused: bool, above: bool) -> Vec<u64> {
    let mut rt = compact();
    press(
        &mut rt,
        Key::Up,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    for _ in 0..25 {
        press(&mut rt, Key::Up, Mods::NONE);
    }
    settle(&mut rt);
    let ts = rt.state.focused_message().expect("a message").to_string();
    if !focused {
        press(&mut rt, Key::Escape, Mods::NONE);
    }
    pointer_away(&mut rt);
    settle(&mut rt);
    let list = info(&rt, LIST).expect("the list").rect;
    let line = |rt: &Runtime<State>| info(rt, &format!("line-{ts}")).expect("the row").rect;
    let (to, on) = if above {
        (list[1] - line(&rt)[3] - 2.0, 7.0)
    } else {
        (list[1] + list[3], -7.0)
    };
    let by = line(&rt)[1] - to;
    rt.wheel(500.0, list[1] + list[3] / 2.0, -by);
    settle(&mut rt);
    settle(&mut rt);
    // A frame a step, as a wheel turns: hover waits for the scroll to end.
    (0..6)
        .map(|_| {
            let (at, before) = (line(&rt)[1], rt.stats.rebuilds);
            rt.wheel(500.0, list[1] + list[3] / 2.0, -on);
            rt.frame(1.0 / 60.0);
            assert!((line(&rt)[1] - (at - on)).abs() < 1.0, "no scroll");
            rt.stats.rebuilds - before
        })
        .collect()
}

#[test]
fn a_focused_row_out_of_sight_costs_a_scroll_no_view_run() {
    for above in [true, false] {
        let (with, without) = (
            views_run_past_an_edge(true, above),
            views_run_past_an_edge(false, above),
        );
        assert_eq!(with, without, "above: {above}");
    }
}

/// The row whose line is at height `y`.
fn row_at(rt: &Runtime<State>, y: f32) -> Option<(String, [f32; 4])> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.rect[1] <= y && y < e.rect[1] + e.rect[3])
        .find_map(|e| Some((e.key?.strip_prefix("line-")?.to_string(), e.rect)))
}

/// The pointer stays near the top of the list while it scrolls under it: the row there has its
/// toolbar, in sight and clear of its text, also while the same row moves on.
#[test]
fn a_scroll_under_a_still_pointer_keeps_the_toolbar_off_the_text() {
    let mut rt = compact();
    let list = info(&rt, LIST).expect("the list").rect;
    // Left of the day chip stuck in the middle.
    let (x, y) = (500.0, list[1] + 95.0);
    rt.pointer_move(x, y);
    settle(&mut rt);
    let (mut below, mut above) = (0, 0);
    for step in 0..60 {
        rt.wheel(x, y, 7.0);
        settle(&mut rt);
        settle(&mut rt);
        let Some((ts, row)) = row_at(&rt, y) else {
            continue;
        };
        let Some(bar) = info(&rt, &format!("actions-{ts}")) else {
            continue;
        };
        let [_, top, _, height] = bar.rect;
        assert!(top >= list[1] - 0.5, "{step}: over the list's top, {top}");
        if top + height <= row[1] + 1.5 {
            above += 1;
        } else {
            assert!(
                top >= row[1] + row[3] - 1.5,
                "{step}: {:?} hides {row:?}",
                bar.rect
            );
            below += 1;
        }
    }
    assert!(above > 5 && below > 5, "{above} above, {below} below");
}

/// A toolbar below its row lies over the next one: the pointer on it, its rim too, stays on its
/// row.
#[test]
fn a_toolbar_below_its_row_takes_the_pointer() {
    let mut rt = compact();
    let list = info(&rt, LIST).expect("the list").rect;
    let y = list[1] + 45.0;
    rt.pointer_move(500.0, y);
    settle(&mut rt);
    let found = (0..60).find_map(|_| {
        rt.wheel(500.0, y, 7.0);
        settle(&mut rt);
        settle(&mut rt);
        let (ts, row) = row_at(&rt, y)?;
        let bar = info(&rt, &format!("actions-{ts}"))?.rect;
        (bar[1] > row[1] && row[3] < 40.0).then_some((ts, bar))
    });
    let (ts, bar) = found.expect("a row with its toolbar below");
    let under = row_at(&rt, bar[1] + bar[3] - 2.0).expect("the next row").0;
    assert_ne!(under, ts);
    rt.pointer_move(bar[0] + bar[2] / 2.0, bar[1] + bar[3] - 2.0);
    settle(&mut rt);
    let shown = |ts: &str| info(&rt, &format!("actions-{ts}")).map(|e| (e.rect, e.opacity));
    assert_eq!(shown(&ts), Some((bar, 1.0)));
    assert!(shown(&under).is_none_or(|(_, opacity)| opacity == 0.0));
}

/// Compact rows have no avatar: the name in front of the text opens the card.
#[test]
fn the_name_opens_the_profile_card_in_compact() {
    let mut rt = compact();
    let m = shown(&rt, true);
    let id = m.author_id.clone().expect("a person");
    assert!(info(&rt, &format!("author-avatar-{}", m.ts)).is_none());
    rt.click(&slack_core::user_link(&id));
    wait(&mut rt, "the card", |s| {
        s.view_state()
            .profile
            .as_ref()
            .is_some_and(|p| p.user_id == id)
    });
    settle(&mut rt);
    assert!(info(&rt, "profile-popover").is_some());
}

#[test]
fn a_group_mention_in_a_compact_row_opens_the_group() {
    let mut rt = compact();
    let ts = shown(&rt, true).ts.clone();
    rt.state.edit_view(|v| {
        let m = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
        Arc::make_mut(m).spans = vec![Span::GroupMention {
            id: "SDEMODSN".into(),
            name: "design".into(),
            is_self: false,
            style: Default::default(),
        }];
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(with_text(&rt, &ts, |t| t.ends_with(" @design")).is_some());
    rt.click(&slack_core::group_link("SDEMODSN"));
    wait(&mut rt, "the group", |s| s.view_state().group.is_some());
}
