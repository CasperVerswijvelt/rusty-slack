//! The line over a reply also sent to the channel: it opens the thread and stays one line.

use crate::support;
use rune::{Env, Runtime};
use rusty_slack::ui;
use slack_core::Command;
use support::{demo_state, info, settle, wait};

#[test]
fn the_line_opens_the_thread_and_a_long_parent_stays_on_one_line() {
    let size = (732.0, 800.0);
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    rt.click("CDEMORND");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMORND")
    });
    settle(&mut rt);
    let row = (rt.state.view_state().messages.iter())
        .find(|m| m.broadcast && m.root_preview.as_ref().is_some_and(|p| p.len() > 100))
        .expect("a reply quoting a long parent")
        .clone();
    let key = format!("thread-line-{}", row.ts);
    let line = info(&rt, &key).expect("the line").rect;
    let list = info(&rt, "message-list").expect("the list").rect;
    assert!(line[3] < 30.0, "one line: {line:?}");
    assert!(
        line[0] + line[2] <= list[0] + list[2],
        "{line:?} in {list:?}"
    );
    rt.click(&key);
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::OpenThread {
            channel: "CDEMORND".into(),
            ts: row.thread_ts.clone().expect("the parent's ts"),
        })
    );
}
