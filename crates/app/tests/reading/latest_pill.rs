//! The pill over a list you read back in: what arrives below the view, its press, and where it
//! lies. Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, SearchRow, SearchStatus, thread_window_key};
use support::{
    click, demo_runtime_keys, focused_key, has_key, info, message_rows, press, settle, type_text,
    wait, windows,
};

/// The demo channel with thousands of messages.
const CHANNEL: &str = "CDEMOFIRE";

fn open(rt: &mut Runtime<State>, id: &str) {
    rt.state.open_channel(id);
    wait(rt, "the channel", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some(id) && !v.messages.is_empty()
    });
}

fn opened() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    open(&mut rt, CHANNEL);
    assert!(!has_key(&rt, "latest-pill"));
    rt
}

fn scroll_up(rt: &mut Runtime<State>, by: f32) {
    rt.wheel(700.0, 300.0, by);
    settle(rt);
}

/// `n` messages others wrote arrive in the open conversation. In one already read, core asks which
/// rows are on screen (`rows_asked`), and only a drawn frame answers: [`wait`] would hang on it.
fn arrive(rt: &mut Runtime<State>, n: usize) {
    let newest = |s: &State| s.view_state().messages.last().unwrap().ts.clone();
    let before = newest(&rt.state);
    rt.state.demo_miss(n);
    // Not by the number of rows: a list that just loaded a page may keep its length.
    woken(rt, "arrivals", |s| {
        newest(s) != before && s.view_state().rows_asked.is_none()
    });
}

fn label(rt: &Runtime<State>, key: &str) -> Option<String> {
    rt.accessibility_tree()
        .nodes
        .iter()
        .find_map(|(_, n)| n.label().filter(|l| l.contains(key)).map(str::to_string))
}

fn says(rt: &Runtime<State>, name: &str) -> bool {
    has_key(rt, "latest-pill") && label(rt, name).is_some()
}

/// The message rows drawn wholly inside the list, above the message box.
fn in_view(rt: &Runtime<State>) -> Vec<(String, [f32; 4])> {
    let [_, top, ..] = info(rt, "message-list").unwrap().rect;
    let floor = info(rt, "composer").unwrap().rect[1];
    let mut rows = message_rows(rt);
    rows.retain(|(_, r)| r[1] >= top && r[1] + r[3] <= floor);
    rows
}

fn last_in_view(rt: &Runtime<State>) -> bool {
    let last = rt.state.view_state().messages.last().unwrap().ts.clone();
    in_view(rt).iter().any(|(ts, _)| *ts == last)
}

fn box_focused(rt: &Runtime<State>) -> bool {
    focused_key(rt).as_deref() == Some("composer-input")
}

#[test]
fn far_up_with_nothing_new_offers_the_latest_messages() {
    let mut rt = opened();
    scroll_up(&mut rt, 100.0);
    assert!(!has_key(&rt, "latest-pill"), "within one view height");
    scroll_up(&mut rt, 3000.0);
    assert!(says(&rt, "Latest messages, go to them"));
    click(&mut rt, "latest-pill");
    settle(&mut rt);
    assert!(!has_key(&rt, "latest-pill"));
    assert!(last_in_view(&rt) && box_focused(&rt));
}

#[test]
fn arrivals_are_counted_and_move_nothing_and_the_press_follows_the_list() {
    let mut rt = opened();
    scroll_up(&mut rt, 600.0);
    let rows = in_view(&rt);
    arrive(&mut rt, 2);
    assert!(says(&rt, "2 new messages below, go to them"));
    assert_eq!(in_view(&rt), rows);
    click(&mut rt, "latest-pill");
    settle(&mut rt);
    // Fewer than a screen: at the bottom.
    assert!(!has_key(&rt, "latest-pill"));
    assert!(last_in_view(&rt) && box_focused(&rt));
    arrive(&mut rt, 1);
    assert!(last_in_view(&rt), "the list follows");
    assert!(!has_key(&rt, "latest-pill"));
}

