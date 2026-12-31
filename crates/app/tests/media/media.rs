//! Avatars, image previews and file cards, headless on demo data (#design has an image on every
//! third message and a PDF or zip on every tenth).

use rune::{Env, ImageCache, Runtime};
use rusty_slack::ui::{self, State, theme::z};
use slack_core::{Command, DemoWorkspace, DownloadState, FilesCommand, MediaKey, Source};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DESIGN: &str = "CDEMODSN";

fn runtime() -> Runtime<State> {
    let mut state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    state.record_commands();
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

/// Refreshes and draws until `done` holds after the final frames too: a draw can ask for more
/// (core also forgets an ask dropped before launch, and only a draw asks again).
fn wait(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + crate::support::scaled(Duration::from_secs(10));
    loop {
        if done(&rt.state) {
            rt.invalidate();
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
            if done(&rt.state) {
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}: settled={} counts={:?} asked={}",
            rt.state.images_settled(),
            rt.state.image_counts(),
            rt.state.media_requests().len()
        );
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

/// Every image the tests wait on: settled, with a decoded handle for every key asked for.
fn all_decoded(s: &State) -> bool {
    s.images_settled() && s.image_counts().0 > 2 && s.all_requested_images_decoded()
}

fn open_design(rt: &mut Runtime<State>) {
    rt.click(DESIGN);
    wait(rt, "#design", |s| {
        s.view_state().selected.as_deref() == Some(DESIGN)
    });
}

fn info(rt: &Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// Scrolls the list until the message `ts` is on screen, then finds element `key`.
fn find(rt: &mut Runtime<State>, ts: &str, key: &str) -> rune::ElementInfo {
    rt.update(|_, tx| tx.scroll_into_view(ts.to_string()));
    for _ in 0..40 {
        rt.frame(0.05);
    }
    info(rt, key).unwrap_or_else(|| panic!("no element {key}"))
}

/// Frames until nothing is on its way out. While something is (a picture's placeholder fading
/// behind the picture that just loaded, the channel left behind) every row that enters runs the
/// view, and how long that lasts past the wait depends on how fast the machine decoded.
fn faded(rt: &mut Runtime<State>) {
    for _ in 0..600 {
        if !rt.elements().iter().any(|e| e.exiting) {
            return;
        }
        rt.frame(1.0 / 60.0);
    }
    panic!("something never finished leaving");
}

/// Scrolls the channel list: rows must enter without a run of the view.
fn scroll_mounts_only(rt: &mut Runtime<State>, what: &str) {
    scroll_mounts_only_at(rt, what, (500.0, 400.0));
}

/// [`scroll_mounts_only`] for the list under `(x, y)`.
fn scroll_mounts_only_at(rt: &mut Runtime<State>, what: &str, (x, y): (f32, f32)) {
    let pills =
        |rt: &Runtime<State>| ["latest-pill", "thread-latest-pill"].map(|k| info(rt, k).is_some());
    let (before, had) = (rt.stats, pills(rt));
    for _ in 0..60 {
        rt.wheel(x, y, 40.0);
        rt.frame(1.0 / 60.0);
    }
    // The pill that comes as the end gets far is the one run of the view allowed.
    let came = u64::from(had != pills(rt));
    assert_eq!(
        rt.stats.rebuilds,
        before.rebuilds + came,
        "{what}: the view rebuilt"
    );
    assert!(rt.stats.remounts > before.remounts, "{what}: rows entered");
}

/// #design in a window `width` wide, its pictures decoded and nothing on its way out.
fn design_at(width: f32) -> Runtime<State> {
    let mut rt = runtime();
    rt.set_viewport((width, 800.0), 1.0);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    open_design(&mut rt);
    wait(&mut rt, "#design's pictures", all_decoded);
    faded(&mut rt);
    rt
}

fn list_width(rt: &Runtime<State>) -> f32 {
    info(rt, "message-list").expect("the list").rect[2]
}

/// Opens the thread of the newest message of #design that has a picture and replies.
fn open_picture_thread(rt: &mut Runtime<State>) {
    let ts = rt
        .state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| m.reply_count > 0 && m.files.iter().any(|f| f.preview.is_some()))
        .expect("a thread under a picture")
        .ts
        .clone();
    let key = format!("replies-{ts}");
    let at = (0..200).find_map(|_| {
        let [x, top, w, h] = info(rt, "message-list").expect("the list").rect;
        let shown = info(rt, &key).map(|e| e.rect);
        let inside = |r: &[f32; 4]| r[1] > top + 40.0 && r[1] + r[3] < top + h - 40.0;
        if let Some(r) = shown.filter(inside) {
            return Some((r[0] + 20.0, r[1] + r[3] / 2.0));
        }
        let by = if shown.is_none_or(|r| r[1] <= top + 40.0) {
            150.0
        } else {
            -150.0
        };
        rt.wheel(x + w / 2.0, top + h / 2.0, by);
        for _ in 0..30 {
            rt.frame(0.05);
        }
        None
    });
    let (x, y) = at.expect("the reply count in sight");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // Off every row: a still pointer over a scrolling list hovers, which runs the view.
    rt.pointer_move(5.0, 5.0);
    wait(rt, "the thread", |s| {
        s.view_state().thread.is_some() && all_decoded(s)
    });
    faded(rt);
}

fn thread_list(rt: &Runtime<State>) -> [f32; 4] {
    let root = &rt.state.view_state().thread.as_ref().unwrap().root_ts;
    let list = info(rt, &format!("thread-list-{root}"));
    list.expect("the thread's list").rect
}

/// The demo's threads are too short to scroll: the open one gets forty replies, the channel's
/// picture messages over and over.
fn fill_thread_with_pictures(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| {
        let pictures: Vec<_> = v
            .messages
            .iter()
            .filter(|m| m.files.iter().any(|f| f.preview.is_some()))
            .cloned()
            .collect();
        let thread = v.thread.as_mut().expect("the thread");
        let root: f64 = thread.root_ts.parse().expect("a ts");
        for (i, m) in pictures.iter().cycle().take(40).enumerate() {
            let mut reply = (**m).clone();
            reply.ts = format!("{:.6}", root + 1.0 + i as f64);
            reply.reply_count = 0;
            thread.rows.push(Arc::new(reply));
        }
    });
    rt.invalidate();
    wait(rt, "the replies' pictures", all_decoded);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    faded(rt);
}

/// A row entering the list must not rebuild the view while pictures are mounted: that frame
/// costs several times one that only mounts the row (`design_bench` in `scroll_bench.rs`).
#[test]
fn scrolling_past_pictures_only_mounts_rows() {
    let mut rt = design_at(1200.0);
    assert!(list_width(&rt) >= 700.0);
    scroll_mounts_only(&mut rt, "a wide list");

    let mut rt = design_at(800.0);
    assert!(list_width(&rt) < 700.0);
    scroll_mounts_only(&mut rt, "a narrow list");

    let mut rt = design_at(1600.0);
    open_picture_thread(&mut rt);
    scroll_mounts_only(&mut rt, "beside a thread with a picture");
    fill_thread_with_pictures(&mut rt);
    let [x, y, w, h] = thread_list(&rt);
    let shown = rt
        .elements()
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("preview-")))
        .filter(|e| e.rect[0] >= x && e.rect[1] < y + h && e.rect[1] + e.rect[3] > y)
        .count();
    assert!(shown > 0, "the thread pane shows no picture");
    scroll_mounts_only_at(&mut rt, "the thread's own list", (x + w / 2.0, y + h / 2.0));

    // Scrolling while the pictures land: each lands in a frame the wheel asks for, where a
    // placeholder taken out would fade, and nothing may stay behind to fade.
    let mut rt = runtime();
    open_design(&mut rt);
    faded(&mut rt);
    // Nothing decodes without a cache: it comes after the first frame drawn in the loop, so
    // that the placeholders are replaced in there.
    let mut held = true;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !all_decoded(&rt.state) {
        assert!(Instant::now() < deadline, "the pictures never landed");
        std::thread::sleep(Duration::from_millis(10));
        rt.state.refresh();
        rt.invalidate();
        rt.wheel(800.0, 400.0, 20.0);
        rt.frame(1.0 / 60.0);
        let leaving = rt.elements().iter().filter(|e| e.exiting).count();
        assert_eq!(leaving, 0, "a placeholder faded out");
        if std::mem::take(&mut held) {
            assert!(!rt.state.media_requests().is_empty(), "nothing on screen");
            assert_eq!(rt.state.image_counts().0, 0, "a picture already");
            rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
        }
    }
    assert!(!held, "no placeholder was replaced while scrolling");
    wait(&mut rt, "#design's pictures", all_decoded);
    scroll_mounts_only(&mut rt, "as the pictures land");
}

