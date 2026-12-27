//! In a low window the composer gives way, not Send: with a long text, the snippet offer and
//! four files, Send stays in the window and the offer under the header.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_state, info, launch_lato, press, settle, wait};

/// Four files and 200 pasted lines in the open conversation, the window then `size` at `scale`.
fn full_composer(size: (f32, f32), scale: f32) -> Runtime<State> {
    let mut rt = launch_lato(demo_state(), true);
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let dir = tempfile::tempdir().unwrap();
    let paths = ["a.pdf", "b.pdf", "c.txt", "d.txt"].map(|name| {
        let path = dir.path().join(name);
        std::fs::write(&path, b"notes").unwrap();
        path
    });
    rt.click("composer-input");
    press(&mut rt, Key::Command('o'), Mods::CMD);
    rt.resolve_file_dialog_files(Some(paths.to_vec())).unwrap();
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "the uploads", |s| {
        let strips = &s.view_state().pending_files;
        strips
            .values()
            .any(|p| p.files.len() == 4 && p.files.iter().all(|f| f.progress.is_none()))
    });
    rt.click("composer-input");
    settle(&mut rt);
    rt.paste("GET /status 200 12ms\n".repeat(200));
    settle(&mut rt);
    rt.set_viewport(size, scale);
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect
}

#[test]
fn send_and_the_offer_stay_in_a_low_window() {
    // The smallest window, and 1280x775 at 200%.
    for (size, scale) in [(slack_core::MIN_WINDOW, 1.0), ((640.0, 387.5), 2.0)] {
        let rt = full_composer(size, scale);
        let header = rect(&rt, "channel-header");
        let offer = rect(&rt, "long-paste");
        let send = rect(&rt, "composer-send");
        assert!(
            offer[1] >= header[1] + header[3],
            "{size:?}: the offer {offer:?} is over the header {header:?}"
        );
        assert!(
            send[1] + send[3] <= size.1,
            "{size:?}: Send {send:?} is under the window"
        );
    }
}
