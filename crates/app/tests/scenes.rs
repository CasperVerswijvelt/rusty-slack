//! Scene snaps for critique (D24). `RUSTY_SLACK_SCENES=<dir> cargo test -p rusty-slack --test
//! scenes -- --ignored` writes `<name>-light.png` and `<name>-dark.png` of the message pane for
//! each scene below. To add a scene: write a function that sets the state up and add it to
//! `SCENES`.

use rune::{Env, Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{SendState, Source};

type Scene = fn(&mut Runtime<State>);

const SCENES: &[(&str, Scene)] = &[
    ("composer-empty", |_| {}),
    ("composer-text", composer_text),
    ("failed-send", failed_send),
];

fn type_text(rt: &mut Runtime<State>, s: &str) {
    rt.key(KeyEvent {
        key: Key::Text(s.into()),
        mods: Mods::NONE,
    });
    rt.frame(1.0 / 60.0);
}

fn newline(rt: &mut Runtime<State>) {
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::SHIFT,
    });
    rt.frame(1.0 / 60.0);
}

fn composer_text(rt: &mut Runtime<State>) {
    type_text(rt, "Thanks, I will take a look this afternoon.");
    newline(rt);
    type_text(rt, "Can you share the build log too?");
    newline(rt);
    type_text(rt, "It helps to see the full output.");
}

fn failed_send(rt: &mut Runtime<State>) {
    rt.state.edit_view(|v| {
        let m = std::sync::Arc::make_mut(v.messages.last_mut().expect("a message"));
        m.is_own = true;
        m.send_state = SendState::Failed;
        m.local_id = Some(7);
    });
    // A pending row above it, dimmed.
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        let m = std::sync::Arc::make_mut(&mut v.messages[n - 2]);
        m.is_own = true;
        m.send_state = SendState::Pending;
        m.local_id = Some(6);
    });
}

fn snap(name: &str, setup: Scene, dark: bool) -> (u32, u32, Vec<u8>) {
    let state = State::new(None, Some(Source::Demo { live: false }), chrono_tz::Tz::UTC);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    setup(&mut rt);
    rt.invalidate();
    // Let size changes finish.
    for _ in 0..40 {
        rt.frame(0.05);
    }
    let (w, h, rgba) = rt
        .capture_subtree_pixels("pane")
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .to_rgba()
        .expect("pixels");
    (w, h, rgba.to_vec())
}

#[test]
#[ignore = "writes PNGs to RUSTY_SLACK_SCENES"]
fn scene_snaps() {
    let dir = std::path::PathBuf::from(
        std::env::var_os("RUSTY_SLACK_SCENES").expect("set RUSTY_SLACK_SCENES to an output dir"),
    );
    std::fs::create_dir_all(&dir).unwrap();
    for (name, setup) in SCENES {
        for (theme, dark) in [("light", false), ("dark", true)] {
            let (w, h, rgba) = snap(name, *setup, dark);
            let png = rune::encode_png_rgba8(w, h, &rgba).expect("encode png");
            std::fs::write(dir.join(format!("{name}-{theme}.png")), png).unwrap();
        }
    }
}
