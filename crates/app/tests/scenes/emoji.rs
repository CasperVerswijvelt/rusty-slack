//! Scenes of the emoji choices: large emoji and Preferences.

use super::*;
use slack_core::{CustomTarget, EmojiRef, MessageRow, Span, emoji_ref};
use std::sync::Arc;

/// The words of the last three messages: one emoji, several, emoji among text.
fn words(rt: &Runtime<State>) -> [(Vec<Span>, bool); 3] {
    let vibing = match rt.state.view_state().custom_emoji.resolve("vibing") {
        Some(CustomTarget::Image(key)) => Some(key),
        _ => None,
    };
    let e = |name: &str| Span::Emoji(emoji_ref(name));
    let custom = Span::Emoji(EmojiRef {
        name: "vibing".into(),
        unicode: None,
        custom: vibing,
    });
    let text = |t: &str| Span::Text {
        text: t.into(),
        style: Default::default(),
    };
    let several = vec![e("tada"), text(" "), custom.clone(), text(" "), e("heart")];
    let mixed = vec![
        text("Shipped "),
        e("tada"),
        text(" "),
        custom,
        text(" today"),
    ];
    [(vec![e("rocket")], true), (several, true), (mixed, false)]
}

fn set(rows: &mut [Arc<MessageRow>], words: [(Vec<Span>, bool); 3]) {
    let from = rows.len().saturating_sub(3);
    for (m, (spans, only)) in rows[from..].iter_mut().zip(words) {
        let m = Arc::make_mut(m);
        (m.spans, m.only_emoji) = (spans, only);
        m.reactions.clear();
        m.files.clear();
        m.attachments.clear();
        m.blocks.clear();
    }
}

/// Puts the words in place with `put` and draws them.
fn show(rt: &mut Runtime<State>, put: fn(&mut Runtime<State>)) {
    put(rt);
    rt.invalidate();
    for _ in 0..10 {
        rt.frame(0.05);
    }
}

fn in_channel(rt: &mut Runtime<State>) {
    let words = words(rt);
    rt.state.edit_view(|v| set(&mut v.messages, words));
}

/// In #design, which shows the custom emoji already, so its image has loaded.
pub fn only(rt: &mut Runtime<State>) {
    design_images(rt);
    show(rt, in_channel);
}

pub fn only_compact(rt: &mut Runtime<State>) {
    compact::pick(rt);
    only(rt);
}

pub fn only_thread(rt: &mut Runtime<State>) {
    design_images(rt);
    thread_open(rt);
    show(rt, |rt| {
        let words = words(rt);
        rt.state.edit_view(|v| {
            if let Some(t) = &mut v.thread {
                set(&mut t.rows, words);
            }
        });
    });
}

/// The emoji choices, with your own three picked, scrolled into view.
pub fn prefs(rt: &mut Runtime<State>) {
    prefs_messages(rt);
    for _ in 0..3 {
        rt.wheel(600.0, 400.0, -150.0);
        rt.frame(0.05);
    }
    rt.click("prefs-one-click-own");
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt.wheel(600.0, 400.0, -60.0);
}

pub fn prefs_small(rt: &mut Runtime<State>) {
    rt.set_viewport(slack_core::MIN_WINDOW, 1.0);
    rt.frame(1.0 / 60.0);
    prefs(rt);
}
