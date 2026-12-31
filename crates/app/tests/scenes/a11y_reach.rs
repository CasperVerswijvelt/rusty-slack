//! Keyboard reach and focus marks. Over every scene both are read off the committed tree, in
//! the audit's run: Rune knows its Tab order, its focus groups and every ring. A few main
//! scenes are also walked with Tab, to show that the reading matches what the key does.

use super::super::{SCENES, scene};
use super::matches;
use crate::support::press;
use rune::{Color, Key, Mods, Runtime};
use rusty_slack::ui::theme::Theme;
use rusty_slack::ui::{self, State};
use slack_core::{ThemeId, palette};
use std::collections::HashSet;

/// What takes a press that the keys do not reach as such, or that shows no mark of its own:
/// (key, or path without one, with `*` for any run of text; a scene that has it).
type Known = &'static [(&'static str, &'static str)];

/// Only keeps a press from going through to what is behind.
const CATCHERS: Known = &[
    ("*-actions", "tab-files-hover"),
    ("draft-actions-*", "drafts-list"),
    ("scheduled-actions-*", "t14-view"),
    ("later-actions-*", "side-later"),
    // The card moves under the pointer as its box opens: a message's toolbar, built.
    ("card-actions-*", "view-threads-reply"),
    // A card's edit box.
    ("body", "view-threads-edit"),
    ("viewer", "text-viewer"),
    ("viewer-panel", "text-viewer"),
    ("viewer-stage", "pdf-viewer"),
    ("viewer-pager", "pdf-viewer"),
    ("viewer-pdf-note", "pdf-viewer-error"),
    ("viewer-*-disc", "image-viewer"),
];

/// A second place to press for the pointer: the keys have the control it stands for.
const SECOND_WAYS: Known = &[
    // The menu's "+" again, for a double click: "Upload from your computer" does the same.
    ("upload-menu-again", "snippet-dialog-menu"),
    // The name beside it opens the same profile.
    ("author-avatar-*", "dm-notice"),
    // Play and Pause are buttons of their own.
    ("clip-frame-*", "clips"),
    // The file's name in the card's head opens the same viewer.
    ("*snippet-box-*", "snippet-expanded"),
    // A section header's magnifier: "Find in section" in the header's menu does the same.
    ("section-find-L*", "navigation-rail"),
    // The rail button's caption.
    ("*/rail-scroll/rail-*/#1", "compact-pictures"),
];

/// A listed shortcut does the same.
const SHORTCUTS: Known = &[
    // Cmd/Ctrl+K opens the search.
    ("search-cover", "compact-pictures"),
    // Esc closes the dialog, whose button takes no focus while it sends.
    ("snippet-close", "snippet-dialog-sending"),
];

/// Actions of a list's rows: Tab has them on the row the arrows are on (the first one here).
const ROW_ACTIONS: Known = &[
    ("later-complete-*", "side-later"),
    ("later-remind-*", "side-later"),
    ("later-remove-*", "side-later"),
    ("file-row-*-download", "view-files"),
    ("file-row-*-share", "view-files"),
    ("file-row-*-more", "view-files"),
    ("link-row-*-share", "tab-files-hover"),
    ("link-row-*-more", "tab-files-hover"),
];

/// Clears a field that keeps the focus: deleting the text does the same.
const FIELD_CLEARS: Known = &[
    ("sm-clear", "search-hints"),
    ("files-find-clear", "files-no-match"),
];

pub(super) const KNOWN: &[Known] = &[CATCHERS, SECOND_WAYS, SHORTCUTS, FIELD_CLEARS, ROW_ACTIONS];