#[test]
fn many_new_land_on_the_first_of_them() {
    let mut rt = opened();
    scroll_up(&mut rt, 600.0);
    let before = rt.state.view_state().messages.len();
    arrive(&mut rt, 40);
    let first = rt.state.view_state().messages[before].ts.clone();
    click(&mut rt, "latest-pill");
    settle(&mut rt);
    let list = info(&rt, "message-list").unwrap().rect;
    let row = info(&rt, &first).expect("the first new one").rect;
    assert!(row[1] >= list[1] && row[1] < list[1] + 80.0, "{row:?}");
    // The rest lie below: the pill counts what is left.
    assert!(has_key(&rt, "latest-pill") && !last_in_view(&rt));
}

#[test]
fn scrolling_down_to_the_newest_takes_the_pill() {
    let mut rt = opened();
    scroll_up(&mut rt, 600.0);
    arrive(&mut rt, 2);
    assert!(has_key(&rt, "latest-pill"));
    scroll_up(&mut rt, -10_000.0);
    assert!(!has_key(&rt, "latest-pill"));
}

#[test]
fn an_own_send_scrolls_down_without_a_pill() {
    let mut rt = opened();
    scroll_up(&mut rt, 3000.0);
    click(&mut rt, "composer-input");
    type_text(&mut rt, "mine");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "latest-pill"));
    assert!(last_in_view(&rt));
}

#[test]
fn the_pill_lies_above_the_box_and_the_toast() {
    let mut rt = opened();
    scroll_up(&mut rt, 3000.0);
    let pill = info(&rt, "latest-pill").unwrap().rect;
    let boxed = info(&rt, "composer").unwrap().rect;
    assert!(pill[1] + pill[3] <= boxed[1], "{pill:?} on {boxed:?}");
    rt.state.send(Command::ShowToast {
        text: "Something happened".into(),
    });
    wait(&mut rt, "the toast", |s| s.view_state().toast.is_some());
    let seq = rt.state.view_state().toast.as_ref().unwrap().seq;
    let toast = info(&rt, &format!("toast-{seq}")).expect("the toast").rect;
    let raised = info(&rt, "latest-pill").unwrap().rect;
    assert!(raised[1] + raised[3] <= toast[1], "{raised:?} on {toast:?}");
}

#[test]
fn tab_reaches_it_and_return_presses_it() {
    let mut rt = opened();
    scroll_up(&mut rt, 3000.0);
    click(&mut rt, "composer-input");
    rt.frame(1.0 / 60.0);
    for _ in 0..200 {
        if focused_key(&rt).as_deref() == Some("latest-pill") {
            break;
        }
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    assert_eq!(focused_key(&rt).as_deref(), Some("latest-pill"));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "latest-pill"));
    assert!(last_in_view(&rt) && box_focused(&rt));
}

/// Core's answer comes as in a window: its wake-up takes the view and does its scroll, which
/// [`wait`]'s reading of the view would not.
fn woken(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    settle(rt);
    assert!(done(&rt.state), "no {what}");
}

/// A jump to an old search hit: a window that ends before the newest messages.
fn jump_back(rt: &mut Runtime<State>) {
    press(rt, Key::Command('g'), Mods::CMD);
    type_text(rt, "the");
    press(rt, Key::Enter, Mods::NONE);
    wait(rt, "results", |s| {
        let search = s.view_state().search.as_ref();
        search.is_some_and(|v| v.current().status == SearchStatus::Done)
    });
    let rows = &rt
        .state
        .view_state()
        .search
        .as_ref()
        .unwrap()
        .tabs
        .messages
        .rows;
    let top = |r: &&SearchRow| r.thread_ts.as_ref().is_none_or(|t| *t == r.ts);
    let old = rows.iter().filter(top).min_by(|a, b| a.ts.cmp(&b.ts));
    let (channel, ts) = old.map(|r| (r.channel_id.clone(), r.ts.clone())).unwrap();
    rt.state.send(Command::JumpToMessage {
        channel,
        ts,
        thread_ts: None,
    });
    rt.state.send(Command::CloseSearch);
    woken(rt, "the jumped window", |s| {
        let v = s.view_state();
        v.has_newer && v.search.is_none()
    });
    assert!(says(rt, "Latest messages, go to them"));
}

