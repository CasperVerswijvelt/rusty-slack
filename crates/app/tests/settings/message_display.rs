//! The message display switches of Preferences > Messages. Headless, demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Span, emoji_ref};
use std::sync::Arc;
use support::{demo_state, has_key, info, launch, message_rows, press, settle, wait};

/// The demo with channel `id` open: #releases has a message with two hex values, #design has
/// custom emoji.
fn open(id: &'static str) -> Runtime<State> {
    let mut rt = launch(demo_state(), true);
    rt.state.open_channel(id);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(id) && !s.view_state().messages.is_empty()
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
    let mut rt = open("CDEMOREL");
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

/// The squares drawn inside the element keyed `key`.
fn swatches_in(rt: &Runtime<State>, key: &str) -> usize {
    let inside = format!("{}/", info(rt, key).expect("the element").path);
    let swatch = |e: &rune::ElementInfo| {
        let key = e.key.as_ref().is_some_and(|k| k.starts_with("swatch-"));
        key && !e.exiting && e.path.starts_with(&inside)
    };
    rt.elements().into_iter().filter(|e| swatch(e)).count()
}

#[test]
fn a_linked_title_and_a_one_line_preview_get_no_swatches() {
    let hex = || {
        vec![Span::Text {
            text: "Brand #1264A3".into(),
            style: Default::default(),
        }]
    };
    // A picture's title: plain words get their square, a link's words none.
    let mut rt = open("CDEMOLNK");
    for link in [None, Some("https://example.com/brand".to_string())] {
        let mut ts = String::new();
        rt.state.edit_view(|v| {
            for m in v.messages.iter_mut() {
                if !m.attachments.iter().any(|a| a.picture.is_some()) {
                    continue;
                }
                let m = Arc::make_mut(m);
                ts = m.ts.clone();
                for p in m.attachments.iter_mut().filter_map(|a| a.picture.as_mut()) {
                    (p.title, p.link) = (Some(hex()), link.clone());
                }
            }
        });
        rt.invalidate();
        settle(&mut rt);
        let shown = ts.clone();
        rt.update(move |_, tx| tx.scroll_into_view(shown));
        settle(&mut rt);
        let want = usize::from(link.is_none());
        assert_eq!(swatches_in(&rt, &format!("line-{ts}")), want, "{link:?}");
    }
    // A value and what touches it in the next span are one word.
    let mut rt = open("CDEMOREL");
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        let span = |text: &str, bold| Span::Text {
            text: text.into(),
            style: slack_core::TextStyle {
                bold,
                ..Default::default()
            },
        };
        m.spans = vec![span("#123456", true), span("78", false)];
        ts = m.ts.clone();
    });
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(swatches_in(&rt, &format!("line-{ts}")), 0);
    // A pin's one line.
    let mut rt = open("CDEMOGEN");
    rt.click("header-pins");
    wait(&mut rt, "the pins", |s| {
        let pins = s.view_state().pins.as_ref();
        pins.is_some_and(|p| !p.rows.is_empty())
    });
    settle(&mut rt);
    rt.state.edit_view(|v| {
        let pins = v.pins.as_mut().expect("the pins");
        Arc::make_mut(&mut pins.rows[0]).spans = hex();
    });
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(swatches_in(&rt, "pins-popover"), 0);
}

#[test]
fn emoji_as_text_shrinks_a_message_of_emoji() {
    let mut rt = open("CDEMOREL");
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        m.spans = vec![Span::Emoji(emoji_ref("tada"))];
        (m.only_emoji, m.reactions) = (true, Vec::new());
        ts = m.ts.clone();
    });
    rt.invalidate();
    settle(&mut rt);
    let height = |rt: &Runtime<State>| info(rt, &format!("line-{ts}")).expect("the row").rect[3];
    let large = height(&rt);
    flip(&mut rt, "prefs-emoji-as-text");
    assert!(height(&rt) < large, "{} from {large}", height(&rt));
    assert_rows_stack(&rt);
    flip(&mut rt, "prefs-emoji-as-text");
    assert_eq!(height(&rt), large);
}

#[test]
fn emoji_as_text_names_a_custom_reaction() {
    let mut rt = open("CDEMODSN");
    let custom = |m: &slack_core::MessageRow| {
        let mut all = m.reactions.iter();
        all.any(|r| r.emoji.name == "demo-dance")
    };
    let messages = &rt.state.view_state().messages;
    let ts = messages
        .iter()
        .rev()
        .find(|m| custom(m))
        .unwrap()
        .ts
        .clone();
    let pill = format!("reaction-{ts}-demo-dance");
    let drawn = |rt: &Runtime<State>| {
        let picture = |kind: &str| has_key(rt, &format!("emoji-{kind}-reaction-{ts}-demo-dance-0"));
        picture("box") || picture("image")
    };
    let shown = ts.clone();
    rt.update(move |_, tx| tx.scroll_into_view(shown));
    settle(&mut rt);
    assert!(has_key(&rt, &pill) && drawn(&rt), "a picture first");
    flip(&mut rt, "prefs-emoji-as-text");
    assert!(has_key(&rt, &pill) && !drawn(&rt));
    let inside = format!("{}/", info(&rt, &pill).expect("the pill").path);
    let mut words = rt.elements().into_iter();
    assert!(
        words.any(|e| e.path.starts_with(&inside) && e.text.as_deref() == Some(":demo-dance:"))
    );
}
