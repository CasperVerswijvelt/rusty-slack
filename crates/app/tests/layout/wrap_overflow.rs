//! Long unbreakable runs (URLs, a long word, code, an attachment title) never widen the message
//! column: nothing in the pane, list rows, header and composer included, passes the window.

use crate::support;
use rune::{Env, Runtime};
use rusty_slack::ui::{self, State};
use support::{demo_state, settle, wait};

const LINKS: &str = "CDEMOLNK";
const WIDTH: f32 = 800.0;

#[test]
fn long_runs_do_not_widen_the_message_area() {
    let mut rt = Runtime::new(demo_state(), ui::view, (WIDTH, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click(LINKS);
    wait(&mut rt, "#links", |s| {
        s.view_state().selected.as_deref() == Some(LINKS) && !s.view_state().messages.is_empty()
    });
    settle(&mut rt);
    let els = rt.elements();
    assert!(
        els.iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|t| t.contains("Supercalifragilistic"))),
        "the long-runs message is not drawn"
    );
    let wide: Vec<_> = els
        .into_iter()
        // The closed thread pane waits at the card's right edge; a code block scrolls sideways inside its box.
        .filter(|e| {
            !e.exiting
                && e.rect[0] < WIDTH - ui::theme::CHROME_FRAME
                && e.rect[0] + e.rect[2] > WIDTH + 0.5
        })
        .filter(|e| {
            !e.text
                .as_deref()
                .is_some_and(|t| t.starts_with("cargo build"))
        })
        .map(|e| (e.key, e.text, e.rect))
        .collect();
    assert!(wide.is_empty(), "wider than the window: {wide:#?}");
}

/// No text straddles the edge of the pane keyed `pane_key`: whatever reaches into the pane lies
/// wholly inside it (so a line that is too wide starts under the sidebar or runs off the window).
fn assert_inside_pane(rt: &Runtime<State>, pane_key: &str, what: &str) {
    let pane = support::info(rt, pane_key)
        .unwrap_or_else(|| panic!("{what}: no {pane_key}"))
        .rect;
    let (left, right) = (pane[0], pane[0] + pane[2]);
    let out: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            let (l, r) = (e.rect[0], e.rect[0] + e.rect[2]);
            !e.exiting
                && e.text.is_some()
                && e.rect[1] >= pane[1]
                && e.rect[1] < pane[1] + pane[3]
                && r > left + 0.5
                && l < right - 0.5
                && (l < left - 0.5 || r > right + 0.5)
        })
        .map(|e| (e.key, e.text, e.rect))
        .collect();
    assert!(
        out.is_empty(),
        "{what}: text passes the pane {pane:?}: {out:#?}"
    );
}

#[test]
fn empty_states_wrap_inside_the_pane() {
    let mut rt = Runtime::new(demo_state(), ui::view, (WIDTH, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt.click("sidebar-compose");
    settle(&mut rt);
    assert!(support::has_key(&rt, "new-message-hint"));
    assert_inside_pane(&rt, "new-message-body", "new message");
}
