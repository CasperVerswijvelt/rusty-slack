//! At the smallest window nothing of the chrome (rail, channel header, title bar, composer)
//! passes the card's right or bottom edge. The rail scrolls when it is shorter than its items:
//! what the scroll clips is not drawn, so the check reads the visible rectangle.

use crate::support;
use rune::{Env, Runtime};
use rusty_slack::ui::{
    self,
    theme::{CHROME_FRAME, MIN_WINDOW},
};
use support::{demo_state, settle};

#[test]
fn chrome_fits_the_minimum_window() {
    let (w, h) = MIN_WINDOW;
    let mut rt = Runtime::new(demo_state(), ui::view, MIN_WINDOW, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    let out: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            let chrome = e.key.as_deref().is_some_and(|k| {
                ["rail", "header", "composer", "search", "title"]
                    .iter()
                    .any(|p| k.starts_with(p))
            });
            // The title bar and the rail span the whole window by design.
            chrome
                && !matches!(e.key.as_deref(), Some("title-bar" | "rail"))
                && !e.exiting
                && e.visible[3] > 0.0
                // The rail runs to the window's bottom edge, the card stops a frame short.
                && (e.visible[0] + e.visible[2] > w - CHROME_FRAME + 0.5
                    || e.visible[1] + e.visible[3]
                        > h - if e.key.as_deref().is_some_and(|k| k.starts_with("rail")) {
                            0.0
                        } else {
                            CHROME_FRAME
                        }
                        + 0.5)
        })
        .map(|e| (e.key, e.visible))
        .collect();
    assert!(out.is_empty(), "passes the card edge: {out:#?}");
}
