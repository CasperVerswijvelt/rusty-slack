//! The image viewer: clicking an inline image opens it, Esc closes it. Headless, on demo data.

use std::sync::Arc;

use rune::{Color, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, FilesCommand, PdfCommand, PdfPicture};

use crate::{support, viewer_pdf};
use support::title_bar::{BUTTONS, assert_clear, set_insets};
use support::{demo_runtime_keys, focused_key, has_key, info, press, settle, wait};

/// #design opened and scrolled to an inline image: the runtime and the file id.
fn on_image() -> (Runtime<State>, String) {
    let mut rt: Runtime<State> = demo_runtime_keys();
    rt.click("CDEMODSN");
    wait(&mut rt, "#design", |s| {
        s.view_state().selected.as_deref() == Some("CDEMODSN")
    });
    let (ts, id) = {
        let m = rt
            .state
            .view_state()
            .messages
            .iter()
            .rev()
            .find(|m| m.files.iter().any(|f| f.preview.is_some()))
            .expect("an image");
        let f = m.files.iter().find(|f| f.preview.is_some()).unwrap();
        (m.ts.clone(), f.id.clone())
    };
    rt.update(|_, tx| tx.scroll_into_view(ts));
    settle(&mut rt);
    (rt, id)
}

#[test]
fn clicking_an_image_opens_the_viewer_and_escape_closes_it() {
    let (mut rt, id) = on_image();
    assert!(!has_key(&rt, "viewer"));
    rt.click(&format!("preview-{id}"));
    settle(&mut rt);
    assert!(has_key(&rt, "viewer"));
    assert_eq!(rt.state.viewer_file(), Some(id.as_str()));
    assert!(has_key(&rt, "viewer-download") && has_key(&rt, "viewer-close"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "viewer"));
    assert_eq!(rt.state.viewer_file(), None);
    assert_eq!(focused_key(&rt), Some(format!("preview-open-{id}")));
}

/// Its controls are below the title bar, where the window buttons of Windows and Linux are.
#[test]
fn the_top_controls_are_clear_of_the_window_buttons() {
    let (mut rt, id) = on_image();
    rt.state.draw_as("windows");
    rt.click(&format!("preview-{id}"));
    settle(&mut rt);
    set_insets(&mut rt, 0.0, BUTTONS);
    assert!(info(&rt, "viewer-close").is_some());
    assert_clear(&rt, 1200.0, BUTTONS, "the picture viewer");
}

#[test]
fn a_picture_deleted_while_open_has_no_download() {
    let (mut rt, id) = on_image();
    rt.state.edit_view(|v| v.can_download = true);
    rt.click(&format!("preview-{id}"));
    settle(&mut rt);
    let disabled = |rt: &Runtime<State>| info(rt, "viewer-download").expect("download").disabled;
    assert!(!disabled(&rt));
    rt.state
        .edit_view(|v| v.deleted_files = Arc::new([id].into()));
    rt.invalidate();
    settle(&mut rt);
    assert!(disabled(&rt));
}

#[test]
fn dragging_on_the_image_does_not_open_it() {
    let (mut rt, id) = on_image();
    let r = info(&rt, &format!("preview-{id}")).expect("image").rect;
    rt.pointer_move(r[0] + 20.0, r[1] + 40.0);
    rt.pointer_down(r[0] + 20.0, r[1] + 40.0);
    rt.pointer_move(r[0] + r[2] + 80.0, r[1] + 40.0);
    rt.pointer_up(r[0] + r[2] + 80.0, r[1] + 40.0);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_file(), None);
}

#[test]
fn the_download_button_on_the_image_downloads_and_does_not_open_the_viewer() {
    let (mut rt, id) = on_image();
    rt.state.record_commands();
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    let r = info(&rt, &format!("preview-{id}")).expect("image").rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    // Not `rt.click`: it finishes all animations first, which takes the list back to its end
    // and the button under the stuck day chip.
    support::click(&mut rt, &format!("preview-download-{id}"));
    settle(&mut rt);
    assert!(rt.state.sent_commands().iter().any(
        |c| matches!(c, Command::Files(FilesCommand::Download { file_id, .. }) if *file_id == id)
    ));
    assert_eq!(rt.state.viewer_file(), None);
}

