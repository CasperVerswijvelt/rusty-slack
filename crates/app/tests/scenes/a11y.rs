//! The accessibility rule test: Rune's audit over every scene, so a new scene is covered by
//! itself. What fails today is listed in `a11y_known.rs`. Keyboard reach and focus marks,
//! which the audit does not look at, are checked in the same run (`a11y_reach.rs`).

use super::{SCENES, scene, scene_with};
use known::KNOWN;
use rune::a11y::{Action, Node, NodeId, Role};
use rune::{A11yAuditRule, ElementInfo, Pick, Runtime};
use rusty_slack::ui::State;
use std::collections::{HashMap, HashSet};

#[path = "a11y_dialogs.rs"]
mod dialogs;
#[path = "a11y_known.rs"]
mod known;
#[path = "a11y_presses.rs"]
mod presses;
#[path = "a11y_reach.rs"]
mod reach;
#[path = "a11y_window.rs"]
mod window;

/// One accepted issue, in whatever scene it turns up.
struct Known {
    rule: A11yAuditRule,
    /// The element's key, or `role: detail` for one without. `*` stands for any run of text.
    pattern: &'static str,
    /// A scene that has it: there the entry must still match, so a fixed one is removed.
    seen: &'static str,
}

const fn known(rule: A11yAuditRule, pattern: &'static str, seen: &'static str) -> Known {
    Known {
        rule,
        pattern,
        seen,
    }
}

/// The scenes are split over this many tests, which run side by side.
const PARTS: usize = 8;

