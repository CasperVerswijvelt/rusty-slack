//! Jumping to a message from a search result: the click, the centred row with its tint, the
//! thread of a reply, and the newer pages at the end of a jumped window. Headless, on demo data.

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{
    Command, DemoWorkspace, HighlightPane, SearchRow, SearchSort, SearchStatus, Source,
};

use crate::support;
use support::{press, wait};

const FRAME: f64 = 1.0 / 60.0;

fn runtime() -> Runtime<State> {
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(FRAME);
    rt
}

fn frames(rt: &mut Runtime<State>, seconds: f64) {
    for _ in 0..(seconds / FRAME).round() as usize {
        support::step(rt, FRAME);
    }
}

/// Cmd+G, the query, Enter, and the first page in.
fn search_for(rt: &mut Runtime<State>, query: &str) {
    press(rt, Key::Command('g'), Mods::CMD);
    press(rt, Key::Text(query.into()), Mods::NONE);
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "results", |s| {
        s.view_state()
            .search
            .as_ref()
            .is_some_and(|v| v.current().status == SearchStatus::Done)
    });
}

/// Picks "Newest" in the sort menu and waits for that page.
fn newest_first(rt: &mut Runtime<State>) {
    for key in ["search-sort", "search-sort-newest"] {
        frames(rt, 0.3);
        rt.click(key);
    }
    wait(rt, "newest first", |s| {
        s.view_state().search.as_ref().is_some_and(|v| {
            v.sort == SearchSort::Newest && v.current().status == SearchStatus::Done
        })
    });
}

fn results(rt: &Runtime<State>) -> Vec<SearchRow> {
    rt.state
        .view_state()
        .search
        .as_ref()
        .unwrap()
        .tabs
        .messages
        .rows
        .to_vec()
}

fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .map(|e| e.rect)
}

/// The message list's viewport of the channel pane. Its `rect`: it runs on under the composer box.
fn channel_list(rt: &Runtime<State>) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("message-list"))
        .map(|e| e.rect)
        .expect("the channel list")
}

/// The height the sticky day chip covers at the top of the message list.
const STUCK_CHIP: f32 = 2.5 + 36.0;

fn mid(r: [f32; 4]) -> f32 {
    r[1] + r[3] / 2.0
}

fn sent(rt: &Runtime<State>, f: impl Fn(&Command) -> bool) -> usize {
    rt.state.sent_commands().iter().filter(|c| f(c)).count()
}

/// Whether the element is drawn whole inside its scroll viewport.
fn on_screen(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .is_some_and(|e| (e.visible[3] - e.rect[3]).abs() < 0.5)
}

/// Scrolls the results until one that `want` shows whole, and returns it.
fn visible_result(rt: &mut Runtime<State>, want: impl Fn(&SearchRow) -> bool) -> SearchRow {
    for _ in 0..200 {
        let key = |r: &SearchRow| format!("{}-{}", r.channel_id, r.ts);
        if let Some(r) = results(rt)
            .into_iter()
            .find(|r| want(r) && on_screen(rt, &key(r)))
        {
            return r;
        }
        rt.wheel(600.0, 400.0, -200.0);
        rt.frame(FRAME);
    }
    panic!("no such result");
}

/// The oldest top-level result of the page, scrolled into view: a window with messages
/// before and after it.
fn oldest_top(rt: &mut Runtime<State>) -> SearchRow {
    let oldest = results(rt)
        .into_iter()
        .rev()
        .find(|r| !is_reply(r))
        .unwrap();
    visible_result(rt, |r| {
        r.ts == oldest.ts && r.channel_id == oldest.channel_id
    })
}

fn is_reply(r: &SearchRow) -> bool {
    r.thread_ts.as_ref().is_some_and(|t| *t != r.ts)
}

fn click_result(rt: &mut Runtime<State>, r: &SearchRow) {
    rt.click(&format!("{}-{}", r.channel_id, r.ts));
    rt.frame(FRAME);
}

fn jumped(r: &SearchRow) -> impl Fn(&State) -> bool {
    let (channel, ts) = (r.channel_id.clone(), r.ts.clone());
    move |s| {
        let v = s.view_state();
        v.search.is_none()
            && v.selected.as_deref() == Some(&channel)
            && v.messages.iter().any(|m| m.ts == ts)
            && v.highlight.is_some()
    }
}