#[test]
fn after_a_jump_the_press_loads_the_latest_page() {
    let mut rt = opened();
    // In view for a second, which a slow run always is: the jump then opens it without a bar.
    wait(&mut rt, "the read mark", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
        rows.any(|r| r.id == CHANNEL && !r.unread)
    });
    jump_back(&mut rt);
    click(&mut rt, "latest-pill");
    woken(&mut rt, "the latest page", |s| !s.view_state().has_newer);
    assert!(!has_key(&rt, "latest-pill"));
    assert!(last_in_view(&rt) && box_focused(&rt));
    arrive(&mut rt, 1);
    assert!(last_in_view(&rt), "the list follows");
}

#[test]
fn end_on_a_message_of_a_jumped_window_focuses_the_newest_of_all() {
    let mut rt = opened();
    jump_back(&mut rt);
    click(&mut rt, "composer-input");
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    assert!(rt.state.focused_message().is_some());
    press(&mut rt, Key::End, Mods::NONE);
    woken(&mut rt, "the latest page", |s| !s.view_state().has_newer);
    let last = rt.state.view_state().messages.last().unwrap().ts.clone();
    assert_eq!(rt.state.focused_message(), Some(last.as_str()));
    assert!(last_in_view(&rt) && !has_key(&rt, "latest-pill"));
}

#[test]
fn end_in_a_jumped_window_leaves_the_box_its_focus() {
    let mut rt = opened();
    jump_back(&mut rt);
    click(&mut rt, "composer-input");
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    press(&mut rt, Key::End, Mods::NONE);
    // Back to typing before the answer is in.
    click(&mut rt, "composer-input");
    woken(&mut rt, "the latest page", |s| !s.view_state().has_newer);
    assert!(box_focused(&rt) && rt.state.focused_message().is_none());
}

#[test]
fn a_send_from_a_jumped_window_goes_to_the_latest_page() {
    let mut rt = opened();
    jump_back(&mut rt);
    click(&mut rt, "composer-input");
    type_text(&mut rt, "mine");
    press(&mut rt, Key::Enter, Mods::NONE);
    woken(&mut rt, "the latest page", |s| !s.view_state().has_newer);
    assert!(!has_key(&rt, "latest-pill"));
    assert!(last_in_view(&rt));
}

#[test]
fn the_thread_pane_has_its_own() {
    let mut rt = demo_runtime_keys();
    open(&mut rt, "CDEMOENG");
    rt.set_viewport((1200.0, 500.0), 1.0);
    settle(&mut rt);
    let parent = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| m.reply_count >= 12)
        .map(|m| m.ts.clone())
        .expect("a long thread");
    rt.state.notification_clicked("CDEMOENG", Some(&parent));
    wait(&mut rt, "the thread", |s| {
        s.view_state()
            .thread
            .as_ref()
            .is_some_and(|t| t.rows.len() > 12)
    });
    assert!(!has_key(&rt, "thread-latest-pill"));
    let [x, y, w, h] = info(&rt, &format!("thread-list-{parent}")).unwrap().rect;
    rt.wheel(x + w / 2.0, y + h / 2.0, 3000.0);
    settle(&mut rt);
    assert!(has_key(&rt, "thread-latest-pill"));
    assert!(!has_key(&rt, "latest-pill"), "the channel is where it was");
    let pill = info(&rt, "thread-latest-pill").unwrap().rect;
    let boxed = info(&rt, "thread-composer").unwrap().rect;
    assert!(pill[0] >= x && pill[0] + pill[2] <= x + w);
    assert!(pill[1] + pill[3] <= boxed[1], "{pill:?} on {boxed:?}");
    toolbars_keep_off_the_pill(&mut rt, "thread-", &format!("thread-list-{parent}"));
    assert_eq!(focused_key(&rt).as_deref(), Some("thread-composer-input"));
}

