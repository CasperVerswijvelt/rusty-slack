//! A message picture decodes near the size of its box in device pixels, and the large view
//! decodes it at its own size again.

use crate::support;
use rune::{Env, ImageCache, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, MediaKey, MessageRow, Source};
use std::sync::Arc;

/// The demo's channel `id` at `scale`, its pictures decoded.
fn open(id: &str, scale: f32) -> Runtime<State> {
    let source = Source::Demo {
        live: false,
        workspace: DemoWorkspace::Main,
    };
    let mut state = State::new(None, Some(source), chrono_tz::Tz::UTC);
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, scale));
    rt.frame(0.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    rt.state.open_channel(id);
    support::wait(&mut rt, id, |s| {
        s.view_state().selected.as_deref() == Some(id) && !s.view_state().messages.is_empty()
    });
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..3 {
        support::wait(rt, "pictures", |s| s.images_settled());
        for _ in 0..20 {
            rt.frame(0.05);
        }
    }
}

/// The newest message `pick` finds something in.
fn newest<T>(rt: &Runtime<State>, pick: impl Fn(&MessageRow) -> Option<T>) -> (String, T) {
    let messages = &rt.state.view_state().messages;
    let found = messages
        .iter()
        .rev()
        .find_map(|m| Some((m.ts.clone(), pick(m)?)));
    found.expect("a message with it")
}

/// The long side of `key`'s decode, and of the box `element` in device pixels.
fn sides(
    rt: &mut Runtime<State>,
    ts: &str,
    element: &str,
    key: &MediaKey,
    scale: f32,
) -> (u32, f32) {
    let at = ts.to_string();
    rt.update(move |_, tx| tx.scroll_into_view(at));
    for _ in 0..40 {
        rt.frame(0.05);
    }
    settle(rt);
    let e = support::info(rt, element).unwrap_or_else(|| panic!("no {element}"));
    let [w, h] = rt.state.image_held_size(key).expect("decoded");
    (w.max(h), e.rect[2].max(e.rect[3]) * scale)
}

/// Not over the box by more than rounding, and not under it unless the source is.
fn near((decoded, drawn): (u32, f32), source: u32, what: &str) {
    let decoded = decoded as f32;
    assert!(
        decoded <= drawn.ceil() + 1.0,
        "{what}: {decoded} for {drawn}"
    );
    let least = drawn.floor().min(source as f32) - 1.0;
    assert!(decoded >= least, "{what}: {decoded} under {drawn}");
}

#[test]
fn a_photo_decodes_near_its_box() {
    for scale in [1.0, 2.0] {
        let mut rt = open("CDEMODSN", scale);
        let (ts, (id, p, source)) = newest(&rt, |m| {
            let f = m.files.iter().find(|f| f.preview.is_some())?;
            let full = f.full.as_ref()?;
            Some((f.id.clone(), f.preview.clone()?, full.w.max(full.h)))
        });
        let got = sides(&mut rt, &ts, &format!("preview-{id}"), &p.key, scale);
        near(got, source, &format!("photo at {scale}"));
    }
}

#[test]
fn a_link_image_decodes_near_its_box() {
    for scale in [1.0, 2.0] {
        let mut rt = open("CDEMOLNK", scale);
        // The demo's 720 x 405.
        let (ts, (id, p)) = newest(&rt, |m| {
            let a = m.attachments.iter().find(|a| {
                a.image
                    .as_ref()
                    .is_some_and(|p| p.preview.key.0 == "demo:image-wide")
            })?;
            Some((a.id, a.image.clone()?.preview))
        });
        let element = format!("attachment-image-{ts}-{id}");
        let got = sides(&mut rt, &ts, &element, &p.key, scale);
        near(got, 720, &format!("link image at {scale}"));
    }
}

#[test]
fn a_poster_decodes_near_its_box() {
    for scale in [1.0, 2.0] {
        let mut rt = open("CDEMOHLP", scale);
        let (ts, (id, p)) = newest(&rt, |m| {
            let f = m.files.iter().find(|f| f.id == "FDEMOCLIP1")?;
            Some((f.id.clone(), f.clip.as_ref()?.poster.clone()?))
        });
        let got = sides(&mut rt, &ts, &format!("preview-{id}"), &p.key, scale);
        near(got, 640, &format!("poster at {scale}"));
    }
}

/// The large view decodes the preview's own key at its source size: from the bytes core holds,
/// or asking for them once when they are gone.
#[test]
fn the_large_view_is_sharp_after_a_small_preview() {
    for gone in [false, true] {
        let mut rt = open("CDEMODSN", 1.0);
        let (ts, (id, p, source)) = newest(&rt, |m| {
            let f = m.files.iter().find(|f| {
                let full = f.full.as_ref();
                let same = full
                    .zip(f.preview.as_ref())
                    .is_some_and(|(a, b)| a.key == b.key);
                // Larger than any box at this scale.
                same && full.is_some_and(|a| a.w.max(a.h) > 400)
            })?;
            let full = f.full.as_ref()?;
            Some((f.id.clone(), f.preview.clone()?, full.w.max(full.h)))
        });
        let (small, _) = sides(&mut rt, &ts, &format!("preview-{id}"), &p.key, 1.0);
        assert!(small < source, "{small} of {source}");
        if gone {
            rt.state.forget_encoded(&p.key);
        }
        let asks = |s: &State| s.media_requests().iter().filter(|k| **k == p.key).count();
        let before = asks(&rt.state);
        rt.click(&format!("preview-open-{id}"));
        support::wait(&mut rt, "the large picture", |s| {
            let held = s.image_held_size(&p.key);
            held.is_some_and(|[w, h]| w.max(h) == source)
        });
        assert_eq!(asks(&rt.state), before + usize::from(gone), "gone {gone}");
    }
}
