//! The checks of the scenes in a conversation's own window: its header, messages and box and an
//! open thread, as it opens, at its smallest and at 200%.

use super::checks;
use crate::support::windows::{self, in_window};
use crate::support::{click, info, press, settle, settle_frames, type_text, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Command, Win, min_conversation_window};

/// A channel of the demo with a thread.
const CHANNEL: &str = "CDEMOENG";

#[derive(Clone, Copy)]
enum Size {
    First,
    Smallest,
    Zoomed,
}

/// The app with the window, at `size`, and that window's key.
fn window(size: Size, dark: bool) -> (Runtime<State>, String) {
    let mut rt = windows::launch_with(rusty_slack::FONTS, dark);
    let key = windows::open(&mut rt, CHANNEL);
    resize(&mut rt, &key, size);
    (rt, key)
}

fn open_thread(rt: &mut Runtime<State>, key: &str) {
    let messages = &rt.state.view_state().extra[CHANNEL].messages;
    let root = messages.iter().find(|m| m.reply_count > 0);
    let ts = root.expect("a thread").ts.clone();
    let open = Command::OpenThread {
        channel: CHANNEL.into(),
        ts,
    };
    rt.state.send(Win::Conv(CHANNEL.into()).address(open));
    wait(rt, "the thread", |s| {
        s.view_state().extra[CHANNEL].thread.is_some()
    });
    in_window(rt, key, |w| {
        for _ in 0..20 {
            settle_frames(w);
        }
    });
}

fn resize(rt: &mut Runtime<State>, key: &str, size: Size) {
    in_window(rt, key, |w| {
        settle(w);
        w.on_key = Some(ui::on_key);
        match size {
            Size::First => w.set_viewport((800.0, 720.0), 1.0),
            Size::Smallest => w.set_viewport(min_conversation_window(1.0, None), 1.0),
            Size::Zoomed => {
                while w.state.zoom_percent() < 200 {
                    w.key(KeyEvent {
                        key: Key::Command('='),
                        mods: Mods::CMD,
                    });
                    w.frame(1.0 / 60.0);
                }
                let screen = Some((1280.0, 775.0));
                w.set_viewport(min_conversation_window(2.0, screen), 1.0);
            }
        }
        w.invalidate();
        for _ in 0..20 {
            settle_frames(w);
        }
    });
}

fn check(name: &str, size: Size) {
    let (mut rt, key) = window(size, false);
    // Without the thread first: in a small window it covers the conversation.
    let mut found = in_window(&mut rt, &key, |w| {
        assert!(info(w, "composer-input").is_some(), "{name}: no box");
        checks(name, w, Vec::new())
    });
    open_thread(&mut rt, &key);
    found.extend(in_window(&mut rt, &key, |w| {
        assert!(
            info(w, "thread-composer-input").is_some(),
            "{name}: no thread"
        );
        checks(&format!("{name}-thread"), w, Vec::new())
    }));
    assert!(found.is_empty(), "\n{}\n", found.join("\n"));
}

#[test]
fn a_conversation_window_passes_the_checks() {
    check("window", Size::First);
}

#[test]
fn the_smallest_conversation_window_passes_the_checks() {
    check("window-smallest", Size::Smallest);
}

#[test]
fn a_conversation_window_at_200_percent_passes_the_checks() {
    check("window-zoom200", Size::Zoomed);
}

#[test]
fn a_dialog_in_a_conversation_window_passes_the_checks() {
    let (mut rt, key) = window(Size::First, false);
    in_window(&mut rt, &key, |w| {
        click(w, "composer-input");
        type_text(w, "to delete");
        press(w, Key::Enter, Mods::NONE);
    });
    let ts = crate::support::wait_sent(&mut rt, "to delete", |s| {
        &s.view_state().extra[CHANNEL].messages
    });
    let found = in_window(&mut rt, &key, |w| {
        settle(w);
        let r = info(w, &ts).expect("its row").rect;
        w.pointer_move(r[0] + 30.0, r[1] + r[3] / 2.0);
        settle(w);
        click(w, &format!("more-{ts}"));
        click(w, "menu-delete");
        assert!(info(w, "delete-confirm").is_some());
        checks("window-delete", w, Vec::new())
    });
    assert!(found.is_empty(), "\n{}\n", found.join("\n"));
}

/// Light and dark PNGs of the window at its three sizes, beside the other scenes'.
#[test]
#[ignore = "writes PNGs to RUSTY_SLACK_SCENES"]
fn window_snaps() {
    let dir = std::env::var_os("RUSTY_SLACK_SCENES").expect("set RUSTY_SLACK_SCENES");
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, size) in [
        ("window", Size::First),
        ("window-smallest", Size::Smallest),
        ("window-zoom200", Size::Zoomed),
    ] {
        for (theme, dark) in [("light", false), ("dark", true)] {
            let (mut rt, key) = window(size, dark);
            let shoot = |w: &mut Runtime<State>| {
                let (width, height, rgba) = w
                    .capture_subtree_pixels("kit-root")
                    .unwrap_or_else(|e| panic!("{name}: {e}"))
                    .to_rgba()
                    .expect("pixels");
                rune::encode_png_rgba8(width, height, &rgba).expect("encode png")
            };
            let png = in_window(&mut rt, &key, shoot);
            std::fs::write(dir.join(format!("{name}-{theme}.png")), png).unwrap();
            open_thread(&mut rt, &key);
            let png = in_window(&mut rt, &key, shoot);
            std::fs::write(dir.join(format!("{name}-thread-{theme}.png")), png).unwrap();
        }
    }
}