#[test]
fn avatar_requests_media_once() {
    let mut rt = runtime();
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    let asked = rt.state.media_requests();
    let avatar = rt
        .state
        .view_state()
        .messages
        .iter()
        .find_map(|m| m.avatar.clone())
        .expect("a message with an avatar");
    assert!(asked.contains(&avatar), "the visible avatar was asked for");
    let mut unique = asked.clone();
    unique.sort_by(|a, b| a.0.cmp(&b.0));
    unique.dedup();
    assert_eq!(unique.len(), asked.len(), "each key once: {asked:?}");
    // More frames, a rebuild and a core wake add no request.
    rt.invalidate();
    for _ in 0..5 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.media_requests().len(), asked.len());
    // Landing: the bytes decode into an image through the injected cache.
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    wait(&mut rt, "avatars", |s| s.images_settled());
    let count = |k: &MediaKey| rt.state.media_requests().iter().filter(|x| *x == k).count();
    assert_eq!(count(&avatar), 1);
}

#[test]
fn image_preview_reserves_final_size() {
    let mut rt = runtime();
    open_design(&mut rt);
    let (ts, key, w, h) = {
        let v = rt.state.view_state();
        let m = v
            .messages
            .iter()
            .rev()
            .find(|m| m.files.iter().any(|f| f.preview.is_some()))
            .expect("an image file");
        let f = m.files.iter().find(|f| f.preview.is_some()).unwrap();
        let p = f.preview.as_ref().unwrap();
        (
            m.ts.clone(),
            format!("preview-{}", f.id),
            p.display_w,
            p.display_h,
        )
    };
    let size = |rt: &mut Runtime<State>| {
        let e = find(rt, &ts, &key);
        (e.rect[2], e.rect[3])
    };
    let want = (z(w as f32), z(h as f32));
    let before = size(&mut rt);
    assert!((before.0 - want.0).abs() < 0.6 && (before.1 - want.1).abs() < 0.6);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    wait(&mut rt, "previews", |s| s.images_settled());
    assert_eq!(size(&mut rt), before, "landing the image moves nothing");
}

