//! The large view of a text file: the demo's snippet and its 10,000 line log.

use crate::support::{click, wait};
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::TextLoad;
use std::time::{Duration, Instant};

/// The DM's two text files as cards.
pub fn cards(rt: &mut Runtime<State>) {
    super::shell::open_channel(rt, "DDEMO2");
    // With frames between the polls: polling the state alone can leave the DM unopened.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !(rt.state.view_state().selected.as_deref() == Some("DDEMO2")
        && !rt.state.view_state().messages.is_empty())
    {
        assert!(Instant::now() < deadline, "timed out: the DM");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
        rt.invalidate();
        rt.frame(0.05);
    }
}

fn open(rt: &mut Runtime<State>, id: &str) {
    cards(rt);
    click(rt, &format!("file-open-{id}"));
    wait(rt, "the text", |s| {
        (s.view_state().text_view.as_ref()).is_some_and(|t| matches!(t.load, TextLoad::Ready(_)))
    });
}

pub fn snippet(rt: &mut Runtime<State>) {
    open(rt, "FDEMOTEXT1");
}

pub fn log(rt: &mut Runtime<State>) {
    open(rt, "FDEMOTEXT2");
}
