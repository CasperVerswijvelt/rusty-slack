//! A button pressed by the keys leaves the focus somewhere (docs/accessibility.md). Over every
//! scene, one button for each first word of a key (in each of the audit's parts) is focused and
//! pressed with Space, which is what presses a button (Return presses rows and links).
//! The audit's own runtime takes the presses. A scene is set up again to confirm a lost focus,
//! and for [`FRESH`] kinds that no scene could take that way.

use super::super::{SCENES, Scene, scene_with};
use super::matches;
use crate::support::{click, has_key, press, settle, space, step, wait};
use rune::a11y::Role;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::DownloadState;
use std::collections::HashSet;
use std::time::Duration;

/// Buttons whose press may leave the focus on nothing shown, each with why.
/// Each entry: the key, why, and a scene that shows it, where its going is noticed.
pub(super) const KNOWN: &[(&str, &str, &str)] =
    &[("quit-confirm-anyway", "It quits the app", "quit-unsaved")];

/// Scenes set up again in each part for kinds not pressed yet: each costs most of a second.
const FRESH: usize = 5;

/// Buttons alike by the first word of the key, ids aside.
fn kind(key: &str) -> &str {
    let first = key.split('-').next().unwrap_or(key);
    match first.chars().any(|c| c.is_ascii_digit()) {
        true => "*",
        false => first,
    }
}

/// The keys of the enabled buttons outside menus.
pub(super) fn buttons(rt: &Runtime<State>) -> Vec<String> {
    let all = rt.elements();
    let menus: Vec<&str> = (all.iter())
        .filter(|e| e.role == "menu")
        .map(|e| e.path.as_str())
        .collect();
    all.iter()
        .filter(|e| e.role == "button" && e.focusable && !e.disabled && !e.inert && !e.exiting)
        .filter(|e| !menus.iter().any(|m| e.path.starts_with(m)))
        .filter_map(|e| e.key.clone())
        .collect()
}

/// Something shown has the focus: an element, or a message a reader is on.
fn has_focus(rt: &Runtime<State>) -> bool {
    let real = (rt.elements().iter()).any(|e| e.focused && !e.exiting && !e.inert);
    let update = rt.accessibility_tree();
    let proxy = (update.nodes.iter())
        .any(|(id, n)| *id == update.focus && n.role() != Role::Window && !n.is_hidden());
    real || proxy
}

/// Puts the keys on `key`: false when it takes no focus, which is the reach check's to find.
fn focus(rt: &mut Runtime<State>, key: &str) -> bool {
    if !buttons(rt).iter().any(|k| k == key) {
        return false;
    }
    rt.update(|_, tx| tx.focus(key.to_string(), true));
    rt.frame(0.02);
    (rt.elements().iter()).any(|e| e.focused && e.key.as_deref() == Some(key))
}

/// Space on the focused button, and whether something then has the focus.
fn keeps(rt: &mut Runtime<State>, key: &str) -> bool {
    space(rt);
    rt.state.settle_cores(Duration::from_secs(20));
    if rt.state.has_news() {
        rt.update(|s, tx| s.take_news(tx));
    }
    // Long enough for what goes to have left.
    for _ in 0..3 {
        step(rt, 0.4);
    }
    has_focus(rt) || KNOWN.iter().any(|(k, ..)| matches(k, key))
}

/// The entries of [`KNOWN`] seen in scene `name` that lose nothing there now.
fn gone(name: &str, setup: Scene) -> Vec<String> {
    let mut found = Vec::new();
    // Where a press lands differs elsewhere: the list is measured on macOS, as the others.
    let seen = KNOWN.iter().filter(|k| k.2 == name);
    for (key, ..) in seen.filter(|_| cfg!(target_os = "macos")) {
        let mut rt = scene_with(name, setup, false, true, |_| ());
        rt.on_key = Some(ui::on_key);
        let lost = focus(&mut rt, key) && {
            keeps(&mut rt, key);
            !has_focus(&rt)
        };
        if !lost {
            found.push(format!(
                "{name}: {key}: listed as known and gone, remove the entry"
            ));
        }
    }
    found
}