fn matches(pattern: &str, subject: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = subject.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

/// The part two `[x, y, w, h]` boxes share, when it is more than a rounding.
fn overlap(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    let w = (a[0] + a[2]).min(b[0] + b[2]) - x;
    let h = (a[1] + a[3]).min(b[1] + b[3]) - y;
    (w > 0.5 && h > 0.5).then_some([x, y, w, h])
}

fn holds([x, y, w, h]: [f32; 4], px: f32, py: f32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

/// What a press area takes in beyond what is drawn: `rect` less its negative margins.
fn drawn(e: &ElementInfo) -> [f32; 4] {
    let [l, t, r, b] = e.margin.map(|m| (-m).max(0.0));
    let [x, y, w, h] = e.rect;
    [x + l, y + t, w - l - r, h - t - b]
}

/// The grown press areas that take a press from a text or another control: nothing of the two
/// may share a point that the grown one answers, outside what it draws.
fn covered(rt: &Runtime<State>) -> Vec<String> {
    let all = rt.elements();
    let name = |e: &ElementInfo| {
        let what = e.key.clone().or(e.label.clone()).or(e.text.clone());
        what.unwrap_or_else(|| e.role.to_string())
    };
    let within = |inner: &str, outer: &str| {
        inner == outer
            || inner
                .strip_prefix(outer)
                .is_some_and(|p| p.starts_with('/'))
    };
    let mut found = Vec::new();
    for g in all.iter().filter(|g| g.focusable && !g.exiting) {
        if g.margin.iter().all(|m| *m >= 0.0) {
            continue;
        }
        let [x, y, w, h] = drawn(g);
        let [gx, gy, gw, gh] = g.rect;
        let bands = [
            [gx, gy, gw, y - gy],
            [gx, y + h, gw, gy + gh - y - h],
            [gx, y, x - gx, h],
            [x + w, y, gx + gw - x - w, h],
        ];
        for o in all.iter().filter(|o| !o.exiting && o.opacity > 0.0) {
            let content = o.text.as_ref().is_some_and(|t| !t.trim().is_empty()) || o.focusable;
            if !content || within(&g.path, &o.path) || within(&o.path, &g.path) {
                continue;
            }
            let Some(of) = overlap(o.visible, drawn(o)) else {
                continue;
            };
            let taken = bands.iter().filter_map(|b| overlap(*b, g.visible));
            for [x, y, w, h] in taken.filter_map(|b| overlap(b, of)) {
                let (px, py) = (x + w / 2.0, y + h / 2.0);
                // Behind a surface the grown area lies on (a modal, a list over the pane).
                let surface = |a: &&ElementInfo| {
                    within(&g.path, &a.path)
                        && !within(&o.path, &a.path)
                        && a.effective_fill.is_some_and(|c| c.a >= 0.99)
                };
                if all.iter().filter(surface).any(|a| holds(a.visible, px, py)) {
                    continue;
                }
                let pick = Pick::new().interactive(true);
                let hit = rt.element_at_with(px, py, pick);
                if hit.is_some_and(|hit| within(hit.path(), &g.path)) {
                    let (a, b) = (name(g), name(o));
                    let at = format!("{:?} over {:?}", g.rect, o.visible);
                    found.push(format!("{a} covers {b} by {w:.1} x {h:.1}: {at}"));
                    break;
                }
            }
        }
    }
    found
}

/// A radio belongs to the group of its setting, which names it.
fn loose_radios(rt: &Runtime<State>) -> Vec<String> {
    let nodes = &rt.core().tree.nodes;
    let grouped = |mut i: usize| {
        while let Some(up) = nodes[i].parent() {
            if nodes[up].role() == "radiogroup" {
                return true;
            }
            i = up;
        }
        false
    };
    (0..nodes.len())
        .filter(|&i| nodes[i].role() == "radio" && !grouped(i))
        .map(|i| {
            let key = nodes[i].key.as_deref().unwrap_or("no key");
            format!("a radio outside a radiogroup: {key}")
        })
        .collect()
}

/// What a reader says of a node: its label or value, else what its children say.
fn spoken(nodes: &HashMap<NodeId, Node>, n: &Node) -> String {
    if let Some(label) = n.label().or(n.value()) {
        return label.to_string();
    }
    let under = n.children().iter().filter_map(|c| nodes.get(c));
    let under: Vec<String> = under.map(|c| spoken(nodes, c)).collect();
    under.join(" ").trim().to_string()
}

/// What takes a press and has no role or no name, unkeyed elements too: Rune's audit only
/// checks the size of those.
fn unnamed(rt: &Runtime<State>) -> Vec<String> {
    let update = rt.accessibility_tree();
    let nodes: HashMap<NodeId, Node> = update.nodes.into_iter().collect();
    let modal = nodes.iter().find(|(_, n)| n.is_modal()).map(|(id, _)| *id);
    let mut open = vec![modal.unwrap_or_else(|| update.tree.expect("a whole tree").root)];
    let mut found = Vec::new();
    while let Some(id) = open.pop() {
        let Some(n) = nodes.get(&id) else {
            continue;
        };
        if n.is_hidden() {
            continue;
        }
        open.extend_from_slice(n.children());
        if !n.supports_action(Action::Click) || n.is_disabled() {
            continue;
        }
        let name = spoken(&nodes, n);
        if name.trim().is_empty() || n.role() == Role::GenericContainer {
            let key = n.author_id().unwrap_or("no key");
            found.push(format!("no role or name: {key} {:?} {name:?}", n.role()));
        }
    }
    found
}

/// Two buttons of one message share no name: a list of buttons would not tell them apart.
fn shared_names(rt: &Runtime<State>) -> Vec<String> {
    let nodes: HashMap<NodeId, Node> = rt.accessibility_tree().nodes.into_iter().collect();
    let mut found = Vec::new();
    let messages = (nodes.values()).filter(|n| n.role() == Role::Article && !n.is_hidden());
    for message in messages {
        let mut open = message.children().to_vec();
        let mut names = HashSet::new();
        while let Some(n) = open.pop().and_then(|id| nodes.get(&id)) {
            if n.is_hidden() {
                continue;
            }
            open.extend_from_slice(n.children());
            if n.role() == Role::Button && !n.is_disabled() && !names.insert(spoken(&nodes, n)) {
                found.push(format!(
                    "two buttons of one message named {:?}",
                    spoken(&nodes, n)
                ));
            }
        }
    }
    found
}

/// Every tab is in a tab list and says whether it is the selected one.
fn loose_tabs(rt: &Runtime<State>) -> Vec<String> {
    let update = rt.accessibility_tree();
    let nodes: HashMap<NodeId, Node> = update.nodes.into_iter().collect();
    let parents: HashMap<NodeId, NodeId> = (nodes.iter())
        .flat_map(|(id, n)| n.children().iter().map(move |c| (*c, *id)))
        .collect();
    let mut found = Vec::new();
    for (id, n) in nodes.iter().filter(|(_, n)| n.role() == Role::Tab) {
        let key = n.author_id().unwrap_or("no key");
        let mut up = std::iter::successors(parents.get(id), |i| parents.get(*i));
        if !up.any(|i| nodes[i].role() == Role::TabList) {
            found.push(format!("a tab outside a tab list: {key}"));
        }
        if n.is_selected().is_none() {
            found.push(format!("a tab that does not say if it is selected: {key}"));
        }
    }
    found
}

/// "Try again" buttons of failures the app announces itself (`list_counts`, the recorder).
const SAID_FAILURES: &[&str] = &["gif-note-button", "record-retry"];

/// A shown load failure is an alert or a status: beside every "Try again" there is one, or
/// around it.
fn silent_failures(rt: &Runtime<State>) -> Vec<String> {
    let all = rt.elements();
    let parent = |p: &str| p.rsplit_once('/').map_or("", |p| p.0).to_string();
    let said: Vec<&ElementInfo> = (all.iter())
        .filter(|e| matches!(e.role, "alert" | "status" | "alertdialog") && !e.exiting)
        .collect();
    let retries = (all.iter()).filter(|e| {
        let key = e.key.as_deref().unwrap_or("");
        e.role == "button"
            && !e.exiting
            && e.label.as_deref() == Some("Try again")
            && !SAID_FAILURES.iter().any(|k| key.ends_with(k))
    });
    retries
        .filter(|b| {
            let near = parent(&b.path);
            !said
                .iter()
                .any(|s| parent(&s.path) == near || b.path.starts_with(&format!("{}/", s.path)))
        })
        .map(|b| format!("a failure nobody is told of: {:?}", b.key))
        .collect()
}

/// The buttons of dialog title lines (`modal::glyph_button`).
const TITLE_BUTTONS: &[&str] = &[
    "add-people-close",
    "app-dialog-back",
    "app-dialog-x",
    "bulk-close",
    "cleanup-close",
    "emoji-add-close",
    "form-close",
    "full-profile-edit-close",
    "group-close",
    "posting-close",
    "shortcuts-close",
    "snippet-close",
];

/// The title button a dialog opened on, when it has another Tab stop to open on instead.
fn opened_on_title_button(rt: &Runtime<State>) -> Option<String> {
    let all = rt.elements();
    let focused = all.iter().find(|e| e.focused && !e.exiting)?;
    let key = focused.key.as_deref()?;
    if !TITLE_BUTTONS.contains(&key) {
        return None;
    }
    let dialog = (all.iter())
        .filter(|d| matches!(d.role, "dialog" | "alertdialog") && !d.exiting)
        .find(|d| focused.path.starts_with(&format!("{}/", d.path)))?;
    let inside = format!("{}/", dialog.path);
    let other = all.iter().any(|e| {
        e.focusable
            && !e.exiting
            && e.path.starts_with(&inside)
            && !(e.key.as_deref()).is_some_and(|k| TITLE_BUTTONS.contains(&k))
    });
    other.then(|| key.to_string())
}

/// What is wrong with `rt` as set up, one line each. `moving` is what moved as it opened.
fn checks(name: &str, rt: &mut Runtime<State>, moving: Vec<String>) -> Vec<String> {
    let found = covered(rt).into_iter().chain(unnamed(rt)).chain(moving);
    let found = found
        .chain(loose_radios(rt))
        .chain(shared_names(rt))
        .chain(loose_tabs(rt))
        .chain(silent_failures(rt));
    let mut failures: Vec<String> = found.map(|c| format!("{name}: {c}")).collect();
    failures.extend(reach::check(name, rt));
    if let Some(key) = opened_on_title_button(rt) {
        failures.push(format!(
            "{name}: the dialog opened on its title button {key}"
        ));
    }
    let issues = rt.a11y_audit();
    let mut used = Vec::new();
    for issue in &issues {
        let subject = match &issue.key {
            Some(key) => key.clone(),
            None => format!("{}: {}", issue.role, issue.detail),
        };
        if issue.rule == rune::A11yAuditRule::SmallTarget && reach::window_button(&subject) {
            continue;
        }
        let mut listed = false;
        for (i, k) in KNOWN.iter().copied().flatten().enumerate() {
            if k.rule == issue.rule && matches(k.pattern, &subject) {
                used.push(i);
                listed = true;
            }
        }
        if !listed {
            let rule = issue.rule.as_str();
            failures.push(format!("{name}: {subject}: {rule}: {}", issue.detail));
        }
    }
    // Sizes and what a system has differ elsewhere: the list is measured on macOS.
    if cfg!(target_os = "macos") {
        for (i, k) in KNOWN.iter().copied().flatten().enumerate() {
            if k.seen == name && !used.contains(&i) {
                let rule = k.rule.as_str();
                failures.push(format!(
                    "{name}: {}: {rule}: listed as known and gone, remove the entry",
                    k.pattern
                ));
            }
        }
    }
    // Last: it presses keys and closes what is open.
    let found = dialogs::dialog(name, rt);
    failures.extend(found.map(|c| format!("{name}: {c}")));
    failures
}

fn audit(wanted: impl Fn(usize, &str) -> bool) {
    let mut failures = Vec::new();
    let mut pressed = presses::Presses::default();
    let scenes = SCENES.iter().enumerate();
    for (_, (name, setup)) in scenes.filter(|(i, (name, _))| wanted(*i, name)) {
        // Shown with a failure: a setup that panics does not name its scene.
        eprintln!("scene {name}");
        let mut moving = Vec::new();
        let mut rt = scene_with(name, *setup, false, true, |rt| moving = dialogs::moving(rt));
        let keys = presses::buttons(&rt);
        let dialog = dialogs::top_dialog(&rt).is_some();
        failures.extend(checks(name, &mut rt, moving));
        pressed.scene(name, *setup, keys, (!dialog).then_some(rt));
    }
    failures.extend(pressed.finish());
    assert!(failures.is_empty(), "\n{}\n", failures.join("\n"));
}

#[test]
fn a_row_that_is_read_and_pressed_says_what_the_press_does() {
    for scene_name in ["compact-unreads", "compact-threads"] {
        let (_, setup) = SCENES.iter().find(|(n, _)| *n == scene_name).unwrap();
        let rt = scene(scene_name, *setup, false);
        let rows: Vec<ElementInfo> = (rt.elements().into_iter())
            .filter(|e| e.role == "listitem" && e.focusable && !e.exiting)
            .collect();
        assert!(!rows.is_empty(), "{scene_name}");
        for row in rows {
            assert_eq!(
                row.description.as_deref(),
                Some("Opens the conversation"),
                "{scene_name}: {:?}",
                row.key
            );
        }
    }
}

#[test]
fn every_known_issue_names_a_scene() {
    let audit = KNOWN.iter().copied().flatten().map(|k| k.seen);
    let reach = reach::KNOWN.iter().copied().flatten().map(|k| k.1);
    let on_top = dialogs::ON_TOP.iter().map(|k| k.0);
    let lost: Vec<&str> = audit
        .chain(reach)
        .chain(on_top)
        .chain(presses::KNOWN.iter().map(|k| k.2))
        .filter(|seen| !SCENES.iter().any(|(name, _)| name == seen))
        .collect();
    // The PDF scenes exist on macOS only.
    assert!(
        lost.is_empty() || cfg!(not(target_os = "macos")),
        "{lost:?}"
    );
}

#[test]
fn audit_1() {
    audit(|i, _| i % PARTS == 0);
}

#[test]
fn audit_2() {
    audit(|i, _| i % PARTS == 1);
}

#[test]
fn audit_3() {
    audit(|i, _| i % PARTS == 2);
}

#[test]
fn audit_4() {
    audit(|i, _| i % PARTS == 3);
}

#[test]
fn audit_5() {
    audit(|i, _| i % PARTS == 4);
}

#[test]
fn audit_6() {
    audit(|i, _| i % PARTS == 5);
}

#[test]
fn audit_7() {
    audit(|i, _| i % PARTS == 6);
}

#[test]
fn audit_8() {
    audit(|i, _| i % PARTS == 7);
}

/// Windows CI leaves `audit_*` out (`.config/nextest.toml`): the tree is the same as on Linux,
/// but for the taskbar flash switch in these scenes.
#[test]
#[cfg_attr(not(windows), ignore = "audit_* cover these scenes")]
fn audit_windows_controls() {
    audit(|_, name| name.starts_with("prefs_notifications"));
}
