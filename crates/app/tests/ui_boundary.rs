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
