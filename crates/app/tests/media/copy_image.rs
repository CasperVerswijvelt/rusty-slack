//! "Copy image": the menus of a picture in a file list and in the large view. Headless, on demo
//! data, with the test clipboard.

use rune::{GpuBudget, ImageCache, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{CopyImage, FileItem, MediaKey, ViewBody, ViewStatus};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::support;
use support::{
    click, demo_runtime_keys, focused_key, has_key, has_text, hover, info, press, settle, wait,
    wait_synced,
};

fn listed(s: &State) -> bool {
    let v = s.view_state();
    !v.files_bar.loading
        && (v.view.as_ref()).is_some_and(|d| d.files().is_some() && d.state == ViewStatus::Ready)
}

fn files(rt: &Runtime<State>) -> Vec<FileItem> {
    let view = rt.state.view_state().view.as_ref().unwrap();
    view.files().unwrap().to_vec()
}

/// The Files view narrowed to type `slug`, decoding images and polling as the app does.
fn view_of(slug: &str) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    // With a GPU budget a decode waits for a GPU to upload to, which a headless run has none of.
    ImageCache::set_gpu_budget(None);
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "files", listed);
    click(&mut rt, "files-chip-type-open");
    click(&mut rt, &format!("files-type-{slug}"));
    wait(&mut rt, "the type", |s| {
        listed(s) && s.view_state().files_bar.kind.is_some()
    });
    rt
}

fn open_menu(rt: &mut Runtime<State>, id: &str) {
    hover(rt, &format!("file-row-{id}"));
    click(rt, &format!("file-row-{id}-more"));
    settle(rt);
}

/// Changes what the listed file `id` copies.
fn set_copy(rt: &mut Runtime<State>, id: &str, copy: CopyImage) {
    // A sync still on its way would publish over the change.
    wait_synced(rt);
    rt.state.edit_view(|v| {
        let data = Arc::make_mut(v.view.as_mut().unwrap());
        let ViewBody::Files(files) = &mut data.body else {
            panic!("not the Files view");
        };
        files.iter_mut().find(|x| x.id == id).unwrap().copy = Some(copy);
    });
    rt.invalidate();
    settle(rt);
}

fn copy_from_row(rt: &mut Runtime<State>, id: &str) {
    open_menu(rt, id);
    click(rt, "row-action-copy-image");
}

/// Runs the app until it puts something on the clipboard or says it will not; the size of the
/// picture copied, after the clipboard took it.
fn finish(rt: &mut Runtime<State>) -> Option<(u32, u32)> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        rt.state.refresh();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        if let Some(mut write) = rt.take_copy_request() {
            write.encode_image().expect("a decoded picture");
            let size = write.content().image().expect("a picture").size();
            assert!(rt.complete_copy(write.id().unwrap(), Ok(())));
            // The answer arrives with a frame, and its toast with the refresh after it.
            rt.frame(1.0 / 60.0);
            rt.state.refresh();
            rt.invalidate();
            settle(rt);
            return Some(size);
        }
        if has_text(rt, FAILED) || has_text(rt, TOO_BIG) {
            return None;
        }
        assert!(
            Instant::now() < deadline,
            "no copy and no toast: {:?}",
            (rt.elements().iter().filter_map(|e| e.text.clone())).collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

const COPIED: &str = "Image copied";
const FAILED: &str = "Couldn't copy the image.";
const TOO_BIG: &str = "This image is too big to copy.";

/// The demo picture's own size, which its row draws much smaller.
fn original_size(f: &FileItem) -> (u32, u32) {
    let copy = f.copy.as_ref().expect("a picture");
    match copy.key.0.as_str() {
        "demo:image-landscape" => (720, 540),
        "demo:image-wide" => (720, 405),
        "demo:image-portrait" => (480, 640),
        "demo:image-square" => (600, 600),
        other => panic!("{other}"),
    }
}

/// The first two listed files that are different demo pictures.
fn two_pictures(rt: &Runtime<State>) -> (FileItem, FileItem) {
    let all: Vec<FileItem> = (files(rt).into_iter())
        .filter(|f| (f.copy.as_ref()).is_some_and(|c| c.key.0.starts_with("demo:image-")))
        .collect();
    let first = all[0].clone();
    let other = (all.iter())
        .find(|f| original_size(f) != original_size(&first))
        .expect("another size")
        .clone();
    (first, other)
}

#[test]
fn only_a_picture_has_the_item() {
    let mut rt = view_of("images");
    let (picture, _) = two_pictures(&rt);
    open_menu(&mut rt, &picture.id);
    assert!(has_key(&rt, "row-action-copy-image"));

    let mut rt = view_of("pdfs");
    let pdf = files(&rt)[0].clone();
    open_menu(&mut rt, &pdf.id);
    assert!(has_key(&rt, "row-action-copy"));
    assert!(!has_key(&rt, "row-action-copy-image"));
}

#[test]
fn it_copies_the_original_not_the_preview() {
    let mut rt = view_of("images");
    let (picture, _) = two_pictures(&rt);
    copy_from_row(&mut rt, &picture.id);
    assert_eq!(finish(&mut rt), Some(original_size(&picture)));
    assert!(has_text(&rt, COPIED));
}

#[test]
fn it_is_not_lost_when_you_leave_while_it_loads() {
    let mut rt = view_of("images");
    let (picture, _) = two_pictures(&rt);
    copy_from_row(&mut rt, &picture.id);
    click(&mut rt, "rail-tile-Home");
    assert_eq!(finish(&mut rt), Some(original_size(&picture)));
}

#[test]
fn a_newer_copy_wins() {
    let mut rt = view_of("images");
    let (first, second) = two_pictures(&rt);
    // With a budget and no GPU the first stays decoding, so it is still on its way.
    let budget = GpuBudget {
        resident: 1 << 20,
        volatile: 1 << 20,
    };
    ImageCache::set_gpu_budget(Some(budget));
    copy_from_row(&mut rt, &first.id);
    assert!(rt.take_copy_request().is_none());
    copy_from_row(&mut rt, &second.id);
    // Lets both decodes through: only the second may reach the clipboard.
    ImageCache::set_gpu_budget(None);
    assert_eq!(finish(&mut rt), Some(original_size(&second)));
    settle(&mut rt);
    assert!(rt.take_copy_request().is_none(), "only the second");
}

#[test]
fn a_copy_key_drops_the_picture_still_on_its_way() {
    let mut rt = view_of("images");
    let (picture, _) = two_pictures(&rt);
    let budget = GpuBudget {
        resident: 1 << 20,
        volatile: 1 << 20,
    };
    ImageCache::set_gpu_budget(Some(budget));
    copy_from_row(&mut rt, &picture.id);
    press(&mut rt, Key::Command('c'), Mods::CMD);
    ImageCache::set_gpu_budget(None);
    settle(&mut rt);
    assert!(rt.take_copy_request().is_none());
}

#[test]
fn a_picture_that_cannot_be_read_says_so_and_copies_nothing() {
    let mut rt = view_of("images");
    let (picture, _) = two_pictures(&rt);
    let broken = CopyImage {
        key: MediaKey("demo:corrupt".into()),
        too_big: false,
    };
    set_copy(&mut rt, &picture.id, broken);
    copy_from_row(&mut rt, &picture.id);
    assert_eq!(finish(&mut rt), None);
    assert!(rt.take_copy_request().is_none());
}

#[test]
fn a_picture_over_the_limit_says_so() {
    let mut rt = view_of("images");
    let (picture, _) = two_pictures(&rt);
    let mut copy = picture.copy.clone().unwrap();
    copy.too_big = true;
    set_copy(&mut rt, &picture.id, copy);
    copy_from_row(&mut rt, &picture.id);
    assert_eq!(finish(&mut rt), None);
    assert!(has_text(&rt, TOO_BIG));
}

#[test]
fn the_large_view_copies_it_too() {
    let mut rt = view_of("images");
    let (picture, _) = two_pictures(&rt);
    click(&mut rt, &format!("file-row-{}", picture.id));
    settle(&mut rt);
    click(&mut rt, "viewer-more");
    assert!(has_key(&rt, "viewer-menu-copy-image"));
    click(&mut rt, "viewer-menu-copy-image");
    // Closing the view does not drop the copy.
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(finish(&mut rt), Some(original_size(&picture)));

    let mut rt = view_of("pdfs");
    let pdf = files(&rt)[0].clone();
    // A PDF has a large view only where PDFs are drawn: say so, for every system. After the
    // sync, which would publish over it.
    wait_synced(&mut rt);
    rt.state.edit_view(|v| v.can_view_pdf = true);
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, &format!("file-row-{}", pdf.id));
    settle(&mut rt);
    click(&mut rt, "viewer-more");
    assert!(has_key(&rt, "viewer-menu-copy"));
    assert!(!has_key(&rt, "viewer-menu-copy-image"));
}