/// Every theme's ring colours. That they show at 3:1 is pinned by the contrast table.
fn ring_colours() -> Vec<Color> {
    use ThemeId::*;
    let themes = [
        Aubergine, Clementine, Banana, Jade, Lagoon, Barbra, Gray, MoodIndigo,
    ];
    // And the two-tone ring of controls over pictures.
    let mut out = vec![Color::WHITE, Color::BLACK];
    for (id, dark) in themes.into_iter().flat_map(|t| [(t, false), (t, true)]) {
        let t = Theme::themed(dark, false, &palette(id, None));
        out.extend([
            t.focus_ring,
            t.sidebar_ring,
            t.selected_ring,
            t.text_strong,
            t.send_text,
        ]);
    }
    out
}

fn within(inner: &str, outer: &str) -> bool {
    inner
        .strip_prefix(outer)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What is wrong with node `i`'s focus mark, `None` when it shows one.
fn unmarked(rt: &Runtime<State>, i: usize, colours: &[Color]) -> Option<String> {
    let core = rt.core();
    let nodes = &core.tree.nodes;
    let n = &nodes[i];
    let path = n.path.to_string();
    let (mut rings, mut ring_off) = (Vec::new(), false);
    for (j, m) in nodes.iter().enumerate() {
        if m.focus.ring.is_none() && !m.focus.ring_off {
            continue;
        }
        let other = m.path.to_string();
        // A part of this control (not of a control inside it), or a box round it that lights
        // for what is inside.
        let part = within(&other, &path)
            && (j == i
                || !(i + 1..=j)
                    .any(|k| core.can_focus(k) && within(&other, nodes[k].path.as_str())));
        let around = within(&path, &other) && (m.focus.within || m.focus.ring_for.is_some());
        if part || around {
            rings.extend(m.focus.ring.map(|r| r.color));
            ring_off |= j == i && m.focus.ring_off;
        }
    }
    if let Some(odd) = rings.iter().find(|c| !colours.contains(c)) {
        return Some(format!("a ring of no theme colour: {odd:?}"));
    }
    // A field has its caret.
    if !rings.is_empty() || n.input.is_some() {
        return None;
    }
    // A menu marks its one highlighted item, which Tab and the arrows move (walked below).
    if matches!(n.role(), "menuitem" | "menuitemcheckbox") {
        return None;
    }
    // Else Rune's own ring, which these do not get.
    let listed = core.focus_group(i).is_some_and(|g| {
        matches!(
            nodes[g].role(),
            "listbox" | "list" | "tree" | "grid" | "menu"
        )
    });
    (ring_off || listed || n.focus.highlight.is_some()).then(|| "no focus ring".to_string())
}

/// An option of a list that marks its active one, or a cell of a grid with a Tab stop: its
/// field or grid has the keys, and the arrows move over the rest.
fn under_active_option(rt: &Runtime<State>, order: &[usize], i: usize) -> bool {
    let nodes = &rt.core().tree.nodes;
    if !matches!(nodes[i].role(), "option" | "gridcell") {
        return false;
    }
    let mut up = nodes[i].parent();
    while let Some(list) = up {
        if matches!(nodes[list].role(), "listbox" | "grid") {
            let path = nodes[list].path.to_string();
            let inside = |m: usize| within(nodes[m].path.as_str(), &path);
            let marks = (0..nodes.len()).any(|m| {
                let proxy = nodes[m].a11y.more.as_deref().map(|more| &more.proxy);
                proxy.is_some_and(|p| p.focused || p.selected.is_some()) && inside(m)
            });
            let grid = nodes[list].role() == "grid" && order.iter().any(|&m| inside(m));
            return marks || grid;
        }
        up = nodes[list].parent();
    }
    false
}

/// Every enabled thing that takes a press is reached by the keys and marked when it is.
pub(super) fn check(name: &str, rt: &Runtime<State>) -> Vec<String> {
    let core = rt.core();
    let nodes = &core.tree.nodes;
    let order = core.tab_order();
    let colours = ring_colours();
    let mut found = Vec::new();
    let mut used = HashSet::new();
    if !colours.contains(&core.default_focus_ring().color) {
        found.push(format!("{name}: Rune's ring has no theme colour"));
    }
    for (i, n) in nodes.iter().enumerate() {
        if n.handlers.on_press.is_none() || core.node_press_disabled(i) || !core.reachable(i) {
            continue;
        }
        // A Tab stop, or in a group that has one.
        let stop = order.contains(&i)
            || (core.focus_group(i))
                .is_some_and(|g| order.iter().any(|&j| core.focus_group(j) == Some(g)));
        let wrong = if core.can_focus(i) && stop {
            unmarked(rt, i, &colours)
        } else if under_active_option(rt, &order, i) {
            None
        } else {
            Some("not reached by the keys".to_string())
        };
        let Some(wrong) = wrong else {
            continue;
        };
        let path = n.path.to_string();
        let subject = n.key.as_deref().unwrap_or(&path);
        if window_button(subject) {
            continue;
        }
        let mut listed = false;
        for (pattern, _) in KNOWN.iter().copied().flatten() {
            if matches(pattern, subject) {
                used.insert(*pattern);
                listed = true;
            }
        }
        if !listed {
            found.push(format!("{name}: {subject} [{}]: {wrong}", n.role()));
        }
    }
    found.extend(proxied(name, rt));
    // Measured on macOS, as the audit's list is.
    if cfg!(target_os = "macos") {
        for (pattern, seen) in KNOWN.iter().copied().flatten() {
            if *seen == name && !used.contains(pattern) {
                found.push(format!(
                    "{name}: {pattern}: listed as known and gone, remove the entry"
                ));
            }
        }
    }
    found
}

/// A window button Rune draws where the system has no title bar of its own (Windows, Linux).
/// As a system's own, it is no Tab stop, and it is sized in window points, so at 200% it
/// measures half as wide.
pub(super) fn window_button(subject: &str) -> bool {
    subject.starts_with("rune-caption-")
}

/// A node a screen reader is put on without the real focus (`a11y_focused`) shows it, by the
/// message list's bar or a ring.
fn proxied(name: &str, rt: &Runtime<State>) -> Vec<String> {
    let nodes = &rt.core().tree.nodes;
    let mut found = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let proxy = n.a11y.more.as_deref().map(|more| &more.proxy);
        // A menu's and a list's highlight is its mark.
        let highlit = matches!(
            n.role(),
            "menuitem" | "menuitemcheckbox" | "option" | "gridcell"
        );
        if !proxy.is_some_and(|p| p.focused) || highlit || n.focus.ring.is_some() {
            continue;
        }
        let path = n.path.to_string();
        let marked = nodes
            .iter()
            .any(|m| m.key.as_deref() == Some("focus-bar") && within(m.path.as_str(), &path));
        if !marked {
            let subject = named(rt, i);
            found.push(format!("{name}: {subject}: a reader is on it, unmarked"));
        }
    }
    found
}