#[test]
fn an_extra_window_has_its_own() {
    let mut rt = windows::launch();
    let key = windows::open(&mut rt, CHANNEL);
    windows::in_window(&mut rt, &key, |w| {
        w.wheel(400.0, 300.0, 3000.0);
        settle(w);
        assert!(has_key(w, "latest-pill"));
    });
    assert!(!has_key(&rt, "latest-pill"));
}

#[test]
fn a_thread_window_has_its_own() {
    let mut rt = windows::launch();
    open(&mut rt, "CDEMOENG");
    let view = rt.state.view_state();
    let mut long = view.messages.iter().rev().filter(|m| m.reply_count >= 12);
    let root = long.next().expect("a long thread").ts.clone();
    let of = thread_window_key("CDEMOENG", &root);
    let key = windows::open(&mut rt, &of);
    let replies = |s: &State| {
        let thread = s.view_state().extra[&of].thread.as_ref();
        thread.map_or(0, |t| t.rows.len())
    };
    wait(&mut rt, "its replies", |s| replies(s) > 12);
    windows::in_window(&mut rt, &key, |w| {
        w.set_viewport((600.0, 400.0), 1.0);
        settle(w);
        w.wheel(300.0, 200.0, 3000.0);
        settle(w);
        assert!(has_key(w, "thread-latest-pill"));
    });
    // Simulated events until one is a reply to this thread.
    let before = replies(&rt.state);
    for _ in 0..400 {
        rt.state.demo_tick();
        settle(&mut rt);
        rt.update(|s, tx| s.wake_refresh(tx, false));
        settle(&mut rt);
        if replies(&rt.state) > before {
            break;
        }
    }
    assert!(replies(&rt.state) > before, "no reply arrived");
    let main = |rt: &Runtime<State>| {
        let pill = label(rt, "new message").or_else(|| label(rt, "latest messages"));
        (in_view(rt), pill, focused_key(rt))
    };
    let main_before = main(&rt);
    windows::in_window(&mut rt, &key, |w| {
        settle(w);
        let new = replies(&w.state) - before;
        assert_eq!(new, 1);
        assert!(label(w, "1 new message below, go to it").is_some());
        click(w, "thread-latest-pill");
        settle(w);
        assert!(!has_key(w, "thread-latest-pill"));
        assert_eq!(focused_key(w).as_deref(), Some("thread-composer-input"));
        let thread = windows::read(w, |s| s.view_state().thread.clone().unwrap());
        let last = format!("thread-{}", thread.rows.last().unwrap().ts);
        let row = info(w, &last).expect("the newest reply").rect;
        let floor = info(w, "thread-composer").unwrap().rect[1];
        assert!(row[1] + row[3] <= floor, "{row:?} under {floor}");
    });
    assert_eq!(main(&rt), main_before);
    assert!(rt.state.view_state().thread.is_none());
}

/// Simulated events until a countable one reaches the jumped window.
fn tick_until_new(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.state.demo_tick();
        settle(rt);
        rt.update(|s, tx| s.wake_refresh(tx, false));
        settle(rt);
        if label(rt, "new message").is_some() && has_key(rt, "latest-pill") {
            return;
        }
    }
    panic!("nothing new arrived");
}

#[test]
fn the_list_follows_after_a_jumped_window_lands_on_the_new_ones() {
    let mut rt = opened();
    jump_back(&mut rt);
    tick_until_new(&mut rt);
    click(&mut rt, "latest-pill");
    woken(&mut rt, "the latest page", |s| !s.view_state().has_newer);
    assert!(!has_key(&rt, "latest-pill"));
    assert!(last_in_view(&rt));
    arrive(&mut rt, 1);
    assert!(last_in_view(&rt), "the list follows");
}