/// The reader's node of element `key`.
fn node(rt: &Runtime<State>, key: &str) -> rune::a11y::Node {
    let nodes = rt.accessibility_tree().nodes.into_iter();
    let found = nodes.map(|(_, n)| n).find(|n| n.author_id() == Some(key));
    found.unwrap_or_else(|| panic!("{key} not in the tree"))
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

#[test]
fn the_arrows_pan_a_zoomed_picture_and_leave_a_fitted_one() {
    let (mut rt, id) = on_image();
    open(&mut rt, &id);
    let fitted = rect(&rt, "viewer-image");
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Down);
    assert_eq!(rect(&rt, "viewer-image"), fitted);
    rt.click("viewer-image");
    settle(&mut rt);
    let zoomed = rect(&rt, "viewer-image");
    assert!(zoomed[2] > fitted[2], "a click zooms in");
    key(&mut rt, Key::Right);
    key(&mut rt, Key::Down);
    let panned = rect(&rt, "viewer-image");
    assert_ne!(panned, zoomed);
    assert_eq!(panned[2], zoomed[2], "panned, not zoomed");
    assert_eq!(rt.state.viewer_file(), Some(id.as_str()));
}

#[test]
fn the_zoom_slider_takes_focus_and_keys() {
    let (mut rt, id) = on_image();
    open(&mut rt, &id);
    let size = (1200.0, 800.0);
    let percent = |rt: &Runtime<State>| rt.state.viewer_percent(size).unwrap();
    let fit = percent(&rt);
    rt.update(|_, tx| tx.focus("viewer-zoom-slider", true));
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("viewer-zoom-slider"));
    key(&mut rt, Key::Right);
    let in_one = percent(&rt);
    assert!(in_one > fit);
    let value = format!("{in_one}%");
    assert_eq!(
        node(&rt, "viewer-zoom-slider").value(),
        Some(value.as_str())
    );
    key(&mut rt, Key::Left);
    assert_eq!(percent(&rt), fit);
    key(&mut rt, Key::PageUp);
    assert!(percent(&rt) > in_one, "a page key steps further");
    key(&mut rt, Key::PageDown);
    assert_eq!(percent(&rt), fit);
    key(&mut rt, Key::End);
    assert!(percent(&rt) >= in_one);
    key(&mut rt, Key::Home);
    assert_eq!(percent(&rt), fit);
}

#[test]
fn the_keys_of_a_pdf_pan_it_when_zoomed_and_turn_its_pages_otherwise() {
    let mut rt = viewer_pdf::dm(true);
    support::click(&mut rt, &format!("file-open-{}", viewer_pdf::PDF));
    settle(&mut rt);
    viewer_pdf::show(&mut rt, 1, 14, None);
    let picture = PdfPicture {
        page: 1,
        width: 1600,
        height: 2400,
        pixels: vec![255; 1600 * 2400 * 4].into(),
        text: None,
    };
    // As a wake-up of core's brings it: the page shows.
    let mut v = rt.state.view_state().clone();
    let p = v.pdf_view.as_mut().unwrap();
    (p.picture, p.loading) = (Some(picture), false);
    rt.update(|s, tx| s.wake_with(v, tx));
    settle(&mut rt);
    let turns = |rt: &Runtime<State>| -> Vec<i32> {
        let commands = viewer_pdf::pdf_commands(rt).into_iter();
        commands
            .filter_map(|c| match c {
                PdfCommand::Page { step } => Some(step),
                _ => None,
            })
            .collect()
    };
    key(&mut rt, Key::Right);
    assert_eq!(turns(&rt), [1], "fitted: the arrow turns the page");
    rt.click("viewer-image");
    settle(&mut rt);
    let zoomed = rect(&rt, "viewer-image");
    key(&mut rt, Key::Right);
    assert_ne!(rect(&rt, "viewer-image"), zoomed, "zoomed: the arrow pans");
    assert_eq!(turns(&rt), [1]);
    key(&mut rt, Key::PageDown);
    assert_eq!(turns(&rt), [1, 1]);
    rt.update(|_, tx| tx.focus("viewer-zoom-slider", true));
    settle(&mut rt);
    let size = (1200.0, 800.0);
    let percent = rt.state.viewer_percent(size);
    key(&mut rt, Key::PageDown);
    key(&mut rt, Key::PageUp);
    assert_eq!(turns(&rt), [1, 1, 1, -1], "also from the slider");
    assert_eq!(rt.state.viewer_percent(size), percent);
}

