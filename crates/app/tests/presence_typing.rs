//! Presence dots, the typing line and the typing frames. Headless, on demo data.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State, theme};
use slack_core::{Command, DemoWorkspace, Presence, Source, TypingEntry};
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

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

fn live(rt: &Runtime<State>, k: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(k) && !e.exiting)
}

fn typing(channel: &str, thread_ts: Option<&str>, name: &str) -> TypingEntry {
    TypingEntry {
        channel: channel.into(),
        thread_ts: thread_ts.map(Into::into),
        user: format!("U{name}"),
        name: name.into(),
    }
}

fn show_typing(rt: &mut Runtime<State>, entries: Vec<TypingEntry>) {
    rt.state.edit_view(|v| v.typing = entries);
    rt.invalidate();
    settle(rt);
}

fn open(rt: &mut Runtime<State>, id: &str) {
    rt.click(id);
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
    settle(rt);
}

#[test]
fn dm_rows_show_presence_from_view() {
    let mut rt = runtime();
    wait(&mut rt, "presence", |s| {
        let rows = || s.view_state().sections.iter().flat_map(|s| &s.rows);
        let has = |p| rows().any(|r| r.presence == Some(p));
        has(Presence::Active) && has(Presence::Away)
    });
    let rows: Vec<_> = rt
        .state
        .view_state()
        .sections
        .iter()
        .flat_map(|s| s.rows.clone())
        .collect();
    let mut dots = 0;
    for r in &rows {
        let active = live(&rt, &format!("presence-active-{}", r.id)).is_some();
        let away = live(&rt, &format!("presence-away-{}", r.id)).is_some();
        match r.presence {
            Some(Presence::Active) => assert!(active && !away, "{} active", r.id),
            Some(Presence::Away) => assert!(away && !active, "{} away", r.id),
            None => assert!(!active && !away, "{} has no dot", r.id),
        }
        dots += usize::from(r.presence.is_some());
    }
    assert!(dots >= 2, "the demo shows people active and away");
    let both = |p| rows.iter().any(|r| r.presence == Some(p));
    assert!(both(Presence::Active) && both(Presence::Away));

    // A change in the view moves the dot.
    let dm = rows
        .iter()
        .find(|r| r.presence == Some(Presence::Active))
        .unwrap()
        .id
        .clone();
    rt.state.edit_view(|v| {
        for r in v.sections.iter_mut().flat_map(|s| &mut s.rows) {
            if r.id == dm {
                r.presence = Some(Presence::Away);
            }
        }
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(live(&rt, &format!("presence-away-{dm}")).is_some());
    assert!(live(&rt, &format!("presence-active-{dm}")).is_none());
}

#[test]
fn typing_line_shows_under_composer() {
    let mut rt = runtime();
    let channel = rt.state.view_state().selected.clone().unwrap();
    assert!(live(&rt, "typing-line").is_none());
    live(&rt, "typing-row").expect("the row is always reserved");

    show_typing(&mut rt, vec![typing(&channel, None, "Ana")]);
    let line = live(&rt, "typing-line").expect("the line");
    assert_eq!(line.text.as_deref(), Some("Ana is typing…"));
    let row = live(&rt, "typing-row").unwrap();
    let box_ = live(&rt, "composer").unwrap();
    assert!(
        row.rect[1] >= box_.rect[1] + box_.rect[3] - 0.5,
        "under the box"
    );
    assert!(
        (row.rect[3] - theme::COMPOSER_MARGIN_B).abs() < 0.5,
        "got {}",
        row.rect[3]
    );

    show_typing(
        &mut rt,
        vec![typing(&channel, None, "Ana"), typing(&channel, None, "Bo")],
    );
    assert_eq!(
        live(&rt, "typing-line").unwrap().text.as_deref(),
        Some("Ana and Bo are typing…")
    );

    // Nobody typing: the row keeps its height, the line fades out.
    let before = live(&rt, "composer").unwrap().rect;
    show_typing(&mut rt, vec![]);
    assert!(live(&rt, "typing-line").is_none());
    assert_eq!(live(&rt, "composer").unwrap().rect, before, "no shift");
    // Typing elsewhere does not show here.
    show_typing(&mut rt, vec![typing("OTHER", None, "Cy")]);
    assert!(live(&rt, "typing-line").is_none());
}

#[test]
fn typing_sent_on_edit_not_on_empty() {
    let mut rt = runtime();
    let channel = rt.state.view_state().selected.clone().unwrap();
    let typed = |rt: &Runtime<State>| rt.state.sent_typing().to_vec();
    let key = |rt: &mut Runtime<State>, key: Key| {
        rt.key(KeyEvent {
            key,
            mods: Mods::NONE,
        });
        rt.frame(1.0 / 60.0);
    };
    // Backspace in an empty composer changes nothing.
    key(&mut rt, Key::Backspace);
    assert!(typed(&rt).is_empty());

    key(&mut rt, Key::Text("h".into()));
    assert_eq!(
        typed(&rt),
        [Command::Typing {
            channel: channel.clone(),
            thread_ts: None
        }]
    );
    key(&mut rt, Key::Text("i".into()));
    assert_eq!(typed(&rt).len(), 2, "each edit asks; core throttles");

    // Deleting down to empty sends nothing more.
    key(&mut rt, Key::Backspace);
    key(&mut rt, Key::Backspace);
    assert_eq!(typed(&rt).len(), 3, "only the edit that left text");
}

#[test]
fn thread_composer_shows_own_typing_line() {
    let mut rt = runtime();
    open(&mut rt, "CDEMOGEN");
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
    wait(&mut rt, "the thread", |s| s.view_state().thread.is_some());
    settle(&mut rt);
    assert!(live(&rt, "thread-typing-row").is_some(), "reserved");

    show_typing(&mut rt, vec![typing("CDEMOGEN", Some(&root), "Ana")]);
    assert_eq!(
        live(&rt, "thread-typing-line").unwrap().text.as_deref(),
        Some("Ana is typing…")
    );
    assert!(live(&rt, "typing-line").is_none(), "not in the channel's");

    show_typing(&mut rt, vec![typing("CDEMOGEN", None, "Bo")]);
    assert!(live(&rt, "thread-typing-line").is_none());
    assert_eq!(
        live(&rt, "typing-line").unwrap().text.as_deref(),
        Some("Bo is typing…")
    );
}
