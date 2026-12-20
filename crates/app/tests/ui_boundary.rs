//! Only `crates/app` may depend on Rune (direct or transitive).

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

/// Test files still over the limit, relative to `crates/`. The list only shrinks: a file that
/// drops to the limit or below must come off it.
const LONG_TEST_FILES: &[&str] = &[
    "core/tests/activity.rs",
    "core/tests/content.rs",
    "core/tests/core.rs",
    "core/tests/later.rs",
    "core/tests/read_state.rs",
    "core/tests/section_writes.rs",
    "core/tests/uploads.rs",
    "core/tests/views.rs",
    "slack-api/tests/client.rs",
    "slack-api/tests/gateway.rs",
    "store/tests/store.rs",
];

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
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for krate in std::fs::read_dir(&crates).unwrap() {
        let tests = krate.unwrap().path().join("tests");
        if tests.is_dir() {
            test_files(&tests, &mut files);
        }
    }
    let mut problems = Vec::new();
    let mut seen_long = Vec::new();
    for file in files {
        let rel = file
            .strip_prefix(&crates)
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
