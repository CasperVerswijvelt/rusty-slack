//! Two more checks on each scene of the audit, in its run: a dialog is named, holds Tab and
//! closes on Esc, and with Reduce Motion on nothing moves or scales as it opens.

use crate::support::{press, settle};
use rune::a11y::Role;
use rune::{ElementInfo, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Scenes where something lies on the dialog: the first Esc takes that away and the dialog
/// stays, the next one closes it.
pub(super) const ON_TOP: &[(&str, &str)] = &[
    ("browser-sort-menu", "the sort menu"),
    ("bulk-menu", "the move menu"),
    ("details_members_menu", "the member list's menu"),
    ("list-over-add-channels", "the Add channels menu"),
    ("navigation-drag-row", "a row being dragged"),
    ("prefs_reminder_menu", "the menu of reminder times"),
    ("snippet-dialog-types", "the menu of types"),
    ("vip-prefs-search", "a typed search"),
    ("vip-prefs-no-match", "a typed search"),
    ("vip-prefs-small", "a typed search"),
];

/// What of each element is in sight, by path.
fn boxes(rt: &Runtime<State>) -> HashMap<String, ([f32; 4], Option<String>)> {
    let all = rt.elements().into_iter().filter(|e| !e.exiting);
    all.map(|e| (e.path, (e.visible, e.key))).collect()
}

/// What moves or changes size from one frame to the next, and again to the one after: a single
/// late layout is not movement. Fades leave the boxes alone.
pub fn moving(rt: &mut Runtime<State>) -> Vec<String> {
    let mut next = || {
        rt.frame(1.0 / 60.0);
        boxes(rt)
    };
    let (a, b, c) = (next(), next(), next());
    // What is out of sight may still be measured, a few rows a frame.
    let seen = a.iter().filter(|(_, (v, _))| v[2] > 0.0 && v[3] > 0.0);
    let moved = seen.filter_map(|(path, (first, key))| {
        let (second, third) = (b.get(path)?.0, c.get(path)?.0);
        let what = key.as_deref().unwrap_or(path);
        (*first != second && second != third)
            .then(|| format!("moves under Reduce Motion: {what} {first:?} {second:?} {third:?}"))
    });
    let mut moved: Vec<String> = moved.collect();
    moved.sort();
    // One moving box moves all it holds.
    moved.truncate(5);
    moved
}

/// The keys of the modal dialogs a reader is told of.
fn modals(rt: &Runtime<State>) -> Vec<Option<String>> {
    let nodes = rt.accessibility_tree().nodes.into_iter().map(|(_, n)| n);
    let dialogs = nodes.filter(|n| {
        n.is_modal() && !n.is_hidden() && matches!(n.role(), Role::Dialog | Role::AlertDialog)
    });
    dialogs.map(|n| n.author_id().map(str::to_owned)).collect()
}

/// The modal dialog on top: the last one drawn.
pub(super) fn top_dialog(rt: &Runtime<State>) -> Option<ElementInfo> {
    let modals = modals(rt);
    let all = rt.elements().into_iter().rev();
    all.filter(|e| matches!(e.role, "dialog" | "alertdialog") && !e.exiting)
        .find(|e| modals.contains(&e.key))
}

fn inside(path: &str, outer: &str) -> bool {
    path.strip_prefix(outer)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn open(rt: &Runtime<State>, dialog: &ElementInfo) -> bool {
    let all = rt.elements();
    all.iter().any(|e| e.path == dialog.path && !e.exiting)
}

/// What is wrong with the dialog the scene has open, if it has one.
pub fn dialog(name: &str, rt: &mut Runtime<State>) -> std::vec::IntoIter<String> {
    let mut found = Vec::new();
    let Some(dialog) = top_dialog(rt) else {
        if !modals(rt).is_empty() {
            found.push("a modal dialog with no element of its key".to_string());
        }
        return found.into_iter();
    };
    let what = dialog.key.clone().unwrap_or_else(|| dialog.path.clone());
    let named = dialog.accessible_name.as_deref();
    if named.is_none_or(|n| n.trim().is_empty()) {
        found.push(format!("the dialog {what} has no name"));
    }
    rt.on_key = Some(ui::on_key);
    if let Some((_, reason)) = ON_TOP.iter().find(|(scene, _)| *scene == name) {
        press(rt, Key::Escape, Mods::NONE);
        settle(rt);
        if !open(rt, &dialog) {
            found.push(format!(
                "Esc closed {what} with {reason}: remove it from ON_TOP"
            ));
            return found.into_iter();
        }
    }
    let stops = (rt.elements().iter())
        .filter(|e| e.focusable && !e.exiting && inside(&e.path, &dialog.path))
        .count();
    for mods in [Mods::NONE, Mods::SHIFT] {
        for _ in 0..=stops {
            press(rt, Key::Tab, mods);
            let all = rt.elements();
            let focused = all.iter().find(|e| e.focused);
            if !focused.is_some_and(|f| inside(&f.path, &dialog.path)) {
                let to = focused.map(|f| f.key.clone().unwrap_or_else(|| f.path.clone()));
                found.push(format!("Tab {mods:?} left {what} for {to:?}"));
                break;
            }
        }
    }
    press(rt, Key::Escape, Mods::NONE);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        settle(rt);
        if !open(rt, &dialog) {
            break;
        }
        if Instant::now() > deadline {
            found.push(format!("Esc did not close {what}"));
            break;
        }
        // Core closes some dialogs: take its answer as the app's wake-up does.
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    found.into_iter()
}
