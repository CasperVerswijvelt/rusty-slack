//! Only `crates/app` may depend on Rune (direct or transitive), and only one file of it may reach
//! the microphone and the camera.

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::process::Command;

const RUNE_SOURCE: &str = "github.com/anomalyco/rune";

fn depends_on_rune(id: &str, nodes: &HashMap<&str, &Value>, rune_ids: &HashSet<&str>) -> bool {
    let mut seen = HashSet::new();
    let mut stack = vec![id];
    while let Some(cur) = stack.pop() {
        if !seen.insert(cur) {
            continue;
        }
        if cur != id && rune_ids.contains(cur) {
            return true;
        }
        if let Some(node) = nodes.get(cur) {
            for d in node["dependencies"].as_array().into_iter().flatten() {
                stack.push(d.as_str().unwrap());
            }
        }
    }
    false
}

#[test]
fn only_app_depends_on_rune() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let out = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--manifest-path",
            manifest,
        ])
        .output()
        .expect("run cargo metadata");
    assert!(out.status.success(), "cargo metadata failed");
    let meta: Value = serde_json::from_slice(&out.stdout).unwrap();

    let rune_ids: HashSet<&str> = meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| {
            p["source"]
                .as_str()
                .is_some_and(|s| s.contains(RUNE_SOURCE))
        })
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert!(!rune_ids.is_empty(), "no package from {RUNE_SOURCE} found");

    let nodes: HashMap<&str, &Value> = meta["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["id"].as_str().unwrap(), n))
        .collect();
    let members: HashSet<&str> = meta["workspace_members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m.as_str().unwrap())
        .collect();
    let name_of: HashMap<&str, &str> = meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["id"].as_str().unwrap(), p["name"].as_str().unwrap()))
        .collect();

    let mut app_seen = false;
    for id in members {
        let name = name_of[id];
        let uses = depends_on_rune(id, &nodes, &rune_ids);
        if name == "rusty-slack" {
            app_seen = true;
            assert!(uses, "rusty-slack must depend on Rune");
        } else {
            assert!(!uses, "{name} must not depend on Rune");
        }
    }
    assert!(app_seen, "rusty-slack not found in the workspace");
}

/// Test files over this many lines are split by topic, as one test binary per suite
/// (`tests/<suite>/main.rs` with topic modules): each extra binary costs CI disk.
const MAX_TEST_LINES: usize = 800;

/// Test files still over the limit, relative to the workspace root. The list only shrinks: a file that
/// drops to the limit or below must come off it.
const LONG_TEST_FILES: &[&str] = &[];

