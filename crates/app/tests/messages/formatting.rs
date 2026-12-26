//! Message text formatting: quotes are drawn with a bar.

use crate::support;
use rune::Runtime;
use rusty_slack::ui::State;
use support::{demo_runtime, info, settle, wait};

/// #releases, whose demo messages are formatted.
fn formatted() -> Runtime<State> {
    let mut rt = demo_runtime();
    rt.state.open_channel("CDEMOREL");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOREL")
            && !s.view_state().messages.is_empty()
    });
    settle(&mut rt);
    rt
}

#[test]
fn a_quote_has_a_bar_and_no_marker() {
    let rt = formatted();
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .find(|m| m.spans.contains(&slack_core::Span::QuoteStart))
        .expect("a quoted message")
        .ts
        .clone();
    let line = info(&rt, &format!("line-{ts}")).expect("the row").path;
    let row: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.path.starts_with(&format!("{line}/")))
        .collect();
    assert!(row.iter().any(|e| e.key.as_deref() == Some("quote-bar")));
    let words: Vec<_> = row.iter().filter_map(|e| e.text.as_deref()).collect();
    assert!(
        words.iter().any(|t| t.contains("old importer")),
        "{words:?}"
    );
    assert!(!words.iter().any(|t| t.contains('>')), "{words:?}");
}
