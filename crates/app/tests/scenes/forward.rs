//! The phase 7 T12 scenes: the full hover toolbar and the forward modal.

use super::{center, hover_row, type_text, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::{self, State};

/// The hover toolbar on the newest message: three quick reactions, Add reaction, Reply in thread,
/// Forward, Save for later and More.
pub fn toolbar(rt: &mut Runtime<State>) {
    let ts = rt.state.view_state().messages.last().unwrap().ts.clone();
    hover_row(rt, &ts);
    rt.frame(1.0 / 60.0);
}

/// F on the focused message: the modal with the recents listed under the destination field.
pub fn dropdown(rt: &mut Runtime<State>) {
    rt.on_key = Some(ui::on_key);
    // Shift+Up focuses the newest message: a bare Up edits your last one.
    for (key, mods) in [(Key::Up, Mods::SHIFT), (Key::Text("f".into()), Mods::NONE)] {
        rt.key(KeyEvent { key, mods });
        rt.frame(1.0 / 60.0);
    }
    wait(rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
}

/// A destination picked and a note typed.
pub fn picked(rt: &mut Runtime<State>) {
    dropdown(rt);
    let id = rt.state.view_state().forward_targets[1].id.clone();
    let key = format!("forward-target-{id}");
    let _ = center(rt, &key);
    rt.click(&key);
    rt.frame(1.0 / 60.0);
    type_text(rt, "Worth a look before standup.");
}
