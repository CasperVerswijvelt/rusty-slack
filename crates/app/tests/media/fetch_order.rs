//! Which picture still waiting for a fetch slot goes next: one on screen, however old its ask.
//! The slots are held, so every ask waits and the queue can be read.

use crate::support;
use rune::{Env, ImageCache, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::MediaKey;
use std::any::Any;
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{demo_state, info, settle, settle_frames, wait_state};

const DESIGN: &str = "CDEMODSN";

/// #design at its newest message, none of its pictures fetched.
fn design() -> (Runtime<State>, Box<dyn Any + Send>) {
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    settle(&mut rt);
    let held = rt.state.hold_media_fetches();
    rt.state.record_commands();
    open(&mut rt, DESIGN);
    (rt, held)
}

/// Opens the channel `id` at its newest message and waits for every ask to be in the queue.
fn open(rt: &mut Runtime<State>, id: &'static str) {
    rt.click(id);
    wait_state(&mut rt.state, id, |s| {
        s.view_state().selected.as_deref() == Some(id) && !s.view_state().messages.is_empty()
    });
    rt.invalidate();
    settle_frames(rt);
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    rt.update(move |_, tx| tx.scroll_into_view(ts));
    settle_frames(rt);
    queued(rt);
}

fn queued(rt: &mut Runtime<State>) {
    wait_state(&mut rt.state, "the asks in the queue", |s| {
        let queue = s.media_queue();
        s.media_requests().iter().all(|k| queue.contains(k))
    });
}

/// The preview keys of the pictures in the window.
fn in_view(rt: &Runtime<State>) -> Vec<MediaKey> {
    let messages = &rt.state.view_state().messages;
    (messages.iter().flat_map(|m| &m.files))
        .filter(|f| {
            let at = info(rt, &format!("preview-{}", f.id));
            at.is_some_and(|e| e.rect[1] + e.rect[3] > 0.0 && e.rect[1] < 800.0)
        })
        .filter_map(|f| Some(f.preview.as_ref()?.key.clone()))
        .collect()
}

#[test]
fn a_picture_back_in_view_goes_before_those_passed() {
    let (mut rt, _held) = design();
    let first = rt.state.media_requests();
    open(&mut rt, "CDEMOLNK");
    let passed: Vec<MediaKey> = (rt.state.media_requests().into_iter())
        .filter(|k| !first.contains(k))
        .collect();
    assert!(!passed.is_empty(), "nothing new in #links");
    open(&mut rt, DESIGN);
    // What a wake does.
    rt.update(|_, _| {});
    settle_frames(&mut rt);
    let seen = in_view(&rt);
    assert!(!seen.is_empty(), "no picture in view");
    let queue = rt.state.media_queue();
    let place = |key: &MediaKey| queue.iter().position(|k| k == key).expect("waiting");
    let last_seen = seen.iter().map(place).max().unwrap();
    let first_passed = passed.iter().map(place).min().unwrap();
    assert!(
        last_seen < first_passed,
        "{last_seen} {first_passed} in {queue:?}"
    );
}

#[test]
fn the_large_view_fetches_its_picture_before_the_neighbours() {
    let (mut rt, _held) = design();
    // Three pictures in a row near the end of #design: the middle one has both neighbours.
    let [before, shown, after] = ["FDEMO291I", "FDEMO294I", "FDEMO297I"];
    let full = |rt: &Runtime<State>, id: &str| {
        let messages = &rt.state.view_state().messages;
        let file = messages.iter().flat_map(|m| &m.files).find(|f| f.id == id);
        file.expect(id)
            .full
            .as_ref()
            .expect("a picture")
            .key
            .clone()
    };
    let [a, own, b] = [before, shown, after].map(|id| full(&rt, id));
    // The demo's previews are the full pictures, and the rows behind the large view are drawn
    // after it: give the rows keys of their own, as Slack's thumbnails have.
    let mut view = rt.state.view_state().clone();
    for row in &mut view.messages {
        for file in &mut Arc::make_mut(row).files {
            if let Some(preview) = &mut file.preview {
                preview.key.0.push_str("#row");
            }
        }
    }
    rt.update(move |s, tx| s.wake_with(view, tx));
    settle_frames(&mut rt);
    let at = format!("preview-{shown}");
    // Its preview into the middle of the list.
    for _ in 0..40 {
        let r = info(&rt, &at).expect("mounted").rect;
        let off = r[1] + r[3] / 2.0 - 390.0;
        if off.abs() < 40.0 {
            break;
        }
        rt.wheel(700.0, 300.0, -off);
        settle_frames(&mut rt);
    }
    let r = info(&rt, &at).expect("mounted").rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle_frames(&mut rt);
    assert_eq!(rt.state.viewer_file(), Some(shown));
    // No `wait_state` here: it takes core's view, and the rows' keys with it.
    let deadline = Instant::now() + support::scaled(Duration::from_secs(10));
    loop {
        rt.update(|_, _| {});
        settle_frames(&mut rt);
        let queue = rt.state.media_queue();
        if [&a, &own, &b].iter().all(|k| queue.contains(k)) {
            break;
        }
        assert!(Instant::now() < deadline, "not all waiting: {queue:?}");
        rt.state
            .settle_cores(support::scaled(Duration::from_secs(10)));
    }
    let queue = rt.state.media_queue();
    let place = |key: &MediaKey| queue.iter().position(|k| k == key).expect("waiting");
    assert!(
        place(&own) < place(&a) && place(&own) < place(&b),
        "{} {} {} in {queue:?}",
        place(&a),
        place(&own),
        place(&b)
    );
}