#[test]
fn mark_as_read_takes_the_count_off() {
    let mut rt = opened();
    scroll_up(&mut rt, 600.0);
    arrive(&mut rt, 2);
    let rows = in_view(&rt);
    rt.state.send(Command::MarkRead {
        channel: CHANNEL.into(),
    });
    wait(&mut rt, "no bar", |s| s.view_state().unread_bar.is_none());
    assert_eq!(label(&rt, "new messages below"), None);
    assert_eq!(in_view(&rt), rows);
}

#[test]
fn the_files_tab_hides_it() {
    let mut rt = opened();
    scroll_up(&mut rt, 3000.0);
    assert!(has_key(&rt, "latest-pill"));
    click(&mut rt, "header-tab-files");
    settle(&mut rt);
    assert!(!has_key(&rt, "latest-pill"));
}

/// The toolbar shown for the row under the pointer, and that row's ts.
fn toolbar(rt: &Runtime<State>, pre: &str) -> Option<(String, [f32; 4])> {
    let prefix = format!("{pre}actions-");
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.opacity == 1.0)
        .find_map(|e| Some((e.key?.strip_prefix(&prefix)?.to_string(), e.rect)))
}

fn meet(a: [f32; 4], b: [f32; 4]) -> bool {
    !support::overlap_points(a, b).is_empty()
}

/// Hovers down the left of `list` to the box: every toolbar keeps off the pill, a row's strip
/// keeps it while the pointer goes over to it, and the pill then takes the press.
fn toolbars_keep_off_the_pill(rt: &mut Runtime<State>, pre: &str, list: &str) {
    let pill_key = format!("{pre}latest-pill");
    let pill = info(rt, &pill_key).expect("the pill").rect;
    let [x, ..] = info(rt, list).unwrap().rect;
    let floor = info(rt, &format!("{pre}composer")).unwrap().rect[1];
    let (mut hovers, mut y) = (0, pill[1] - 60.0);
    while y < floor {
        rt.pointer_move(x + 8.0, y);
        settle(rt);
        if let Some((ts, bar)) = toolbar(rt, pre) {
            assert!(!meet(bar, pill), "at {y}: {bar:?} on {pill:?}");
            assert_eq!(info(rt, &pill_key).map(|p| p.rect), Some(pill), "at {y}");
            hovers += 1;
            // From the row, under the toolbar, up to it: it stays that row's all the way.
            let (over, to) = (bar[0] + 4.0, bar[1] + bar[3] - 2.0);
            rt.pointer_move(over, y);
            settle(rt);
            for i in 1..=24 {
                rt.pointer_move(over, y + (to - y) * i as f32 / 24.0);
                support::step(rt, 1.0 / 60.0);
                if let Some((other, _)) = toolbar(rt, pre) {
                    assert_eq!(other, ts, "at {y}, step {i}");
                }
            }
            settle(rt);
            assert_eq!(toolbar(rt, pre), Some((ts, bar)), "at {y}");
        }
        y += 6.0;
    }
    assert!(hovers > 3, "{hovers}");
    click(rt, &pill_key);
    settle(rt);
    assert!(!has_key(rt, &pill_key));
}

#[test]
fn a_toolbar_keeps_off_the_pill_in_a_narrow_pane() {
    let mut rt = opened();
    rt.set_viewport((640.0, 420.0), 1.0);
    settle(&mut rt);
    rt.wheel(400.0, 200.0, 3000.0);
    settle(&mut rt);
    toolbars_keep_off_the_pill(&mut rt, "", "message-list");
}

#[test]
fn a_toolbar_keeps_off_the_pill_with_large_text() {
    let mut rt = opened();
    rt.set_system_text_scale(2.0);
    settle(&mut rt);
    let [x, y, w, h] = info(&rt, "message-list").unwrap().rect;
    rt.wheel(x + w / 2.0, y + h / 2.0, 3000.0);
    settle(&mut rt);
    toolbars_keep_off_the_pill(&mut rt, "", "message-list");
}
