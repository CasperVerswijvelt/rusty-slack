//! The image viewer: clicking an inline image opens it, Esc closes it. Headless, on demo data.

use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Command;

mod support;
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
    rt.click(&format!("preview-download-{id}"));
    settle(&mut rt);
    assert!(
        rt.state
            .sent_commands()
            .iter()
            .any(|c| matches!(c, Command::Download { file_id, .. } if *file_id == id))
    );
    assert_eq!(rt.state.viewer_file(), None);
}
