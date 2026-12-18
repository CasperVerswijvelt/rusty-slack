//! The thread pane: opening, replying with "Also send", closing and resizing. Headless, on demo
//! data (#general has one thread with three replies, one of them also sent to the channel).

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State, theme};
use slack_core::{Command, Source};
use std::time::{Duration, Instant};

fn runtime() -> Runtime<State> {
    let mut state = State::new(None, Some(Source::Demo { live: false }), chrono_tz::Tz::UTC);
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

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
}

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

fn info(rt: &Runtime<State>, k: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

fn has_text(rt: &Runtime<State>, t: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|e| e.text.as_deref() == Some(t) && !e.exiting)
}

fn pane_width(rt: &Runtime<State>) -> f32 {
    info(rt, "inspector-pane").map_or(0.0, |e| e.rect[2])
}

fn count(rt: &Runtime<State>, f: impl Fn(&Command) -> bool) -> usize {
    rt.state.sent_commands().iter().filter(|c| f(c)).count()
}

/// Opens #general and its thread from the "N replies" label; returns the root's ts.
fn open_thread(rt: &mut Runtime<State>) -> String {
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(rt);
    let root = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.reply_count > 0)
        .expect("a thread root")
        .ts
        .clone();
    rt.click(&format!("replies-{root}"));
    wait(rt, "the thread", |s| s.view_state().thread.is_some());
    settle(rt);
    root
}

#[test]
fn reply_count_opens_thread_pane() {
    let mut rt = runtime();
    let root = open_thread(&mut rt);
    let channel = rt.state.view_state().selected.clone().unwrap();
    assert!(rt.state.sent_commands().contains(&Command::OpenThread {
        channel,
        ts: root.clone()
    }));

    let thread = rt.state.view_state().thread.clone().unwrap();
    assert_eq!(thread.root_ts, root);
    assert!(thread.rows.len() > 1, "root and replies");
    // The pane opened to its default width, with its parts drawn.
    assert_eq!(pane_width(&rt), theme::THREAD_W);
    assert!(has_text(&rt, "Thread") && has_text(&rt, &thread.title));
    for row in &thread.rows {
        assert!(
            info(&rt, &format!("thread-{}", row.ts)).is_some(),
            "row drawn"
        );
    }
    assert!(info(&rt, "thread-composer-input").is_some());
    assert!(has_text(&rt, &thread.broadcast_label));
    // The composer is focused for the reply.
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some("thread-composer-input"));
    // No "Reply in thread" button inside the thread.
    let r = info(&rt, &format!("thread-{}", thread.rows[1].ts))
        .unwrap()
        .rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    assert!(info(&rt, &format!("thread-reply-{}", thread.rows[1].ts)).is_none());
    assert!(info(&rt, &format!("thread-react-{}", thread.rows[1].ts)).is_some());
}

#[test]
fn reply_with_also_send_broadcasts() {
    let mut rt = runtime();
    let root = open_thread(&mut rt);
    let channel = rt.state.view_state().selected.clone().unwrap();
    let is_send = |c: &Command| matches!(c, Command::Send { .. });

    // Checked: the reply goes to the channel too.
    key(&mut rt, Key::Text("on it".into()), Mods::NONE);
    assert_eq!(rt.state.thread_composer_text(), "on it");
    rt.click("thread-broadcast");
    key(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| is_send(c))
            .collect::<Vec<_>>(),
        [&Command::Send {
            channel: channel.clone(),
            thread_ts: Some(root.clone()),
            text: "on it".into(),
            broadcast: true,
        }]
    );
    assert_eq!(rt.state.thread_composer_text(), "");

    // The checkbox resets: the next reply stays in the thread.
    rt.click("thread-composer-input");
    key(&mut rt, Key::Text("and again".into()), Mods::NONE);
    key(&mut rt, Key::Enter, Mods::NONE);
    let sends: Vec<_> = rt
        .state
        .sent_commands()
        .iter()
        .filter(|c| is_send(c))
        .cloned()
        .collect();
    assert_eq!(sends.len(), 2);
    assert_eq!(
        sends[1],
        Command::Send {
            channel,
            thread_ts: Some(root),
            text: "and again".into(),
            broadcast: false,
        }
    );
}

