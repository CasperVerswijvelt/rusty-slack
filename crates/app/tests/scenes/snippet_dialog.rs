//! "Create a text snippet": empty, filled, sending, failed, and too large in a low window.

use super::support::{press, primary, settle, type_text};
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{Doc, SNIPPET_MAX_BYTES, SnippetPhase, SnippetSend};
use std::sync::Arc;

const TEXT: &str = "#!/bin/sh\n# Rebuild the index and say how long it took.\nset -eu\n\nstart=$(date +%s)\nfor dir in \"$@\"; do\n\tprintf '%s\\n' \"$dir\"\n\tfind \"$dir\" -name '*.md' -newer index.db -exec ./reindex --quiet --keep-order --report=changed {} +\ndone\necho \"done in $(( $(date +%s) - start )) s\"\n";

pub fn empty(rt: &mut Runtime<State>) {
    rt.state.set_composer_doc(&Doc::default());
    open(rt);
}

fn open(rt: &mut Runtime<State>) {
    rt.on_key = Some(ui::on_key);
    rt.invalidate();
    settle(rt);
    rt.click("composer-plus");
    settle(rt);
    rt.click("create-snippet");
    settle(rt);
}

pub fn filled(rt: &mut Runtime<State>) {
    empty(rt);
    rt.paste(TEXT);
    rt.click("snippet-title");
    type_text(rt, "reindex");
    rt.click("snippet-type");
    settle(rt);
    // Shell is the fifth from the end.
    for _ in 0..5 {
        press(rt, Key::Up, Mods::NONE);
    }
    settle(rt);
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
}

/// The open list of types.
pub fn types(rt: &mut Runtime<State>) {
    filled(rt);
    rt.click("snippet-type");
    settle(rt);
    press(rt, Key::Down, Mods::NONE);
}

fn phase(rt: &mut Runtime<State>, phase: SnippetPhase) {
    press(rt, Key::Enter, primary());
    let key = rt.state.view_state().selected.clone().unwrap();
    let mut v = rt.state.view_state().clone();
    v.snippets = Arc::new(
        [(
            key,
            SnippetSend {
                seq: 1,
                from: 1,
                phase,
            },
        )]
        .into(),
    );
    rt.state.publish_view(Arc::new(v));
}

pub fn sending(rt: &mut Runtime<State>) {
    filled(rt);
    phase(rt, SnippetPhase::Sending { can_cancel: false });
}

pub fn error(rt: &mut Runtime<State>) {
    filled(rt);
    phase(rt, SnippetPhase::Unknown);
}

pub fn too_large(rt: &mut Runtime<State>) {
    empty(rt);
    rt.paste("all work and no play\n".repeat(SNIPPET_MAX_BYTES / 20));
}

pub fn plus_menu(rt: &mut Runtime<State>) {
    rt.click("composer-plus");
}

/// The offer above the box after a very long paste.
pub fn offer(rt: &mut Runtime<State>) {
    rt.state.set_composer_doc(&Doc::default());
    rt.invalidate();
    settle(rt);
    rt.click("composer-input");
    rt.paste("GET /status 200 12ms\n".repeat(200));
    settle(rt);
}
