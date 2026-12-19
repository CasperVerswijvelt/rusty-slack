//! Read state, the "New" divider, older history and the connection banner. Headless, on demo data.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, DemoWorkspace, Source};
use std::time::{Duration, Instant};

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
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

/// Takes `Core`'s publishes until `done` holds.
fn wait(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(&rt.state) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

fn open(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    let id = id.to_string();
    wait(rt, "the channel", move |s| {
        s.view_state().selected.as_deref() == Some(id.as_str())
    });
    settle(rt);
}

fn info(rt: &Runtime<State>, k: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

fn count(rt: &Runtime<State>, f: impl Fn(&Command) -> bool) -> usize {
    let all = rt.state.sent_commands().iter().chain(rt.state.sent_reads());
    all.filter(|c| f(c)).count()
}

fn is_viewed(c: &Command) -> bool {
    matches!(c, Command::ViewedLatest { .. })
}

fn is_away(c: &Command) -> bool {
    matches!(c, Command::ScrolledAway { .. })
}

fn is_mark(c: &Command) -> bool {
    matches!(c, Command::MarkRead { .. })
}

fn is_older(c: &Command) -> bool {
    matches!(c, Command::LoadOlder)
}

#[test]
fn esc_marks_conversation_read() {
    let mut rt = runtime();
    let channel = rt.state.view_state().selected.clone().unwrap();

    // Text in the focused composer: Esc is not ours.
    key(&mut rt, Key::Text("draft".into()));
    key(&mut rt, Key::Escape);
    assert_eq!(count(&rt, is_mark), 0);

    // An empty composer counts as not typing.
    key(&mut rt, Key::End);
    for _ in 0..5 {
        key(&mut rt, Key::Backspace);
    }
    assert_eq!(rt.state.composer_text(), "");
    key(&mut rt, Key::Escape);
    let marks: Vec<_> = rt
        .state
        .sent_commands()
        .iter()
        .filter(|c| is_mark(c))
        .collect();
    assert_eq!(marks, vec![&Command::MarkRead { channel }]);
}

#[test]
fn esc_closes_an_open_menu_without_marking_read() {
    let mut rt = runtime();
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = std::sync::Arc::make_mut(v.messages.last_mut().unwrap());
        m.is_own = true;
        m.edit_text = Some("mine".into());
        ts = m.ts.clone();
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    let r = info(&rt, &ts).expect("row").rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    rt.click(&format!("more-{ts}"));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.overlay_open());
    key(&mut rt, Key::Escape);
    assert!(!rt.state.overlay_open());
    assert_eq!(count(&rt, is_mark), 0);
}

#[test]
fn reaching_bottom_reports_viewed_latest() {
    let mut rt = runtime();
    settle(&mut rt);
    // Open at the bottom: reported once, not per frame.
    assert_eq!(count(&rt, is_viewed), 1, "{:?}", rt.state.sent_reads());
    assert_eq!(count(&rt, is_away), 0);

    for _ in 0..10 {
        rt.wheel(600.0, 300.0, 120.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(count(&rt, is_away), 1);
    assert_eq!(count(&rt, is_viewed), 1);

    for _ in 0..200 {
        rt.wheel(600.0, 300.0, -400.0);
        rt.frame(1.0 / 60.0);
    }
    settle(&mut rt);
    assert_eq!(count(&rt, is_away), 1);
    assert_eq!(count(&rt, is_viewed), 2);
}

#[test]
fn an_unfocused_window_does_not_report_viewed() {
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
    rt.window_focus(false);
    rt.frame(0.0);
    settle(&mut rt);
    assert_eq!(count(&rt, is_viewed), 0, "{:?}", rt.state.sent_reads());
    rt.window_focus(true);
    settle(&mut rt);
    assert_eq!(count(&rt, is_viewed), 1);
}

#[test]
fn new_divider_shows_above_first_unread() {
    let mut rt = runtime();
    open(&mut rt, "CDEMOENG");
    let rows = rt.state.view_state().messages.clone();
    let i = rows
        .iter()
        .position(|m| m.new_divider)
        .expect("a divider row");
    assert!(i > 0);
    assert_eq!(rows.iter().filter(|m| m.new_divider).count(), 1);
    let divider = info(&rt, "new-divider").expect("divider drawn");
    let first = info(&rt, &rows[i].ts).expect("first unread drawn");
    let before = info(&rt, &rows[i - 1].ts).expect("row before drawn");
    let (d, f, b) = (divider.rect, first.rect, before.rect);
    // The first unread message's item starts with the divider, under the previous message.
    assert!(d[1] >= b[1] + b[3] - 1.0, "below the previous message");
    assert!(
        d[1] >= f[1] - 1.0 && d[1] + d[3] <= f[1] + f[3],
        "inside the unread item"
    );
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.text.as_deref() == Some("New")),
        "labelled New"
    );
}

#[test]
fn scrolling_to_top_loads_older_and_keeps_position() {
    let mut rt = runtime();
    open(&mut rt, "CDEMOGEN");
    assert!(rt.state.view_state().has_older);
    let n = rt.state.view_state().messages.len();
    assert_eq!(count(&rt, is_older), 0);

    for _ in 0..400 {
        rt.wheel(600.0, 300.0, 400.0);
        rt.frame(1.0 / 60.0);
        if count(&rt, is_older) > 0 {
            break;
        }
    }
    settle(&mut rt);
    // Once per page, however long it stays near the top.
    assert_eq!(count(&rt, is_older), 1);

    let msgs = rt.state.view_state().messages.clone();
    let probe = msgs
        .iter()
        .find_map(|m| {
            info(&rt, &m.ts)
                .filter(|e| e.rect[1] > 200.0)
                .map(|e| (m.ts.clone(), e.rect[1]))
        })
        .expect("a visible message");
    wait(&mut rt, "older rows", move |s| {
        s.view_state().messages.len() > n
    });
    settle(&mut rt);
    let after = info(&rt, &probe.0).expect("same message still drawn").rect[1];
    assert!(
        (after - probe.1).abs() <= 1.0,
        "message moved from {} to {after}",
        probe.1
    );
    assert_eq!(count(&rt, is_older), 1);
}

#[test]
fn connecting_banner_follows_state() {
    let mut rt = runtime();
    assert!(info(&rt, "banner-connecting").is_none());
    rt.state.edit_view(|v| v.connecting_banner = true);
    rt.invalidate();
    settle(&mut rt);
    assert!(info(&rt, "banner-connecting").is_some());
    assert!(
        rt.elements()
            .into_iter()
            .any(|e| e.text.as_deref() == Some("Connecting to Slack"))
    );
    assert!(info(&rt, "banner-connecting-retry").is_none(), "no button");
    rt.state.edit_view(|v| v.connecting_banner = false);
    rt.invalidate();
    settle(&mut rt);
    assert!(info(&rt, "banner-connecting").is_none());
}

/// A page shorter than one screen leaves the list still near the top. Rune reports that only on
/// a change, so the next page has to be asked for by looking at the position again.
#[test]
fn short_older_page_keeps_loading() {
    let mut rt = runtime();
    open(&mut rt, "CDEMOGEN");
    let all = rt.state.view_state().messages.clone();
    let n = all.len();
    let publish = |rt: &mut Runtime<State>, from: usize| {
        let mut v = rt.state.view_state().clone();
        v.messages = all[from..].to_vec();
        v.has_older = true;
        rt.state.publish_view(std::sync::Arc::new(v));
        rt.invalidate();
        settle(rt);
    };
    // Eighteen rows, scrolled to the bottom: within one screen of the top.
    publish(&mut rt, n - 18);
    assert_eq!(count(&rt, is_older), 1);
    // A page of two rows lands above them: still within one screen, so Rune reports no change
    // and the next page has to be asked for from the new position.
    publish(&mut rt, n - 20);
    assert_eq!(count(&rt, is_older), 2);
}