#[test]
fn result_click_opens_channel_and_highlights() {
    let mut rt = runtime();
    // The target is in the conversation open at start: in a focused window a second of real
    // time there reads it, so a slow search would leave the jump no unread bar to clear.
    rt.window_focus(false);
    search_for(&mut rt, "the");
    // The oldest of the newest hits is in that conversation; by relevance it need not be.
    newest_first(&mut rt);
    let r = oldest_top(&mut rt);
    click_result(&mut rt, &r);
    assert_eq!(
        sent(
            &rt,
            |c| matches!(c, Command::JumpToMessage { channel, ts, .. }
            if *channel == r.channel_id && *ts == r.ts)
        ),
        1
    );
    assert_eq!(sent(&rt, |c| matches!(c, Command::CloseSearch)), 1);
    wait(&mut rt, "the jumped window", jumped(&r));
    let v = rt.state.view_state();
    assert_eq!(v.highlight, Some((r.channel_id.clone(), r.ts.clone())));
    assert!(rect(&rt, "search-pane").is_none(), "results closed");
    // The row is in the middle of what can be seen of the list, and tinted.
    let list = channel_list(&rt);
    let row = rect(&rt, &r.ts).expect("the row is built");
    // The unread bar, and under it the stuck day chip (its row: 2.5 inset, 36 tall), cover the
    // list's top and the composer box its end: the row is centred in what they leave.
    let bar = rect(&rt, "unread-bar").expect("the channel has unread above the window");
    let top = bar[3] + STUCK_CHIP;
    let composer = rect(&rt, "composer").expect("the composer box");
    let free = [list[0], list[1] + top, list[2], composer[1] - list[1] - top];
    let off = mid(row) - mid(free);
    assert!(
        off.abs() <= 1.5,
        "row centre {off} px off the centre of the free list"
    );
    assert!(rect(&rt, "flash").is_some(), "tinted");
}

#[test]
fn highlight_holds_then_fades_then_clears() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    let r = oldest_top(&mut rt);
    click_result(&mut rt, &r);
    support::wait_state(&mut rt.state, "the jumped window", jumped(&r));
    rt.invalidate();
    let opacity = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("flash"))
            .map(|e| e.opacity)
    };
    let cleared = |rt: &Runtime<State>| sent(rt, |c| matches!(c, Command::HighlightSeen { .. }));
    // Still whole well into the hold.
    frames(&mut rt, 1.3);
    assert_eq!(opacity(&rt), Some(1.0), "held");
    assert_eq!(cleared(&rt), 0);
    frames(&mut rt, 1.5);
    assert!(opacity(&rt).is_none_or(|o| o < 0.01), "faded");
    assert_eq!(cleared(&rt), 1, "core is told once");
}

#[test]
fn a_flashing_row_still_shows_hover() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    let r = oldest_top(&mut rt);
    click_result(&mut rt, &r);
    wait(&mut rt, "the jumped window", jumped(&r));
    // The alpha of what the hover draws over the tint.
    let lit = |rt: &Runtime<State>| {
        let layer = support::info(rt, "flash-hover").expect("a hover layer over the tint");
        layer.effective_fill.map_or(0.0, |c| c.a)
    };
    rt.pointer_move(1.0, 1.0);
    frames(&mut rt, 0.3);
    assert_eq!(lit(&rt), 0.0, "not hovered");
    support::hover(&mut rt, &r.ts);
    frames(&mut rt, 0.3);
    assert!(lit(&rt) > 0.0, "hovered");
    assert!(rect(&rt, "flash").is_some(), "still tinted");
}

