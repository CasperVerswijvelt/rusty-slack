//! A snippet in its message: expanded, failed to load, and in a thread at its narrowest. The
//! folded one is in `text-cards`.

use super::viewer_text::cards;
use super::{center, wait};
use rune::{Runtime, Tx};
use rusty_slack::ui::State;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SNIPPET: &str = "FDEMOTEXT1";

pub fn expanded(rt: &mut Runtime<State>) {
    cards(rt);
    rt.click(&format!("text-more-{SNIPPET}"));
    // In wake-up commits, as in the app: there the row eases and the list keeps its place.
    let expanded = |s: &State| {
        (s.view_state().messages.iter())
            .flat_map(|m| &m.files)
            .any(|f| f.text.as_ref().is_some_and(|p| p.expanded))
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    while !expanded(&rt.state) {
        assert!(Instant::now() < deadline, "timed out: the lines");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| {
            tx.instant();
            s.wake_refresh(tx, false)
        });
        rt.frame(0.05);
    }
}

pub fn failed(rt: &mut Runtime<State>) {
    cards(rt);
    rt.state.edit_view(|v| {
        for m in &mut v.messages {
            if m.files.iter().any(|f| f.id == SNIPPET) {
                let text = Arc::make_mut(m).files[0].text.as_mut().unwrap();
                text.error = Some("Couldn't load the file".into());
            }
        }
    });
}

pub fn thread(rt: &mut Runtime<State>) {
    cards(rt);
    let ts = (rt.state.view_state().messages.iter())
        .find(|m| m.files.iter().any(|f| f.id == SNIPPET))
        .expect("the snippet")
        .ts
        .clone();
    let (x, y) = center(rt, &ts);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.click(&format!("reply-{ts}"));
    wait(rt, "the thread", |s| {
        (s.view_state().thread.as_ref()).is_some_and(|t| !t.rows.is_empty())
    });
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let (x, y) = center(rt, "inspector-grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 600.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + 600.0, y);
}
