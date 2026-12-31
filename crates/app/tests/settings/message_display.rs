//! The message display switches of Preferences > Messages. Headless, demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_state, info, launch, message_rows, press, settle, wait};

/// #releases, where a demo message holds two hex values.
fn releases() -> Runtime<State> {
    let mut rt = launch(demo_state(), true);
    rt.state.open_channel("CDEMOREL");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOREL")
            && !s.view_state().messages.is_empty()
    });
    settle(&mut rt);
    rt
}

/// Presses switch `key` of Preferences > Messages and closes Preferences.
fn flip(rt: &mut Runtime<State>, key: &'static str) {
    press(rt, Key::Command(','), Mods::CMD);
    settle(rt);
    rt.click("prefs-nav-messages");
    settle(rt);
    rt.update(move |_, tx| tx.scroll_into_view(key.to_string()));
    settle(rt);
    rt.click(key);
    settle(rt);
    press(rt, Key::Escape, Mods::NONE);
    settle(rt);
}

/// The words and the swatches of the row of the message that says `words`.
fn row(rt: &Runtime<State>, words: &str) -> (Vec<String>, Vec<[f32; 4]>) {
    let messages = &rt.state.view_state().messages;
    let says = |m: &slack_core::MessageRow| {
        let mut spans = m.spans.iter();
        spans.any(|s| matches!(s, slack_core::Span::Text { text, .. } if text.contains(words)))
    };
    let ts = &messages.iter().find(|m| says(m)).expect("the message").ts;
    let line = info(rt, &format!("line-{ts}")).expect("the row").path;
    let inside: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&format!("{line}/")))
        .collect();
    let swatch = |e: &&rune::ElementInfo| e.key.as_ref().is_some_and(|k| k.starts_with("swatch-"));
    let swatches = inside.iter().filter(swatch).map(|e| e.rect).collect();
    let text = inside.iter().filter_map(|e| e.text.clone()).collect();
    (text, swatches)
}

/// Each row starts where the one above it ends.
fn assert_rows_stack(rt: &Runtime<State>) {
    let mut rows = message_rows(rt);
    rows.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    for pair in rows.windows(2) {
        let (above, below) = (&pair[0].1, &pair[1].1);
        assert!(above[1] + above[3] <= below[1] + 0.5, "{pair:?}");
    }
}

#[test]
fn the_swatch_switch_changes_a_drawn_message() {
    let mut rt = releases();
    let said = "The vendor wrote back. Their button is #1264A3 on #FFFFFF";
    let (text, swatches) = row(&rt, "#1264A3");
    assert_eq!(swatches.len(), 2);
    assert!(text.iter().any(|t| t == said), "nothing added: {text:?}");
    flip(&mut rt, "prefs-color-swatches");
    assert_eq!(row(&rt, "#1264A3").1.len(), 0);
    assert_rows_stack(&rt);
    flip(&mut rt, "prefs-color-swatches");
    assert_eq!(row(&rt, "#1264A3").1.len(), 2);
    assert_rows_stack(&rt);
}
