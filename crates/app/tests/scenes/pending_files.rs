//! Files waiting in a composer: the tiles, one described, and the Edit dialog.

use super::support::{settle, type_text};
use super::{cmd, settle_images, wait};
use rune::{ImageCache, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{PendingFileRow, composer_key};

fn files(s: &State) -> &[PendingFileRow] {
    let key = composer_key("CDEMOGEN", None);
    let strip = s.view_state().pending_files.get(&key);
    strip.map_or(&[], |p| &p.files)
}

/// Two pictures and two other files, the first picture described.
pub fn tiles(rt: &mut Runtime<State>) {
    rt.state
        .set_image_cache(ImageCache::new(std::sync::Arc::new(|| {})));
    rt.click("CDEMOGEN");
    wait(rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    let dir = tempfile::tempdir().unwrap();
    // Sky over sea.
    let picture = |top: [u8; 3], low: [u8; 3]| {
        let pixels = (0..96 * 96).flat_map(|i| {
            let [r, g, b] = if i / 96 < 56 { top } else { low };
            [r, g, b, 255]
        });
        rune::encode_png_rgba8(96, 96, &pixels.collect::<Vec<u8>>()).unwrap()
    };
    let paths = [
        ("harbour.png", picture([150, 200, 235], [30, 90, 130])),
        ("dunes.png", picture([240, 190, 150], [170, 120, 70])),
        ("Quarterly plan.pdf", vec![b'a'; 48_000]),
        ("notes.txt", b"notes".to_vec()),
    ]
    .map(|(name, bytes)| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    });
    rt.click("composer-input");
    cmd(rt, 'o');
    rt.resolve_file_dialog_files(Some(paths.to_vec())).unwrap();
    rt.frame(1.0 / 60.0);
    let uploaded = |s: &State| files(s).len() == 4 && files(s).iter().all(|f| f.progress.is_none());
    wait(rt, "the uploads", uploaded);
    edit_first(rt);
    settle(rt);
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::CMD,
    });
    type_text(rt, "Harbour at noon");
    rt.click("form-input-2");
    type_text(rt, "Blue water under a pale sky");
    rt.click("form-submit");
    wait(rt, "the description", |s| {
        files(s)[0].alt.is_some() && files(s)[0].progress.is_none()
    });
    settle_images(rt);
}

fn edit_first(rt: &mut Runtime<State>) {
    let local_id = files(&rt.state)[0].local_id;
    rt.click(&format!("pending-edit-{local_id}"));
}

pub fn edit(rt: &mut Runtime<State>) {
    tiles(rt);
    edit_first(rt);
}

/// A described picture whose upload failed, the pointer on it.
pub fn failed_picture(rt: &mut Runtime<State>) {
    tiles(rt);
    let mut view = rt.state.view_state().clone();
    let key = composer_key("CDEMOGEN", None);
    let mut pending = (*view.pending_files).clone();
    let first = &mut pending.get_mut(&key).expect("the strip").files[0];
    first.failed = Some("Upload failed".into());
    let tile = format!("pending-{}", first.local_id);
    view.pending_files = std::sync::Arc::new(pending);
    rt.state.publish_view(std::sync::Arc::new(view));
    rt.invalidate();
    settle(rt);
    let r = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(tile.as_str()))
        .expect("the tile")
        .rect;
    rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    settle(rt);
}