#[test]
fn the_picture_is_named_in_the_list_and_in_the_viewer() {
    let (mut rt, id) = on_image();
    let messages = &rt.state.view_state().messages;
    let files = messages.iter().flat_map(|m| &m.files);
    let name = files.clone().find(|f| f.id == id).unwrap().name.clone();
    let listed = node(&rt, &format!("preview-open-{id}"));
    assert_eq!(listed.label(), Some(format!("Open {name}").as_str()));
    open(&mut rt, &id);
    assert_eq!(node(&rt, "viewer-image").label(), Some(name.as_str()));
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    info(rt, key).unwrap_or_else(|| panic!("{key}")).rect
}

fn open(rt: &mut Runtime<State>, id: &str) {
    rt.click(&format!("preview-{id}"));
    settle(rt);
    assert_eq!(rt.state.viewer_file(), Some(id));
}

#[test]
fn opening_flies_from_the_chat_image_to_its_fitted_place() {
    let (mut rt, id) = on_image();
    let from = rect(&rt, &format!("preview-image-{id}"));
    rt.click(&format!("preview-{id}"));
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let early = rect(&rt, "viewer-image");
    let end = info(&rt, "viewer-image").expect("image").target;
    assert!(
        (early[2] - from[2]).abs() < (end[2] - from[2]).abs() * 0.5,
        "starts near the chat size: {early:?} from {from:?} to {end:?}"
    );
    settle(&mut rt);
    let done = rect(&rt, "viewer-image");
    assert!((done[2] - end[2]).abs() < 1.0 && (done[0] - end[0]).abs() < 1.0);
}

#[test]
fn closing_flies_back_to_the_chat_image() {
    let (mut rt, id) = on_image();
    open(&mut rt, &id);
    press(&mut rt, Key::Escape, Mods::NONE);
    rt.frame(1.0 / 60.0);
    let home = info(&rt, &format!("preview-image-{id}")).expect("the chat image is back");
    assert!(
        (home.rect[2] - home.target[2]).abs() > 1.0 || (home.rect[0] - home.target[0]).abs() > 1.0,
        "the image flies home: {:?} to {:?}",
        home.rect,
        home.target
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "viewer"));
    assert!(has_key(&rt, &format!("preview-image-{id}")));
}

#[test]
fn closing_with_the_source_scrolled_away_fades_instead_of_flying() {
    let (mut rt, id) = on_image();
    open(&mut rt, &id);
    let first = rt.state.view_state().messages[0].ts.clone();
    rt.update(|_, tx| tx.scroll_into_view(first));
    settle(&mut rt);
    assert!(
        !has_key(&rt, &format!("preview-image-{id}")),
        "the source row is off screen"
    );
    press(&mut rt, Key::Escape, Mods::NONE);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.elements().iter().any(|e| e.flying),
        "no partner, nothing flies"
    );
    let layer = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("viewer"))
        .expect("the layer is still fading out");
    assert!(
        layer.exiting && layer.opacity < 1.0,
        "it fades: {}",
        layer.opacity
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "viewer"));
    assert_eq!(rt.state.viewer_file(), None);
}