#[derive(Default)]
pub(super) struct Presses {
    done: HashSet<String>,
    /// Buttons the audit's runtime could not take.
    left: Vec<(&'static str, Scene, String)>,
    /// Those whose press lost the focus there, after whatever was pressed before them.
    lost: Vec<(&'static str, Scene, String)>,
    /// Entries of [`KNOWN`] that no longer match.
    stale: Vec<String>,
}

impl Presses {
    /// Presses what `rt`, the scene `name` as set up, still holds of `keys`. `None`: the scene
    /// was used since.
    pub(super) fn scene(
        &mut self,
        name: &'static str,
        setup: Scene,
        keys: Vec<String>,
        mut rt: Option<Runtime<State>>,
    ) {
        self.stale.extend(gone(name, setup));
        if let Some(rt) = &mut rt {
            rt.on_key = Some(ui::on_key);
        }
        // What an earlier scene lost before its turn goes first here.
        let mut keys = keys;
        keys.sort_by_key(|key| !(self.left.iter()).any(|(.., k)| kind(k) == kind(key)));
        for key in keys {
            if self.done.contains(kind(&key)) {
                continue;
            }
            match rt.as_mut().and_then(|rt| focus(rt, &key).then_some(rt)) {
                Some(rt) => {
                    self.done.insert(kind(&key).to_string());
                    if !keeps(rt, &key) {
                        self.lost.push((name, setup, key));
                    }
                }
                _ => self.left.push((name, setup, key)),
            }
        }
    }

    /// The presses left over, each on its scene as set up. Returns what lost the focus.
    pub(super) fn finish(mut self) -> Vec<String> {
        let mut failures = self.stale;
        for (name, setup, key) in self.lost {
            if fresh(name, setup, &key) == Some(false) {
                failures.push(format!("{name}: {key}: its press leaves the focus nowhere"));
            }
        }
        let mut built = 0;
        for (name, setup, key) in self.left {
            if built == FRESH || self.done.contains(kind(&key)) {
                continue;
            }
            built += 1;
            let Some(kept) = fresh(name, setup, &key) else {
                continue;
            };
            self.done.insert(kind(&key).to_string());
            if !kept {
                failures.push(format!("{name}: {key}: its press leaves the focus nowhere"));
            }
        }
        failures
    }
}

/// Presses `key` on its scene as set up: whether the focus stays. `None`: it takes none there.
fn fresh(name: &str, setup: Scene, key: &str) -> Option<bool> {
    // One at a time: a drag one scene holds would reach the next.
    let mut rt = scene_with(name, setup, false, true, |_| ());
    rt.on_key = Some(ui::on_key);
    focus(&mut rt, key).then(|| keeps(&mut rt, key))
}

/// The scene with the keys on `key`.
fn on(name: &str, key: &str) -> Runtime<State> {
    let (_, setup) = SCENES.iter().find(|(n, _)| *n == name).unwrap();
    let mut rt = scene_with(name, *setup, false, true, |_| ());
    rt.on_key = Some(ui::on_key);
    rt.update(|_, tx| tx.focus(key.to_string(), true));
    rt.frame(0.02);
    rt
}

fn focused(rt: &Runtime<State>) -> String {
    let all = rt.elements();
    let on = all.iter().find(|e| e.focused && !e.exiting);
    on.and_then(|e| e.key.clone()).unwrap_or_default()
}

fn hit(rt: &mut Runtime<State>) {
    space(rt);
    settle(rt);
}

/// Space on `key` in `scene` puts the focus on the key that ends in `to`.
fn hands(scene: &str, key: &str, to: &str) {
    let mut rt = on(scene, key);
    assert_eq!(focused(&rt), key, "{scene}");
    hit(&mut rt);
    let now = focused(&rt);
    assert!(
        now.ends_with(to),
        "{scene}: {key} went to {now:?}, not {to:?}"
    );
}

#[test]
fn a_toast_and_the_unread_bar_hand_the_focus_to_the_box() {
    // A view has no box: the first control of it.
    let mut rt = on("view-unreads-empty", "toast-undo");
    assert_eq!(focused(&rt), "toast-undo");
    hit(&mut rt);
    let now = focused(&rt);
    assert!(!now.is_empty() && now != "toast-undo", "{now:?}");
    hands("unread-bar", "unread-bar-jump", "-input");
}

#[test]
fn a_press_that_takes_its_surface_away_hands_the_focus_to_what_stands_there() {
    hands("failed-send", "retry-7", "composer-input");
    hands("vip-card-small", "profile-full", "full-profile-close");
    hands("sign-out-confirm", "sign-out-confirm-signout", "sign-in");
}

#[test]
fn a_cleared_filter_hands_the_focus_to_what_it_stood_for() {
    let scene = "files-filtered";
    hands(scene, "files-chip-type-clear", "files-chip-type-open");
    hands(scene, "files-clear", "files-find");
    hands("files-no-match", "files-empty-clear", "files-find");
    let mut rt = on("view-dms", "dm-find");
    rt.paste("nobody at all");
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("side-clear-filter".to_string(), true));
    hit(&mut rt);
    assert_eq!(focused(&rt), "dm-find");
    let scene = "search-controls-filters-set";
    let (_, setup) = SCENES.iter().find(|(n, _)| *n == scene).unwrap();
    let rt = scene_with(scene, *setup, false, true, |_| ());
    let keys = buttons(&rt);
    let one = keys
        .iter()
        .find(|k| k.ends_with("-clear") && *k != "search-clear");
    let one = one.expect("a set chip").clone();
    hands(scene, &one, &one.replace("-clear", "-open"));
    hands(scene, "search-clear", "-open");
}

/// The pending tiles' Remove buttons, left to right.
fn removes(rt: &Runtime<State>) -> Vec<String> {
    let mut keys = buttons(rt);
    keys.retain(|k| k.contains("pending-remove-"));
    keys
}

#[test]
fn a_removed_file_hands_the_focus_to_the_next_then_the_box() {
    let mut rt = on("pending-tiles", "composer");
    let tiles = removes(&rt);
    assert!(tiles.len() > 1, "{tiles:?}");
    rt.update(|_, tx| tx.focus(tiles[0].clone(), true));
    hit(&mut rt);
    assert_eq!(focused(&rt), tiles[1]);
    while let Some(last) = removes(&rt).last().cloned() {
        rt.update(|_, tx| tx.focus(last, true));
        hit(&mut rt);
    }
    assert!(focused(&rt).ends_with("-input"), "{}", focused(&rt));
}

#[test]
fn a_button_at_the_end_of_its_way_hands_the_focus_to_the_other() {
    hands("navigation-pane", "nav-down-later", "nav-up-later");
    for (key, other) in [("in", "out"), ("out", "in")] {
        let key = format!("prefs-zoom-{key}");
        let mut rt = on("prefs", &key);
        for _ in 0..12 {
            if focused(&rt) == key {
                hit(&mut rt);
            }
        }
        assert_eq!(focused(&rt), format!("prefs-zoom-{other}"));
    }
    let mut rt = on("prefs", "prefs-zoom-in");
    hit(&mut rt);
    rt.update(|_, tx| tx.focus("prefs-zoom-reset".to_string(), true));
    hit(&mut rt);
    assert_eq!(focused(&rt), "prefs-zoom-in");
}

#[cfg(target_os = "macos")]
#[test]
fn a_pdf_s_last_page_hands_the_focus_to_the_other_button() {
    let next = "viewer-page-next";
    let mut rt = on("pdf-viewer", next);
    for _ in 0..60 {
        if focused(&rt) == next {
            hit(&mut rt);
        }
    }
    assert_eq!(focused(&rt), "viewer-page-previous");
}

#[test]
fn a_download_keeps_the_focus_while_it_runs() {
    let mut rt = on("viewer-sequence", "viewer-close");
    let file = rt.state.viewer_file().expect("a picture").to_string();
    // The demo has no downloads folder.
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("viewer-download".to_string(), true));
    rt.frame(0.02);
    assert_eq!(focused(&rt), "viewer-download");
    rt.state.edit_view(|v| {
        v.downloads.insert(file, DownloadState::Running);
    });
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(focused(&rt), "viewer-download");
}