/// The key, else the path, of node `i`.
fn named(rt: &Runtime<State>, i: usize) -> String {
    let n = &rt.core().tree.nodes[i];
    let key = n.key.as_deref().map(str::to_string);
    key.unwrap_or_else(|| n.path.to_string())
}

fn tab_stops(rt: &Runtime<State>) -> Vec<String> {
    let order = rt.core().tab_order();
    order.into_iter().map(|i| named(rt, i)).collect()
}

/// Where Tab is.
struct Here {
    node: Option<usize>,
    /// The focused node's key or path, else empty.
    stop: String,
    /// The stop, and what a reader is on in it: a link in a text, a menu's highlighted item.
    at: String,
}

fn here(rt: &Runtime<State>) -> Here {
    let node = rt.core().focused_index();
    let stop = node.map_or_else(String::new, |i| named(rt, i));
    let at = format!("{stop} {:?}", rt.accessibility_tree().focus);
    Here { node, stop, at }
}

/// Tab (or with Shift, backwards) round the scene: it leaves every stop, comes round and
/// has visited what the reading calls a Tab stop.
fn walk(scene_name: &str, mods: Mods) {
    let (_, setup) = SCENES.iter().find(|(n, _)| *n == scene_name).unwrap();
    let mut rt = scene(scene_name, *setup, false);
    rt.on_key = Some(ui::on_key);
    // Away with the pointer: the toolbar it holds open comes and goes under the walk. Its
    // actions are keys on a focused message.
    rt.pointer_move(-10.0, -10.0);
    for _ in 0..20 {
        rt.frame(0.05);
    }
    let expected = tab_stops(&rt);
    let colours = ring_colours();
    let mut seen: Vec<String> = Vec::new();
    let mut stops = HashSet::new();
    let mut last = here(&rt).at;
    let mut back = false;
    // Focus brings controls with it (a message's toolbar), so there are more stops than
    // at the start.
    for _ in 0..expected.len() * 3 + 20 {
        press(&mut rt, Key::Tab, mods);
        let Here { node, stop, at } = here(&rt);
        assert_ne!(at, last, "{scene_name}: Tab sticks, after {seen:?}");
        // Round: what is left out of the loop shows below.
        if seen.contains(&at) {
            back = true;
            break;
        }
        if let Some(wrong) = node.and_then(|i| unmarked(&rt, i, &colours)) {
            panic!("{scene_name}: {stop}: {wrong}");
        }
        stops.insert(stop);
        seen.push(at.clone());
        last = at;
    }
    assert!(back, "{scene_name}: Tab does not come round: {seen:?}");
    // A stop that left with the focus or the pointer (a message's toolbar) is none any more.
    let still = tab_stops(&rt);
    let missed: Vec<&String> = (expected.iter())
        .filter(|k| still.contains(k) && !stops.contains(*k))
        .collect();
    assert!(
        missed.is_empty(),
        "{scene_name}: Tab never stops on {missed:?}: {stops:?}"
    );
}