#[test]
fn a_click_toggles_fit_and_full_size_and_the_wheel_zooms() {
    let (mut rt, id) = on_image();
    open(&mut rt, &id);
    let size = (1200.0, 800.0);
    let fit = rt.state.viewer_percent(size).unwrap();
    let click = |rt: &mut Runtime<State>| {
        let r = rect(rt, "viewer-image");
        let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        rt.pointer_move(cx, cy);
        rt.pointer_down(cx, cy);
        rt.pointer_up(cx, cy);
        settle(rt);
        (cx, cy)
    };
    let (cx, cy) = click(&mut rt);
    assert!(
        has_key(&rt, "viewer"),
        "a click on the image does not close"
    );
    let mut ev = rune::WheelEvent::default();
    (ev.dy, ev.x, ev.y) = (300.0, cx, cy);
    rt.wheel_event(ev);
    settle(&mut rt);
    assert!(
        rt.state.viewer_percent(size).unwrap() > fit,
        "the wheel zooms in"
    );
    click(&mut rt);
    assert_eq!(
        rt.state.viewer_percent(size),
        Some(fit),
        "a click returns to fit"
    );
}

#[test]
fn the_viewer_panel_stays_below_the_title_bar() {
    let (mut rt, id) = on_image();
    open(&mut rt, &id);
    let bar = rect(&rt, "title-bar");
    let bottom = bar[1] + bar[3];
    for key in [
        "viewer-panel",
        "viewer-header",
        "viewer-close",
        "viewer-actions",
        "viewer-controls",
    ] {
        assert!(
            rect(&rt, key)[1] >= bottom - 0.5,
            "{key} is under the title bar"
        );
    }
}

#[test]
fn rotate_turns_the_image_and_the_menu_opens() {
    let (mut rt, id) = on_image();
    open(&mut rt, &id);
    rt.click("viewer-rotate");
    settle(&mut rt);
    assert_eq!(rt.state.viewer_turns(), Some(1));
    rt.click("viewer-more");
    settle(&mut rt);
    assert!(has_key(&rt, "viewer-menu-open") && has_key(&rt, "viewer-menu-copy"));
}