/// The Files view's list is one Tab stop: Down goes to the next row.
#[test]
fn the_arrows_move_through_the_files() {
    let mut rt = on("view-files", "files-find");
    let rows: Vec<String> = (rt.elements().into_iter())
        .filter(|e| e.focusable && !e.exiting)
        .filter_map(|e| e.key)
        .filter(|k| {
            let id = k.strip_prefix("file-row-");
            id.is_some_and(|id| !id.contains('-'))
        })
        .collect();
    rt.update(|_, tx| tx.focus(rows[0].clone(), true));
    rt.frame(0.02);
    press(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(focused(&rt), rows[1]);
}

/// A dialog over the toast builds its pill anew: it is not said a second time.
#[test]
fn a_toast_under_a_dialog_is_said_once() {
    let role = |rt: &Runtime<State>| {
        let mut all = rt.elements().into_iter();
        let pill = |k: &str| k.starts_with("toast-") && k[6..].parse::<u64>().is_ok();
        all.find(|e| !e.exiting && e.key.as_deref().is_some_and(pill))
            .map(|e| e.role)
    };
    let mut rt = on("toast-undo", "composer");
    assert_eq!(role(&rt), Some("status"));
    crate::cmd(&mut rt, ',');
    settle(&mut rt);
    assert_eq!(role(&rt), Some("group"));
}

/// Another view builds the pill anew too.
#[test]
fn a_toast_that_moves_with_the_view_is_said_once() {
    let mut rt = on("toast-undo", "composer");
    click(&mut rt, "rail-tile-Files");
    wait(&mut rt, "the Files view", |s| s.view_state().view.is_some());
    // The view came from core, without the scene's toast.
    crate::shell::toast_undo(&mut rt);
    rt.invalidate();
    settle(&mut rt);
    let pill =
        (rt.elements().into_iter()).find(|e| !e.exiting && e.label.is_some() && e.role == "status");
    let again = pill.and_then(|e| e.key).filter(|k| k.starts_with("toast-"));
    assert_eq!(again, None);
    assert!(has_key(&rt, "toast-undo"), "the pill is there");
}
