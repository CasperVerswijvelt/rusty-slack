//! A conversation whose messages are on the way does not claim to be empty.

use crate::support;
use support::{demo_state, has_text, launch, settle};

#[test]
fn the_empty_text_waits_for_the_history_answer() {
    let mut state = demo_state();
    state.edit_view(|v| {
        v.messages.clear();
        v.ephemerals.clear();
        (v.history_pending, v.latest_known) = (true, false);
    });
    let mut rt = launch(state, true);
    assert!(!has_text(&rt, "No messages yet"));

    rt.state
        .edit_view(|v| (v.history_pending, v.latest_known) = (false, true));
    rt.invalidate();
    settle(&mut rt);
    assert!(has_text(&rt, "No messages yet"));
}