fn test_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            test_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn test_files_stay_under_the_line_limit() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for group in ["crates", "tools"] {
        for krate in std::fs::read_dir(root.join(group)).unwrap() {
            let tests = krate.unwrap().path().join("tests");
            if tests.is_dir() {
                test_files(&tests, &mut files);
            }
        }
    }
    let mut problems = Vec::new();
    let mut seen_long = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let lines = std::fs::read_to_string(&file).unwrap().lines().count();
        let allowed = LONG_TEST_FILES.contains(&rel.as_str());
        if lines > MAX_TEST_LINES && !allowed {
            problems.push(format!(
                "{rel} has {lines} lines (limit {MAX_TEST_LINES}): split it by topic"
            ));
        } else if lines <= MAX_TEST_LINES && allowed {
            problems.push(format!(
                "{rel} has {lines} lines: remove it from LONG_TEST_FILES"
            ));
        }
        if allowed {
            seen_long.push(rel);
        }
    }
    for listed in LONG_TEST_FILES {
        if !seen_long.iter().any(|s| s == listed) {
            problems.push(format!("{listed} is in LONG_TEST_FILES but does not exist"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The top level files of `crates/app/tests`: each is a test program of its own, about 170 MB.
/// These set up their process (an env var or a process-wide switch) or were already grouped.
const OWN_PROGRAM: &[&str] = &[
    "bookmarks_late.rs",
    "browser_list.rs",
    "older_activity.rs",
    "scenes.rs",
    "search_menu_reduced.rs",
];

/// The folders whose `main.rs` is a test program.
const GROUPS: &[&str] = &[
    "bench", "channels", "composer", "layout", "media", "messages", "reading", "record", "rules",
    "search", "settings", "sidebar", "system",
];

/// Adds `file` and every file its `mod` lines reach to `seen`. `root` is a program's own file or a
/// `mod.rs`: its modules are beside it.
fn reach(file: &std::path::Path, root: bool, seen: &mut HashSet<std::path::PathBuf>) {
    if !seen.insert(file.canonicalize().unwrap()) {
        return;
    }
    let dir = file.parent().unwrap();
    let mut path = None;
    for line in std::fs::read_to_string(file).unwrap().lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("#[path = \"") {
            path = rest.strip_suffix("\"]").map(str::to_string);
            continue;
        }
        let line = line.strip_prefix("pub ").unwrap_or(line);
        let Some(name) = line.strip_prefix("mod ").and_then(|l| l.strip_suffix(';')) else {
            continue;
        };
        if let Some(path) = path.take() {
            let child = dir.join(path);
            let root = child.ends_with("mod.rs");
            reach(&child, root, seen);
            continue;
        }
        let base = if root {
            dir.to_path_buf()
        } else {
            file.with_extension("")
        };
        let child = base.join(format!("{name}.rs"));
        if child.is_file() {
            reach(&child, false, seen);
        } else {
            reach(&base.join(name).join("mod.rs"), true, seen);
        }
    }
}

#[test]
fn app_tests_join_a_group() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut problems = Vec::new();
    let mut seen = HashSet::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".rs") {
            if !OWN_PROGRAM.contains(&name.as_str()) {
                problems.push(format!(
                    "{name}: move it into crates/app/tests/<area>/ and add its `mod` line to that main.rs"
                ));
            }
            reach(&path, true, &mut seen);
        } else if path.join("main.rs").is_file() {
            if !GROUPS.contains(&name.as_str()) {
                problems.push(format!(
                    "{name}/main.rs: a new test program. Use an existing group, or add it to GROUPS"
                ));
            }
            reach(&path.join("main.rs"), true, &mut seen);
        }
    }
    let mut files = Vec::new();
    test_files(&dir, &mut files);
    for file in files {
        if !seen.contains(&file.canonicalize().unwrap()) {
            problems.push(format!(
                "{}: no `mod` line reaches it, so its tests never run",
                file.display()
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The one file that may reach the microphone and the camera, their permission and System Settings.
const REAL_MIC: &str = "crates/app/src/microphone.rs";

/// Calls that prompt, open System Settings, listen or film, and imports that would hide them.
const REAL_MIC_CALLS: &[&str] = &[
    "Recorder::permission",
    "Recorder::request_permission",
    "Recorder as ",
    "AudioInputStream",
    "privacy::",
    "open_system_settings",
    "open_privacy_settings",
    "slack_camera::system",
    "slack_camera::*",
    "slack_camera as ",
];

/// What `src` calls that belongs in [`REAL_MIC`]. A recorder on a fake microphone is fine.
fn real_mic_calls(src: &str) -> Vec<String> {
    let code: Vec<&str> = src
        .lines()
        .flat_map(|l| l.split("//").next().unwrap_or("").split_whitespace())
        .collect();
    let code = code.join(" ");
    let mut found: Vec<String> = REAL_MIC_CALLS
        .iter()
        .filter(|call| code.contains(**call))
        .map(|call| call.to_string())
        .collect();
    // `use slack_camera::{..}` with the camera in the list, or the crate under another name.
    for (at, open) in code.match_indices("slack_camera::{") {
        let list = &code[at + open.len()..];
        let list = &list[..list.find(['}', ';']).unwrap_or(list.len())];
        let mut names = list.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '*');
        if names.any(|name| matches!(name, "system" | "self" | "*")) {
            found.push(format!("{open}{list}}}"));
        }
    }
    for call in ["Recorder::to_file(", "Recorder::with_config("] {
        for (at, _) in code.match_indices(call) {
            let mut depth = 1;
            let after = code[at + call.len()..].trim_start_matches(|c| {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                depth > 0
            });
            let next = after.strip_prefix(')').unwrap_or_default().trim_start();
            if !next.starts_with(".fake(") {
                found.push(format!("{call}..) without .fake("));
            }
        }
    }
    found
}

#[test]
fn only_the_real_factory_reaches_the_microphone() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["src", "tests", "examples"] {
        test_files(&root.join("crates/app").join(dir), &mut files);
    }
    let mut real_mic_seen = false;
    let mut problems = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let calls = real_mic_calls(&std::fs::read_to_string(&file).unwrap());
        if rel == REAL_MIC {
            real_mic_seen = !calls.is_empty();
        } else if !rel.ends_with("tests/rules/ui_boundary.rs") {
            problems.extend(calls.iter().map(|c| format!("{rel}: {c}")));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(real_mic_seen, "{REAL_MIC} no longer holds the real calls");
}

#[test]
fn the_microphone_rule_sees_a_real_recorder_and_camera() {
    for src in [
        "let r = Recorder::to_file(dir.join(\"a.m4a\"));",
        "rune::Recorder::to_file(path)\n    .channels(1)",
        "Recorder::with_config(path, c)?.start()",
        "rune::Recorder::request_permission(|_| {})",
        "use rune::{Recorder as R};",
        "rune::privacy::open_system_settings(pane)",
        "let c = slack_camera::system();",
        "use slack_camera::system;",
        "use slack_camera::system as camera;",
        "use slack_camera::{\n    Limits,\n    system,\n};",
        "use slack_camera::{Limits, system as camera};",
        "use slack_camera::*;",
        "use slack_camera as cam;",
        "use slack_camera::{self as cam, Limits};",
        "extern crate slack_camera as cam;",
    ] {
        assert!(!real_mic_calls(src).is_empty(), "{src}");
    }
    for src in [
        "Recorder::to_file(dir.join(\"a.m4a\"))\n    .fake(mic)",
        "// Recorder::permission()",
        "use slack_camera::{CameraCapture, Limits};",
        "slack_camera::unsupported()",
    ] {
        assert!(real_mic_calls(src).is_empty(), "{src}");
    }
}

/// A popover placed past `bounds::placed` can open under the window buttons off macOS.
#[test]
fn popovers_are_placed_below_the_window_buttons() {
    let mut files = vec![std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/ui"
    ))];
    while let Some(path) = files.pop() {
        if path.is_dir() {
            files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            continue;
        }
        // The helper, and the history menu, which hangs from the title bar itself.
        if path.ends_with("bounds.rs") || path.ends_with("nav_bar.rs") {
            continue;
        }
        let code = std::fs::read_to_string(&path).unwrap();
        for way in ["FloatingPlacement::new", ".anchored", ".above("] {
            assert!(
                !code.contains(way),
                "{path:?}: use bounds::placed, not {way}"
            );
        }
    }
}