#[test]
fn close_button_and_cmd_period_close_the_pane() {
    let mut rt = runtime();
    open_thread(&mut rt);
    let is_close = |c: &Command| matches!(c, Command::CloseThread);

    rt.click("thread-close");
    wait(&mut rt, "the thread to close", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    assert_eq!(count(&rt, is_close), 1);
    assert_eq!(pane_width(&rt), 0.0);

    open_thread(&mut rt);
    assert_eq!(pane_width(&rt), theme::THREAD_W);
    key(&mut rt, Key::Command('.'), Mods::CMD);
    wait(&mut rt, "the thread to close", |s| {
        s.view_state().thread.is_none()
    });
    settle(&mut rt);
    assert_eq!(count(&rt, is_close), 2);
    assert_eq!(pane_width(&rt), 0.0);
}

#[test]
fn thread_pane_resize_clamps() {
    let mut rt = runtime();
    open_thread(&mut rt);
    let (x, y) = rt.find("inspector-grip").expect("thread grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);

    // Dragging the edge left widens the pane, to its maximum.
    rt.pointer_move(x - 2000.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(pane_width(&rt), theme::THREAD_MAX_W);
    rt.pointer_move(x + 2000.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(pane_width(&rt), theme::THREAD_MIN_W);

    // Within 15 px of the default it snaps to it.
    rt.pointer_move(x - 10.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(pane_width(&rt), theme::THREAD_W);
    rt.pointer_move(x - 40.0, y);
    rt.pointer_up(x - 40.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(pane_width(&rt), theme::THREAD_W + 40.0);

    // Double click resets.
    rt.click("inspector-grip");
    rt.click("inspector-grip");
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(pane_width(&rt), theme::THREAD_W);
}

#[test]
fn up_in_empty_reply_composer_edits_last_own_reply() {
    let mut rt = runtime();
    open_thread(&mut rt);
    let mut own = String::new();
    rt.state.edit_view(|v| {
        let t = v.thread.as_mut().unwrap();
        let m = std::sync::Arc::make_mut(t.rows.last_mut().unwrap());
        m.is_own = true;
        m.edit_text = Some("my reply".into());
        own = m.ts.clone();
        t.last_own_ts = Some(own.clone());
    });
    rt.invalidate();
    settle(&mut rt);

    key(&mut rt, Key::Up, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.editing(), Some(own.as_str()));
    assert_eq!(rt.state.edit_field_text(), Some("my reply"));
    assert!(info(&rt, "edit-input").is_some());
    // Enter saves it as an edit of that reply, and the reply field has the focus back.
    key(&mut rt, Key::Text(" too".into()), Mods::NONE);
    key(&mut rt, Key::Enter, Mods::NONE);
    let channel = rt.state.view_state().selected.clone().unwrap();
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::Edit {
            channel,
            ts: own,
            text: "my reply too".into()
        })
    );
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some("thread-composer-input"));
}

#[test]
fn separator_rule_is_drawn_after_the_label() {
    let mut rt = runtime();
    open_thread(&mut rt);
    let rule = info(&rt, "thread-separator-rule").expect("the rule is drawn");
    assert!(rule.rect[2] > 20.0, "the rule has a width: {:?}", rule.rect);
    assert!(rule.rect[3] >= 1.0, "1 px thick: {:?}", rule.rect);
    let row = info(&rt, "thread-separator").unwrap().rect;
    assert!(rule.rect[0] + rule.rect[2] <= row[0] + row[2]);
}

#[test]
fn reply_strip_drops_icons_that_do_not_fit() {
    let mut rt = runtime();
    open_thread(&mut rt);
    let boxed = info(&rt, "thread-composer").unwrap().rect;
    let bar = info(&rt, "thread-strip").unwrap().rect;
    let right = boxed[0] + boxed[2];
    let strip: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("thread-format-"))
        })
        .collect();
    assert!(!strip.is_empty());
    for e in &strip {
        // Whole icons only: each one that is drawn ends inside the box, with its inset.
        let drawn = e.rect[1] < bar[1] + bar[3];
        assert!(
            !drawn || e.rect[0] + e.rect[2] <= right - theme::COMPOSER_INSET + 0.5,
            "{:?} clips at {right}",
            e.key
        );
    }
}

#[test]
fn also_send_hover_covers_the_checkbox_and_label_only() {
    let mut rt = runtime();
    open_thread(&mut rt);
    let boxed = info(&rt, "thread-composer").unwrap().rect;
    let check = info(&rt, "thread-broadcast").unwrap().rect;
    assert!(
        check[2] < boxed[2] * 0.8,
        "no full-width band: {check:?} in {boxed:?}"
    );
}

#[test]
fn composer_emoji_button_inserts_in_the_reply() {
    let mut rt = runtime();
    open_thread(&mut rt);
    key(&mut rt, Key::Text("ok ".into()), Mods::NONE);
    rt.click("thread-composer-emoji");
    settle(&mut rt);
    key(&mut rt, Key::Text("tada".into()), Mods::NONE);
    let first = slack_core::search_emoji("tada", 1)[0].name.clone();
    key(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.thread_composer_text(), format!("ok :{first}:"));
    assert_eq!(rt.state.composer_text(), "");
}
