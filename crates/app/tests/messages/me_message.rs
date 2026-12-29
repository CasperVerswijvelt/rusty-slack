//! A `/me` message: its row is slanted, keeps the name and reads as one sentence.

use crate::support;
use slack_core::Span;
use support::{demo_runtime, info, settle, wait};

#[test]
fn a_me_message_is_an_italic_row_under_its_senders_name() {
    let mut rt = demo_runtime();
    settle(&mut rt);
    rt.click("CDEMOGEN");
    wait(&mut rt, "general with its `/me`", |s| {
        let v = s.view_state();
        v.selected.as_deref() == Some("CDEMOGEN") && v.messages.iter().any(|m| m.me)
    });
    settle(&mut rt);
    let messages = &rt.state.view_state().messages;
    let m = messages.iter().find(|m| m.me).unwrap().clone();
    let slanted = |s: &Span| !matches!(s, Span::Text { style, .. } if !style.italic);
    assert!(m.spans.iter().all(slanted), "{:?}", m.spans);
    let row = info(&rt, &format!("line-{}", m.ts)).expect("the row");
    let said = row.label.unwrap_or_default();
    assert!(
        said.contains(&format!("{} is heading out", m.author)),
        "{said}"
    );
}