#[test]
fn reply_result_opens_thread() {
    let mut rt = runtime();
    search_for(&mut rt, "is:thread");
    let r = visible_result(&mut rt, is_reply);
    click_result(&mut rt, &r);
    assert_eq!(
        sent(
            &rt,
            |c| matches!(c, Command::JumpToMessage { ts, thread_ts, .. }
            if *ts == r.ts && *thread_ts == r.thread_ts)
        ),
        1
    );
    wait(&mut rt, "the thread", |s| {
        let v = s.view_state();
        v.thread.as_ref().is_some_and(|t| !t.rows.is_empty()) && v.thread_highlight.is_some()
    });
    assert_eq!(
        rt.state.view_state().thread_highlight.as_deref(),
        Some(r.ts.as_str())
    );
    let row = rect(&rt, &format!("thread-{}", r.ts)).expect("the reply is built");
    let tint = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("flash"))
        .any(|e| e.rect[1] >= row[1] - 1.0 && e.rect[1] + e.rect[3] <= row[1] + row[3] + 1.0);
    assert!(tint, "the reply is tinted in the thread");
    // Each pane tells core when its own fade ended.
    frames(&mut rt, 3.0);
    let seen = |pane| {
        sent(
            &rt,
            |c| matches!(c, Command::HighlightSeen { pane: p } if *p == pane),
        )
    };
    assert_eq!(seen(HighlightPane::Channel), 1);
    assert_eq!(seen(HighlightPane::Thread), 1);
}

#[test]
fn closing_the_thread_during_the_hold_leaves_no_highlight() {
    let mut rt = runtime();
    search_for(&mut rt, "is:thread");
    let r = visible_result(&mut rt, is_reply);
    click_result(&mut rt, &r);
    wait(&mut rt, "the thread", |s| {
        let v = s.view_state();
        v.thread.as_ref().is_some_and(|t| !t.rows.is_empty()) && v.thread_highlight.is_some()
    });
    rt.click("thread-close");
    wait(&mut rt, "the thread to close", |s| {
        let v = s.view_state();
        v.thread.is_none() && v.thread_highlight.is_none()
    });
    // Opening it again from the channel does not flash the reply.
    let root = r.thread_ts.clone().unwrap();
    rt.click(&format!("replies-{root}"));
    wait(&mut rt, "the thread to open", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| !t.rows.is_empty())
    });
    assert_eq!(rt.state.view_state().thread_highlight, None);
    let row = rect(&rt, &format!("thread-{}", r.ts)).expect("the reply is built");
    let tinted = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() == Some("flash"))
        .any(|e| e.rect[1] >= row[1] - 1.0 && e.rect[1] + e.rect[3] <= row[1] + row[3] + 1.0);
    assert!(!tinted, "no tint on the reply");
}

#[test]
fn newer_messages_load_after_jump_without_jump() {
    let mut rt = runtime();
    search_for(&mut rt, "the");
    let r = oldest_top(&mut rt);
    click_result(&mut rt, &r);
    wait(&mut rt, "the jumped window", jumped(&r));
    assert!(rt.state.view_state().has_newer, "messages after the window");
    assert_eq!(sent(&rt, |c| matches!(c, Command::LoadNewer { .. })), 0);
    let before = rt.state.view_state().messages.len();
    // Scroll to the end of the window.
    for _ in 0..400 {
        if sent(&rt, |c| matches!(c, Command::LoadNewer { .. })) > 0 {
            break;
        }
        rt.wheel(600.0, 400.0, -400.0);
        rt.frame(FRAME);
    }
    assert_eq!(sent(&rt, |c| matches!(c, Command::LoadNewer { .. })), 1);
    // Whatever shows at the end now stays where it is when the page lands.
    let shown = |rt: &Runtime<State>| -> Vec<(String, f32)> {
        let list = channel_list(rt);
        let v = rt.state.view_state();
        v.messages
            .iter()
            .filter_map(|m| rect(rt, &m.ts).map(|r| (m.ts.clone(), r[1])))
            .filter(|(_, y)| *y >= list[1] && *y <= list[1] + list[3])
            .collect()
    };
    let at_end = shown(&rt);
    assert!(!at_end.is_empty());
    rt.state.settle_cores(std::time::Duration::from_secs(30));
    rt.update(|s, tx| s.wake_refresh(tx, false));
    assert!(rt.state.view_state().messages.len() > before, "no page");
    for frame in 0..30 {
        rt.frame(FRAME);
        let after = shown(&rt);
        for (ts, y) in &at_end {
            let now = after.iter().find(|(t, _)| t == ts).map(|(_, y)| *y);
            assert!(
                now.is_some_and(|n| (n - y).abs() <= 1.0),
                "frame {frame}: {ts} moved from {y} to {now:?}"
            );
        }
    }
    // Asked once for that page, however long the end shows.
    assert_eq!(sent(&rt, |c| matches!(c, Command::LoadNewer { .. })), 1);
}
