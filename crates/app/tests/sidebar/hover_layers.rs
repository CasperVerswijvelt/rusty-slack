//! A sidebar row that has the hover fill already (the arrows are on it) shows one layer of it
//! under the pointer: the theme's colours are fitted to one.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{ViewKind, ViewStatus};
use support::{demo_runtime_keys, info, press, settle, wait};

/// The fill of `key` near its bottom right corner, inside the focus ring and clear of text.
fn fill(rt: &mut Runtime<State>, key: &str) -> Vec<u8> {
    let shot = rt.capture_subtree_pixels(key).expect(key);
    let (w, h, rgba) = shot.to_rgba().expect("pixels");
    let at = (((h - 10) * w + w - 10) * 4) as usize;
    rgba[at..at + 4].to_vec()
}

fn point_at(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key).expect(key).rect;
    rt.pointer_move(r[0] + 3.0, r[1] + r[3] / 2.0);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

#[test]
fn the_row_the_arrows_are_on_shows_one_layer_under_the_pointer() {
    let mut rt = demo_runtime_keys();
    let mods = Mods {
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    press(&mut rt, Key::Command('m'), mods);
    wait(&mut rt, "activity", |s| {
        s.view_state().side.as_ref().is_some_and(|d| {
            matches!(d.kind, ViewKind::Activity(_)) && d.state == ViewStatus::Ready
        })
    });
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    let first = {
        let d = rt.state.view_state().side.clone().expect("the list");
        let item = &d.activity().expect("activity").items[0];
        format!("activity-item-{}", item.key)
    };
    let keyed = fill(&mut rt, &first);
    assert_ne!(keyed[3], 0, "the arrows are on it");
    point_at(&mut rt, &first);
    assert_eq!(fill(&mut rt, &first), keyed);
}
