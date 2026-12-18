//! Custom emoji in message text and reaction pills, and the animation pause, headless on demo data
//! (#design has `:demo-dance:` in text and a reaction on it).

use rune::{Env, ImageCache, Runtime};
use rusty_slack::ui::{self, State, theme::z};
use slack_core::{EmojiRef, MediaKey, Source, Span};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: &str = "CDEMODSN";

fn runtime() -> Runtime<State> {
    let state = State::new(None, Some(Source::Demo { live: false }), chrono_tz::Tz::UTC);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !rt.state.images_settled() {
        assert!(Instant::now() < deadline, "timed out waiting for images");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

fn open_design(rt: &mut Runtime<State>) {
    rt.click(DESIGN);
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.view_state().selected.as_deref() != Some(DESIGN) {
        assert!(Instant::now() < deadline, "timed out opening #design");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
    }
    rt.invalidate();
    for _ in 0..4 {
        rt.frame(1.0 / 60.0);
    }
}

/// Scrolls message `ts` into view.
fn show(rt: &mut Runtime<State>, ts: &str) {
    rt.update(|_, tx| tx.scroll_into_view(ts.to_string()));
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// The element whose key is `key` plus the `-<position>` suffix of its box.
fn find(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    let at = |k: &str| {
        k.strip_prefix(key).is_some_and(|r| {
            r.strip_prefix('-')
                .is_some_and(|n| n.parse::<usize>().is_ok())
        })
    };
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref().is_some_and(at) && !e.exiting)
}

/// The newest message with `:demo-dance:` in its text, and the newest with a reaction on it.
fn with_emoji(rt: &Runtime<State>) -> (String, String) {
    let v = rt.state.view_state();
    let text = v
        .messages
        .iter()
        .rev()
        .find(|m| {
            m.spans.iter().any(
                |s| matches!(s, Span::Emoji(e) if e.name == "demo-dance" && e.custom.is_some()),
            )
        })
        .expect("a message with :demo-dance:");
    let react = v
        .messages
        .iter()
        .rev()
        .find(|m| m.reactions.iter().any(|r| r.emoji.name == "demo-dance"))
        .expect("a message with a demo-dance reaction");
    (text.ts.clone(), react.ts.clone())
}

#[test]
fn custom_emoji_renders_image_when_ready() {
    let mut rt = runtime();
    open_design(&mut rt);
    let (text_ts, react_ts) = with_emoji(&rt);
    // Message text at 22, reaction pill at 16 (z() turns the 80% measure into 100% px).
    let cases = [(text_ts, "text", z(17.6)), (react_ts, "reaction", z(12.8))];
    let keys = |ts: &str, scope: &str| {
        (
            format!("emoji-box-{scope}-{ts}-demo-dance"),
            format!("emoji-image-{scope}-{ts}-demo-dance"),
        )
    };
    let mut before = Vec::new();
    for (ts, scope, size) in &cases {
        show(&mut rt, ts);
        let box_key = keys(ts, scope).0;
        let e = find(&rt, &box_key).unwrap_or_else(|| panic!("no reserved box {box_key}"));
        assert!(
            (e.rect[2] - size).abs() < 0.6 && (e.rect[3] - size).abs() < 0.6,
            "{scope} box is {:?}, want {size}",
            e.rect
        );
        before.push(e.rect);
    }
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    settle(&mut rt);
    for ((ts, scope, _), was) in cases.iter().zip(before) {
        show(&mut rt, ts);
        let (box_key, img_key) = keys(ts, scope);
        let e = find(&rt, &img_key).unwrap_or_else(|| panic!("no image {img_key}"));
        assert!(find(&rt, &box_key).is_none(), "the box became the image");
        // Same x and size (y follows the scroll offset, which the landing previews above move).
        assert_eq!(
            (e.rect[0], e.rect[2], e.rect[3]),
            (was[0], was[2], was[3]),
            "landing the image moves nothing"
        );
        if *scope == "reaction" {
            // Centred on the pill's cross axis, like the standard glyph.
            let pill = find_exact(&rt, &format!("reaction-{ts}-demo-dance")).expect("the pill");
            let (img_mid, pill_mid) = (
                e.rect[1] + e.rect[3] / 2.0,
                pill.rect[1] + pill.rect[3] / 2.0,
            );
            assert!(
                (img_mid - pill_mid).abs() < 0.6,
                "image at {img_mid}, pill at {pill_mid}"
            );
        }
    }
}

fn find_exact(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn failed_custom_emoji_keeps_name_during_retry() {
    let mut rt = runtime();
    open_design(&mut rt);
    let (ts, _) = with_emoji(&rt);
    let bad = MediaKey("demo:corrupt".into());
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    // A refresh rebuilds the view from core, so the edit is made again before each draw.
    let draw = |rt: &mut Runtime<State>| {
        rt.state.edit_view(|v| {
            let m = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
            let m = std::sync::Arc::make_mut(m);
            m.spans = vec![Span::Emoji(EmojiRef {
                name: "broken".into(),
                unicode: None,
                custom: Some(bad.clone()),
            })];
        });
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        show(rt, &ts);
    };
    let shows_name = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains(":broken:")))
    };
    draw(&mut rt);
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.image_counts().1 == 0 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the failure"
        );
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
        draw(&mut rt);
    }
    assert!(shows_name(&rt) && find(&rt, "emoji-box-text").is_none());
    // The retry is due: it runs (core still holds the bytes, so no new ask) while the name
    // stays, with no empty box in between.
    rt.state.expire_image_failures();
    for _ in 0..30 {
        draw(&mut rt);
        assert!(shows_name(&rt), "the name stays during the retry");
        assert!(
            find(&rt, &format!("emoji-box-text-{ts}-broken")).is_none(),
            "no empty box"
        );
        rt.state.refresh();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn unknown_custom_emoji_shows_name() {
    let mut rt = runtime();
    open_design(&mut rt);
    let ts = with_emoji(&rt).0;
    rt.state.edit_view(|v| {
        let m = v.messages.iter_mut().find(|m| m.ts == ts).unwrap();
        let m = std::sync::Arc::make_mut(m);
        m.spans = vec![Span::Emoji(EmojiRef {
            name: "no-such-emoji".into(),
            unicode: None,
            custom: None,
        })];
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    show(&mut rt, &ts);
    assert!(
        rt.elements().iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|t| t.contains(":no-such-emoji:"))),
        "the :name: text is drawn"
    );
    assert!(find(&rt, &format!("emoji-box-text-{ts}-no-such-emoji")).is_none());
}

#[test]
fn window_hidden_pauses_animation() {
    let mut rt = runtime();
    assert!(!rt.animated_images_paused());
    rt.update(|s, tx| ui::on_visibility(s, false, tx));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.animated_images_paused(),
        "hidden window holds the frames"
    );
    rt.update(|s, tx| ui::on_visibility(s, true, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.animated_images_paused(), "shown again plays on");
}
