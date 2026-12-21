//! Long unbreakable runs (URLs, a long word, code, an attachment title) never widen the message
//! column: nothing in the pane, list rows, header and composer included, passes the window.

mod support;
use rune::{Env, Runtime};
use rusty_slack::ui::{self};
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
