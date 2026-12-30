//! Runs a scene and writes its snaps. The settings are listed in the header of `scenes.rs`.

use super::support;
use super::{HELD, NARROW, SCENES, Scene, WHOLE_WINDOW};
use rune::{Env, Key, KeyEvent, Mods, Runtime, text::TextSystem};
use rusty_slack::ui::{self, State};
use slack_core::{DemoWorkspace, Source};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The window a snap is taken in.
#[derive(Clone, Copy, PartialEq)]
enum Variant {
    /// Each scene's own size.
    Usual,
    /// The smallest window.
    Narrow,
    /// A 13 inch screen at 200%, where the smallest window does not fit.
    Zoom200,
}

impl Variant {
    fn read() -> Variant {
        match std::env::var("RUSTY_SLACK_VARIANT").as_deref() {
            Err(_) | Ok("") => Variant::Usual,
            Ok("narrow") => Variant::Narrow,
            Ok("zoom200") => Variant::Zoom200,
            Ok(other) => panic!("RUSTY_SLACK_VARIANT is narrow or zoom200, not {other}"),
        }
    }

    /// What a file name has between the scene and the theme.
    fn suffix(self) -> &'static str {
        match self {
            Variant::Usual => "",
            Variant::Narrow => "-narrow",
            Variant::Zoom200 => "-zoom200",
        }
    }
}

/// Brings the sidebar's row `key` into view for a setup, opening the sidebar where a small
/// window has it shut.
pub(super) fn reveal(rt: &mut Runtime<State>, key: &str) {
    if !support::has_key(rt, key) {
        rt.on_key = Some(ui::on_key);
        rt.key(KeyEvent {
            key: Key::Command('d'),
            mods: Mods {
                shift: true,
                ..Mods::CMD
            },
        });
        support::settle(rt);
    }
    let key = key.to_string();
    rt.update(|_, tx| tx.scroll_into_view(key));
    support::settle(rt);
}

/// The app with scene `name` set up and settled.
pub(super) fn scene(name: &str, setup: Scene, dark: bool) -> Runtime<State> {
    scene_with(name, setup, dark, false, |_| {})
}

/// [`scene`], with Reduce Motion asked for by the system when `reduced`, and `opened` looking
/// at it before it settles.
pub(super) fn scene_with(
    name: &str,
    setup: Scene,
    dark: bool,
    reduced: bool,
    opened: impl FnOnce(&mut Runtime<State>),
) -> Runtime<State> {
    build(name, setup, dark, reduced, (Variant::Usual, false), opened)
}

/// The size of scene `name`'s own window.
fn own_size(name: &str) -> (f32, f32) {
    // The smallest window: 732x540 at 150%.
    if name.starts_with("status-low")
        || ["profile-menu-small", "snippet-dialog-low"].contains(&name)
    {
        (488.0, 360.0)
    } else if name == "status-narrow-sidebar"
        || name == "full-profile-narrow"
        || name == "full-profile-edit-narrow"
    {
        (732.0, 540.0)
    } else if name == "join-runs" {
        // Tall: every kind of run at once.
        (1000.0, 1300.0)
    } else if NARROW.contains(&name) {
        (700.0, 800.0)
    } else {
        (1200.0, 800.0)
    }
}