#[test]
fn download_button_sends_command() {
    let mut rt = runtime();
    open_design(&mut rt);
    let (ts, id) = {
        let v = rt.state.view_state();
        let m = v
            .messages
            .iter()
            .rev()
            .find(|m| m.files.iter().any(|f| f.preview.is_none()))
            .expect("a file card");
        let f = m.files.iter().find(|f| f.preview.is_none()).unwrap();
        (m.ts.clone(), f.id.clone())
    };
    let key = format!("download-{id}");
    // No downloads folder (tests, snaps, agents): the button is disabled.
    assert!(find(&mut rt, &ts, &key).disabled);
    assert!(!rt.state.view_state().can_download);
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(!info(&rt, &key).expect("button").disabled);
    let r = find(&mut rt, &ts, &key).rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    let sent = rt.state.sent_commands();
    assert!(
        sent.iter().any(
            |c| matches!(c, Command::Files(FilesCommand::Download { channel, ts: t, file_id })
            if channel == DESIGN && *t == ts && *file_id == id)
        ),
        "sent: {sent:?}"
    );
    // Running: waits, and keeps the focus. Done: the same button opens.
    rt.update(|_, tx| tx.focus(key.clone(), true));
    rt.state
        .edit_view(|v| _ = v.downloads.insert(id.clone(), DownloadState::Running));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(info(&rt, &key).expect("button").disabled);
    rt.state
        .edit_view(|v| _ = v.downloads.insert(id.clone(), DownloadState::Done));
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    // Done: Download says Open, and Show in the file manager joins it.
    assert!(info(&rt, &format!("reveal-{id}")).is_some());
    let open = info(&rt, &key).expect("Open");
    assert!(!open.disabled && open.focused);
    let r = find(&mut rt, &ts, &key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.sent_commands().iter().any(
            |c| matches!(c, Command::Files(FilesCommand::OpenDownload { file_id, reveal: false }) if *file_id == id)
        )
    );
}