#[test]
fn tab_walks_the_main_window() {
    walk("composer-empty", Mods::NONE);
}

#[test]
fn tab_walks_a_thread() {
    walk("thread-open", Mods::NONE);
}

#[test]
fn tab_walks_threads() {
    walk("view-threads", Mods::NONE);
}

#[test]
fn tab_walks_activity() {
    walk("view-activity", Mods::NONE);
}

#[test]
fn tab_walks_drafts() {
    walk("drafts-list", Mods::NONE);
}

#[test]
fn tab_walks_preferences() {
    walk("prefs", Mods::NONE);
}

#[test]
fn tab_walks_a_confirmation() {
    walk("delete-confirm", Mods::NONE);
}

#[test]
fn tab_walks_the_search() {
    walk("search-hints", Mods::NONE);
}

#[test]
fn tab_walks_the_emoji_picker() {
    walk("emoji-picker", Mods::NONE);
}

/// A menu's Tab moves its highlight, the one mark its items have, round the menu.
#[test]
fn tab_walks_a_menu() {
    let (_, setup) = SCENES.iter().find(|(n, _)| *n == "more-menu").unwrap();
    let mut rt = scene("more-menu", *setup, false);
    rt.on_key = Some(ui::on_key);
    let mut read = Vec::new();
    for _ in 0..30 {
        press(&mut rt, Key::Tab, Mods::NONE);
        let update = rt.accessibility_tree();
        let on = update.nodes.iter().find(|(id, _)| *id == update.focus);
        let key = on.and_then(|(_, n)| n.author_id()).unwrap_or_default();
        assert!(key.starts_with("menu-"), "not on an item: {key:?}");
        assert_ne!(read.last().map(String::as_str), Some(key), "Tab sticks");
        read.push(key.to_string());
    }
    let items: HashSet<&String> = read.iter().collect();
    assert!(rt.state.menu_open() && items.len() > 3, "{items:?}");
}

/// Tab is text in the code box, which its description says: Shift+Tab leaves it.
#[test]
fn shift_tab_walks_the_snippet_dialog() {
    walk("snippet-dialog-filled", Mods::SHIFT);
}