#[test]
fn the_more_menu_opened_from_the_keys_offers_the_pictures() {
    let mut rt = picture_channel(true);
    let (ts, _) = pictured(&rt).expect("a picture");
    // Up to the message with the picture, then Tab to its More button.
    press(&mut rt, Key::Up, Mods::SHIFT);
    let rows = rt.state.view_state().messages.iter().rev();
    for _ in 0..rows.take_while(|m| m.ts != ts).count() {
        press(&mut rt, Key::Up, Mods::NONE);
    }
    settle(&mut rt);
    let more = format!("more-{ts}");
    for _ in 0..20 {
        if focused_key(&rt).as_deref() == Some(more.as_str()) {
            break;
        }
        press(&mut rt, Key::Tab, Mods::NONE);
    }
    assert_eq!(focused_key(&rt), Some(more));
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "menu-copy-image"), "{ts}");
    click(&mut rt, "menu-copy-image");
    assert!(finish(&mut rt).is_some(), "it is on the clipboard");
}

/// The demo channel with pictures, decoding them as the app does.
fn picture_channel(picks_word: bool) -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.state.right_click_picks_word = picks_word;
    rt.poll = Some(ui::poll);
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    ImageCache::set_gpu_budget(None);
    click(&mut rt, "CDEMODSN");
    wait(&mut rt, "a picture", |s| {
        let rows = s.view_state().messages.iter();
        s.view_state().selected.as_deref() == Some("CDEMODSN")
            && rows.flat_map(|m| &m.files).any(|f| f.preview.is_some())
    });
    settle(&mut rt);
    rt
}

/// The timestamp and file of a picture in the open channel.
fn pictured(rt: &Runtime<State>) -> Option<(String, String)> {
    let rows = rt.state.view_state().messages.iter();
    rows.rev().find_map(|m| {
        let file = m.files.iter().find(|f| f.preview.is_some())?;
        Some((m.ts.clone(), file.id.clone()))
    })
}

#[test]
fn a_right_click_on_a_message_picture_offers_it() {
    for picks_word in [true, false] {
        let mut rt = picture_channel(picks_word);
        let (ts, file) = pictured(&rt).expect("a picture");
        let key = format!("preview-{file}");
        let r = info(&rt, &key).expect("drawn").rect;
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        assert!(has_key(&rt, "menu-copy-image"), "{ts} {picks_word}");
        click(&mut rt, "menu-copy-image");
        assert!(finish(&mut rt).is_some(), "it is on the clipboard");
    }
}