fn build(
    name: &str,
    setup: Scene,
    dark: bool,
    reduced: bool,
    (variant, resized): (Variant, bool),
    opened: impl FnOnce(&mut Runtime<State>),
) -> Runtime<State> {
    let state = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    let env = Env::new(dark, 1.0);
    let mut rt = match variant {
        Variant::Usual => Runtime::new(state, ui::view, own_size(name), env),
        // What is cut depends on the fonts: the app's own, as `main.rs` sets them.
        Variant::Narrow | Variant::Zoom200 => {
            let size = match variant {
                _ if resized => own_size(name),
                Variant::Narrow => (732.0, 540.0),
                _ => (1280.0, 775.0),
            };
            let mut text = TextSystem::default();
            text.set_respect_user_font_smoothing(false);
            for font in rusty_slack::FONTS {
                text.add_font_bytes(*font);
            }
            text.set_families("Lato, Inter", "ui-monospace");
            Runtime::with_text(state, ui::view, size, env, text)
        }
    };
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    if variant == Variant::Zoom200 && !resized {
        rt.on_key = Some(ui::on_key);
        while rt.state.zoom_percent() < 200 {
            let was = rt.state.zoom_percent();
            rt.key(KeyEvent {
                key: Key::Command('='),
                mods: Mods::CMD,
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.zoom_percent() > was, "the zoom key did nothing");
        }
    }
    setup(&mut rt);
    if resized {
        // The same view points as the zoomed window, at twice the scale.
        match variant {
            Variant::Narrow => rt.set_viewport((732.0, 540.0), 1.0),
            _ => rt.set_viewport((640.0, 387.5), 2.0),
        }
    }
    rt.invalidate();
    opened(&mut rt);
    // Let size changes finish, except where the state shown is a moment of an animation.
    if !HELD.contains(&name) {
        // Answers `after_presented` as a window would: a menu is sized there.
        for _ in 0..40 {
            support::step(&mut rt, 0.05);
        }
    } else {
        // After a resize the layout has to arrive too, before the held moment is over.
        for _ in 0..if resized { 15 } else { 3 } {
            rt.frame(1.0 / 60.0);
        }
    }
    rt
}

/// The layers a setup left open and the conversation under them. A click on something covered
/// or out of the window does not fail, it opens something else: this is what shows it.
fn opened_layers(rt: &Runtime<State>) -> (Vec<String>, Option<String>) {
    let mut layers: Vec<String> = (rt.elements().into_iter())
        .filter(|e| !e.exiting && ["dialog", "menu", "listbox"].contains(&e.role))
        .map(|e| format!("{:?}", e.key))
        .collect();
    layers.sort();
    (layers, rt.state.view_state().selected.clone())
}

/// The snap, and what was open in it.
fn snap(
    name: &str,
    setup: Scene,
    dark: bool,
    how: (Variant, bool),
) -> (Vec<u8>, (Vec<String>, Option<String>)) {
    let mut rt = build(name, setup, dark, false, how, |_| {});
    let layers = opened_layers(&rt);
    let root = if name == "sign-in" {
        // The signed out window has no kit around it.
        "sign-in-screen"
    } else if how.0 != Variant::Usual
        || WHOLE_WINDOW.contains(&name)
        || name.starts_with("search-controls-")
        || name.starts_with("snippet-dialog-")
        || name == "pending-edit"
        || name == "files-recent"
        || name == "unread-sections"
        || name == "add-people-pasted"
        || name == "snippet-edit-menu"
        || name.starts_with("arrange-")
        || name.starts_with("channel-admin-")
    {
        "kit-root"
    } else {
        "pane"
    };
    let (w, h, rgba) = rt
        .capture_subtree_pixels(root)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .to_rgba()
        .expect("pixels");
    let png = rune::encode_png_rgba8(w, h, &rgba).expect("encode png");
    (png, layers)
}

#[test]
#[ignore = "writes PNGs to RUSTY_SLACK_SCENES"]
fn scene_snaps() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("RUSTY_SLACK_SCENES").expect("set RUSTY_SLACK_SCENES to an output dir"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    let variant = Variant::read();
    let only = std::env::var("RUSTY_SLACK_ONLY").unwrap_or_default();
    let themes = std::env::var("RUSTY_SLACK_THEMES").unwrap_or_else(|_| "light|dark".into());
    let wanted = |name: &str| only.split('|').any(|part| name.contains(part));
    let (mut resized, mut unsure, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for (name, setup) in SCENES.iter().filter(|(n, _)| wanted(n)) {
        for (theme, dark) in [("light", false), ("dark", true)] {
            if !themes.split('|').any(|t| t == theme) {
                continue;
            }
            let file = format!("{name}{}-{theme}.png", variant.suffix());
            // A scene that cannot be set up is named and the rest still run.
            let shoot = |how| catch_unwind(AssertUnwindSafe(|| snap(name, *setup, dark, how))).ok();
            if variant == Variant::Usual {
                match shoot((variant, false)) {
                    Some((png, _)) => std::fs::write(dir.join(file), png).unwrap(),
                    None => failed.push(file),
                }
                continue;
            }
            // What the scene opens in its own window.
            let wanted = shoot((Variant::Usual, false)).map(|(_, layers)| layers);
            let right = |shot: &Option<(Vec<u8>, _)>| {
                shot.as_ref()
                    .is_some_and(|(_, l)| Some(l) == wanted.as_ref())
            };
            let small = shoot((variant, false));
            let png = if right(&small) {
                small
            } else {
                // What opens it is out of reach at this size: set up large, then shrunk.
                let large = shoot((variant, true));
                if right(&large) {
                    resized.push(file.clone());
                    large
                } else {
                    unsure.push(file.clone());
                    small.or(large)
                }
            };
            match png {
                Some((png, _)) => std::fs::write(dir.join(file), png).unwrap(),
                None => failed.push(file),
            }
        }
    }
    for (list, what) in [
        (&resized, "resized"),
        (&unsure, "unsure"),
        (&failed, "failed"),
    ] {
        let file = dir.join(format!("{what}{}.txt", variant.suffix()));
        if !list.is_empty() {
            std::fs::write(file, list.join("\n")).unwrap();
            eprintln!("{what}: {}", list.len());
        } else if only.is_empty() {
            // A list from an earlier full run no longer holds.
            std::fs::write(file, "").unwrap();
        }
    }
    // A small window may be too small for a scene; its own window never is.
    assert!(variant != Variant::Usual || failed.is_empty(), "{failed:?}");
}