#[test]
fn mark_as_read_hands_the_focus_to_the_message_box() {
    let mut rt = runtime();
    rt.state.open_channel("CDEMOFIRE");
    wait(&mut rt, "the bar", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOFIRE")
            && s.view_state().unread_bar.is_some()
    });
    rt.update(|_, tx| tx.focus("unread-bar-mark", true));
    rt.frame(1.0 / 60.0);
    crate::support::space(&mut rt);
    let focused = crate::support::focused_key(&rt);
    assert_eq!(focused.as_deref(), Some("composer-input"));
}

#[test]
fn undecodable_image_keeps_the_placeholder() {
    let mut rt = runtime();
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    let bad = MediaKey("demo:corrupt".into());
    let good = rt
        .state
        .view_state()
        .messages
        .iter()
        .find_map(|m| m.avatar.clone())
        .expect("an avatar");
    assert!(rt.state.image_size(&bad).is_none());
    // Asks for it too. Its bytes may already be in core, so it can decode before the next line
    // (it did on the Windows CI runner).
    rt.state.image_size(&good);
    // A draw asks again for a key core forgot, and nothing draws the corrupt one: ask each round.
    wait(&mut rt, "decode", |s| {
        s.image_size(&bad);
        s.images_settled() && s.image_counts().1 == 1
    });
    assert_eq!(rt.state.image_counts().1, 1, "the corrupt key failed");
    assert!(rt.state.image_size(&bad).is_none(), "no empty image for it");
    assert!(rt.state.image_size(&good).is_some());
    // The failure is not asked again within the retry interval.
    let asks = |rt: &Runtime<State>| {
        let n = rt.state.media_requests();
        n.iter().filter(|k| **k == bad).count()
    };
    let asked = asks(&rt);
    assert!(asked >= 1);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert!(rt.state.image_size(&bad).is_none());
    assert_eq!(asks(&rt), asked);
}

/// One more draw and wake that touches no avatar: handles drawn before it age by an epoch.
fn age(rt: &mut Runtime<State>, decoy: &MediaKey) {
    rt.state.image_size(decoy);
    rt.state.refresh();
}

fn avatar_keys(rt: &Runtime<State>) -> Vec<MediaKey> {
    let mut keys: Vec<MediaKey> = rt
        .state
        .view_state()
        .messages
        .iter()
        .filter_map(|m| m.avatar.clone())
        .collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0));
    keys.dedup();
    keys
}

#[test]
fn image_handles_are_evicted() {
    let mut rt = runtime();
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    wait(&mut rt, "avatars", all_decoded);
    let decoy = MediaKey("demo:decoy".into());
    // Below one avatar, and drawn two epochs ago: all go.
    rt.state.set_image_budget(1);
    age(&mut rt, &decoy);
    age(&mut rt, &decoy);
    assert_eq!(rt.state.image_counts().0, 0);
}

#[test]
fn visible_images_are_never_evicted() {
    let mut rt = runtime();
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    wait(&mut rt, "avatars", all_decoded);
    let all = rt.state.image_counts().0;
    let asked = rt.state.media_requests().len();
    // Far under what the visible set needs: it stays, and nothing is decoded again.
    rt.state.set_image_budget(1);
    for _ in 0..5 {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        rt.state.refresh();
    }
    assert_eq!(rt.state.image_counts().0, all);
    assert_eq!(rt.state.media_requests().len(), asked);
}

#[test]
fn evicted_image_reloads_without_extra_wake() {
    let mut rt = runtime();
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    wait(&mut rt, "avatars", all_decoded);
    let good = avatar_keys(&rt).remove(0);
    let decoy = MediaKey("demo:decoy".into());
    rt.state.set_image_budget(1);
    age(&mut rt, &decoy);
    age(&mut rt, &decoy);
    assert!(rt.state.image_counts().0 == 0, "evicted");
    rt.state.set_image_budget(64 * 1024 * 1024);
    let asked = |rt: &Runtime<State>| {
        rt.state
            .media_requests()
            .iter()
            .filter(|k| **k == good)
            .count()
    };
    let before = asked(&rt);
    // Core holds the bytes: the next draw loads them itself. No refresh, as no core wake comes.
    let deadline = Instant::now() + crate::support::scaled(Duration::from_secs(10));
    while rt.state.image_size(&good).is_none() {
        assert!(
            Instant::now() < deadline,
            "the evicted avatar never came back"
        );
        std::thread::sleep(Duration::from_millis(10));
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(asked(&rt), before, "no LoadMedia round trip");
}