#[test]
fn the_original_stays_drawn_after_the_thumbnail_is_evicted_and_the_zoom_drops() {
    let (mut rt, id) = on_image();
    open(&mut rt, &id);
    let size = (1200.0, 800.0);
    // Images no chat row shows, so nothing else keeps the thumbnail drawn.
    let (thumb, original) = ("demo:avatar-4242", "demo:image-wide");
    // Headless tests have no waker: decode through a cache of our own.
    rt.state
        .set_image_cache(rune::ImageCache::new(std::sync::Arc::new(|| {})));
    let drawn_is = |rt: &mut Runtime<State>, key: &str| {
        for _ in 0..400 {
            rt.state.refresh();
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            if rt.state.viewer_drawn_key(size).as_deref() == Some(key) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    };
    rt.state.viewer_set_images(thumb, None, (100, 75));
    assert!(drawn_is(&mut rt, thumb), "the thumbnail loads");
    // Zoomed past the loaded 100 px image, the original loads and is drawn.
    rt.state.viewer_set_images(thumb, Some(original), (100, 75));
    assert!(drawn_is(&mut rt, original), "the original loads");
    // Memory pressure, and the draw epochs the thumbnail was last drawn in pass.
    rt.state.set_image_budget(1);
    rt.state
        .viewer_set_images(thumb, Some(original), (100_000, 75_000));
    for _ in 0..6 {
        rt.state.refresh();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    assert!(
        !rt.state.viewer_thumbnail_decoded(),
        "the thumbnail is evicted"
    );
    // The zoom is now below the loaded size, and the decoded original still draws: no grey box.
    assert_eq!(rt.state.viewer_drawn_key(size).as_deref(), Some(original));
}

/// The window's pixels in the rows of the composer box that the list runs under, across `x`.
fn under_the_box(rt: &mut Runtime<State>, x: [f32; 2]) -> Vec<u8> {
    let top = rect(rt, "composer")[1];
    let (w, _, rgba) = rt
        .capture_subtree_pixels("kit-root")
        .expect("capture")
        .to_rgba()
        .expect("pixels");
    (top as usize + 2..top as usize + 38)
        .flat_map(|y| {
            let row = y * w as usize * 4;
            rgba[row + x[0] as usize * 4..row + x[1] as usize * 4].to_vec()
        })
        .collect()
}

/// A press on a point of a picture that is in view (`click` would press its covered middle).
fn open_at(rt: &mut Runtime<State>, at: (f32, f32)) {
    rt.pointer_move(at.0, at.1);
    rt.frame(0.001);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
}

/// The part of a picture under the composer must not jump over the box when the flight starts,
/// nor drop behind it when the flight lands.
#[test]
fn a_covered_picture_stays_under_the_composer_at_both_ends_of_the_flight() {
    let (mut rt, id) = on_image();
    let image = format!("preview-image-{id}");
    // Half of the picture below the composer's top edge.
    let r = rect(&rt, &image);
    let mut ev = rune::WheelEvent::default();
    let by = r[1] + r[3] / 2.0 - rect(&rt, "composer")[1];
    (ev.dy, ev.x, ev.y) = (-by, 700.0, 300.0);
    rt.wheel_event(ev);
    settle(&mut rt);
    let r = rect(&rt, &image);
    assert!(
        r[1] + r[3] > rect(&rt, "composer")[1] + 40.0,
        "covered: {r:?}"
    );
    let x = [r[0] + 10.0, r[0] + r[2] - 10.0];
    // Once there and back, so the composer has lost the focus it had.
    open_at(&mut rt, (r[0] + 30.0, r[1] + 20.0));
    settle(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    let rest = under_the_box(&mut rt, x);
    let same = |now: Vec<u8>| now.iter().zip(&rest).all(|(a, b)| a.abs_diff(*b) <= 12);

    open_at(&mut rt, (r[0] + 30.0, r[1] + 20.0));
    rt.frame(0.001);
    assert_eq!(rt.state.viewer_file(), Some(id.as_str()));
    assert!(same(under_the_box(&mut rt, x)), "popped over the composer");
    settle(&mut rt);
    assert!(!same(under_the_box(&mut rt, x)), "the viewer covers it");

    press(&mut rt, Key::Escape, Mods::NONE);
    // Nearly home: `press` played one frame of the 300 ms.
    rt.frame(0.27 - 1.0 / 60.0);
    assert!(
        same(under_the_box(&mut rt, x)),
        "over the composer on landing"
    );
}

/// A white ring is lost on a white picture, so a dark line runs outside it.
#[test]
fn the_ring_over_a_picture_has_a_dark_edge_outside_it() {
    let (mut rt, id) = on_image();
    rt.click(&format!("preview-{id}"));
    settle(&mut rt);
    // Focus from opening draws no ring: walk away and back by key.
    for _ in 0..20 {
        press(&mut rt, Key::Tab, Mods::NONE);
        if focused_key(&rt).as_deref() == Some("viewer-close") {
            break;
        }
    }
    assert_eq!(focused_key(&rt).as_deref(), Some("viewer-close"));
    let core = rt.core();
    let button = core.focused_index().unwrap();
    let rings: Vec<_> = (0..core.tree.nodes.len())
        .filter(|&i| core.tree.is_descendant(i, button))
        .filter_map(|i| core.node_focus_ring(i, core.default_ring_owner()))
        .collect();
    let light = rings
        .iter()
        .find(|r| r.color == Color::WHITE)
        .expect("white");
    let edge = rings.iter().find(|r| r.color == Color::srgba(0x000000ff));
    let edge = edge.expect("a dark ring");
    assert_eq!(edge.offset, light.offset + light.width);
}
