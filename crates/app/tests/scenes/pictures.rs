//! The picture scenes: a GIF message (title, caret, image) open and folded, an uploaded image
//! with its file name and caret, the GIF in the viewer after one click zoom, the viewer in the
//! middle of a sequence, and a message with "Download all".

use super::shell::{design_images, hover_key, image_viewer, settle_images};
use super::{clip_rig, open_channel, support, type_text, wait};
use rune::{ImageCache, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{FileRow, MessageRow};
use std::sync::Arc;

/// Draws until every preview and avatar asked for is decoded, then lets the motion finish.
fn settle(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        rt.state.refresh();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        if rt.state.images_settled() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out: the images {:?} {:?}",
            rt.state.image_counts(),
            rt.state.view_state().selected
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    frames(rt);
}

fn frames(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

fn gif_ts(rt: &Runtime<State>) -> String {
    rt.state.view_state().messages.last().unwrap().ts.clone()
}

/// The demo's clips: videos and sounds of #help-desk.
pub fn clips(rt: &mut Runtime<State>) {
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    open_channel(rt, "CDEMOHLP");
    settle(rt);
}

/// One message holding two voice messages of one name, and two videos of one name.
pub fn clips_one_name(rt: &mut Runtime<State>) {
    clips(rt);
    rt.state.edit_view(|v| {
        let voice = |f: &FileRow| f.id == "FDEMOCLIP2";
        let m = (v.messages.iter_mut().rev())
            .find(|m| m.files.iter().any(voice))
            .expect("the voice message");
        let m = Arc::make_mut(m);
        let mut twin = m.files.iter().find(|f| voice(f)).expect("it").clone();
        twin.id = "FTWIN".into();
        m.files.push(twin);
        let video = |f: &&FileRow| f.id == "FDEMOCLIP1";
        let video = v.messages.iter().flat_map(|m| m.files.iter()).find(video);
        let video = video.expect("the video").clone();
        let m = (v.messages.iter_mut().rev())
            .find(|m| m.files.iter().any(voice))
            .expect("the voice message");
        for id in ["FVIDEO", "FVIDEOTWIN"] {
            let mut twin = video.clone();
            twin.id = id.into();
            Arc::make_mut(m).files.push(twin);
        }
    });
    // Not `settle`: it takes core's view again, which has one voice message.
    rt.invalidate();
    for _ in 0..3 {
        rt.frame(0.05);
    }
}

#[test]
fn two_videos_of_one_name_fold_by_different_names() {
    let mut rt = support::demo_runtime();
    clips_one_name(&mut rt);
    let mut names: Vec<String> = (rt.elements().into_iter())
        .filter_map(|e| e.label.clone())
        .filter(|l| l.starts_with("Collapse bench-run.mp4"))
        .collect();
    assert!(names.len() >= 2, "{names:?}");
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all, "{names:?}");
}

/// The GIF of #links, the last message.
pub fn gif(rt: &mut Runtime<State>) {
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    open_channel(rt, "CDEMOLNK");
    settle(rt);
}

/// As [`gif`], folded by its caret.
pub fn folded(rt: &mut Runtime<State>) {
    gif(rt);
    let ts = gif_ts(rt);
    rt.click(&format!("fold-pic-{ts}-a1"));
    frames(rt);
}

/// Every picture of #links folded with `/collapse`.
pub fn collapsed(rt: &mut Runtime<State>) {
    gif(rt);
    type_text(rt, "/collapse ");
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
    wait(rt, "the fold", |s| s.view_state().fold_all.is_some());
    settle(rt);
}

/// The composer's picker on its GIFs tab, the featured GIFs loaded.
pub fn gif_picker(rt: &mut Runtime<State>) {
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    wait(rt, "the GIF pref", |s| s.view_state().gifs_allowed);
    rt.click("composer-emoji");
    rt.click("picker-kind-gifs");
    wait(rt, "the GIFs", |s| {
        let gifs = s.view_state().gifs.as_ref();
        gifs.is_some_and(|g| !g.tiles.is_empty())
    });
    settle(rt);
}

/// A GIF picked in [`gif_picker`], waiting in the composer.
pub fn gif_picked(rt: &mut Runtime<State>) {
    gif_picker(rt);
    rt.click("gif-tile-1");
    wait(rt, "the strip", |s| {
        !s.view_state().pending_files.is_empty()
    });
    settle(rt);
}

/// An uploaded image of #design with its name and caret, the list scrolled a little up.
pub fn upload(rt: &mut Runtime<State>) {
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    open_channel(rt, "CDEMODSN");
    settle(rt);
    let to = rt.scroll_max_f64("message-list").unwrap().1 as f32 - 120.0;
    rt.update(|_, tx| tx.scroll_to_instant("message-list", 0.0, to));
    settle(rt);
}

/// The GIF open in the viewer, one click on it (zoom to the larger of 100% and twice the fit).
pub fn viewer(rt: &mut Runtime<State>) {
    gif(rt);
    let ts = gif_ts(rt);
    rt.click(&format!("preview-pic-{ts}-a1"));
    wait(rt, "the viewer", |s| s.viewer_file().is_some());
    frames(rt);
    rt.click("viewer-image");
    frames(rt);
}

/// Scrolls #design to its newest message that `wanted` picks; its ts.
fn design_message(rt: &mut Runtime<State>, wanted: impl Fn(&MessageRow) -> bool) -> String {
    design_images(rt);
    let ts = (rt.state.view_state().messages.iter().rev())
        .find(|m| wanted(m))
        .expect("the message")
        .ts
        .clone();
    let to = ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(to));
    settle_images(rt);
    ts
}

/// The viewer on a picture with others of #design before and after it: side buttons and count.
pub fn viewer_sequence(rt: &mut Runtime<State>) {
    // The newest picture, then one step back.
    image_viewer(rt);
    rt.click("viewer-prev");
    wait(rt, "the step", |s| s.viewer_file() == Some("FDEMO294I"));
    settle_images(rt);
}

/// A message of #design with two files, the pointer on it: "Download all" shows.
pub fn download_all(rt: &mut Runtime<State>) {
    let ts = design_message(rt, |m| m.files.len() == 2);
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    hover_key(rt, &ts);
    frames(rt);
}

/// `file` of #help-desk playing in the bar, with another channel open.
fn clip_away(rt: &mut Runtime<State>, file: &str) {
    // The bar follows the clip from the window's frames.
    rt.poll = Some(rusty_slack::ui::poll);
    clips(rt);
    let players = clip_rig::fake_players(&mut rt.state);
    clip_rig::play(rt, file);
    // Part of the way in, so the slider shows it.
    clip_rig::player(&players, 0).borrow_mut().time = 4.0;
    let other = clip_rig::other_channel(rt);
    clip_rig::open(rt, &other);
    settle(rt);
    assert!(support::info(rt, "clip-bar").is_some(), "no bar");
}

/// A voice clip's bar.
pub fn voice_away(rt: &mut Runtime<State>) {
    clip_away(rt, clip_rig::VOICE);
}

/// A video's bar.
pub fn video_away(rt: &mut Runtime<State>) {
    clip_away(rt, clip_rig::VIDEO);
}
