//! Keeps the system temp folder clean: temp files live in a `tempfile::TempDir`, which removes
//! itself on drop, also when a test panics.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Files that may name the system temp folder.
const ALLOWED: &[(&str, &str)] = &[
    (
        "crates/core/src/demo/clips.rs",
        "production: demo clips live in a folder per process, removed on quit",
    ),
    (
        "crates/app/examples/first_frame.rs",
        "its guard only takes paths in the temp folder, so it and its tests name it",
    ),
];

/// Calls that leave a `TempDir` behind.
const LEAKS: &[&str] = &[
    ".keep()",
    ".keep(true)",
    "TempDir::keep",
    "into_path(",
    "disable_cleanup(",
    "mem::forget",
];
/// Calls after which a path outlives the guard made in the same expression.
const PATH_ONLY: &[&str] = &[".to_path_buf()", ".join("];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if !path.ends_with("target") {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn names_temp_dir(line: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|word| word == "temp_dir")
}

/// Functions returning a guard first in a tuple. A name another function has too is left out:
/// the text does not tell which one is called.
fn guard_helpers(texts: &[String]) -> HashSet<String> {
    let (mut guards, mut others) = (HashSet::new(), HashSet::new());
    for f in texts.iter().flat_map(|t| t.split("fn ").skip(1)) {
        let sig: String = f
            .split(['{', ';'])
            .next()
            .unwrap()
            .split_whitespace()
            .collect();
        let name = sig.split(['(', '<']).next().unwrap().to_string();
        let guard = ["tempfile::TempDir,", "TempDir,", "CoreDir,"]
            .iter()
            .any(|g| sig.contains(&format!(")->({g}")));
        if guard { &mut guards } else { &mut others }.insert(name);
    }
    &guards - &others
}

/// The lines of `text` where a guard is dropped as it is made, also when the expression runs
/// over lines.
fn dropped_guards(text: &str, helpers: &HashSet<String>) -> Vec<usize> {
    let (mut code, mut starts) = (String::new(), Vec::new());
    for line in text.lines() {
        starts.push(code.len());
        if !line.trim_start().starts_with("//") {
            code.extend(line.split_whitespace());
        }
    }
    let path_only = code.match_indices("tempdir()").filter(|(at, made)| {
        let Some((made, path)) = code[at + made.len()..].split_once(".path()") else {
            return false;
        };
        let unwrapped = matches!(made, "?" | ".unwrap()")
            || (made.starts_with(".expect(") && !made.contains(';'));
        unwrapped && PATH_ONLY.iter().any(|p| path.starts_with(p))
    });
    let unbound = code.match_indices("let(_,").filter(|(at, _)| {
        let statement = code[*at..].split(';').next().unwrap();
        let call = statement
            .split_once(")=")
            .and_then(|(_, c)| c.split_once('('));
        call.is_some_and(|(f, _)| helpers.contains(f.rsplit("::").next().unwrap()))
    });
    path_only
        .chain(unbound)
        .map(|(at, _)| starts.partition_point(|s| *s <= at))
        .collect()
}

#[test]
fn a_guard_dropped_at_once_is_found() {
    let helpers = guard_helpers(&["fn scratch() -> (tempfile::TempDir, PathBuf) {}
        fn rig(x: u8) -> (tempfile::TempDir, u8) {}
        fn rig() -> (u8, u8) {}"
        .to_string()]);
    let found = |text: &str| dropped_guards(text, &helpers);
    let dir = "let dir = tempfile::tempdir()";
    assert_eq!(found(&format!("{dir}.unwrap().path().to_path_buf();")), [1]);
    let lines = format!("\n{dir}\n    .expect(\"a dir\")\n    .path()\n    .join(\"x\");");
    assert_eq!(found(&lines), [2]);
    assert_eq!(found("let (_, dir) = support::scratch();"), [1]);
    for fine in [
        "let tmp = tempfile::tempdir().unwrap();\nlet dir = tmp.path().to_path_buf();",
        "let (_tmp, dir) = scratch();",
        "let (_, x) = rig();",
        "let (_, x) = view(scratch());",
    ] {
        assert!(found(fine).is_empty(), "{fine}");
    }
}

#[test]
fn temp_files_live_in_a_temp_dir() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("tools"), &mut files);
    // This file spells out what it looks for.
    files.retain(|f| !f.ends_with("tests/rules/temp_dirs.rs"));
    let read = |f: &PathBuf| fs::read_to_string(f).unwrap();
    let texts: Vec<String> = files.iter().map(read).collect();
    let helpers = guard_helpers(&texts);
    assert!(helpers.contains("scratch"), "{helpers:?}");
    let mut found = Vec::new();
    for (file, text) in files.iter().zip(&texts) {
        let allowed = ALLOWED.iter().any(|(path, _)| file.ends_with(path));
        let dropped = dropped_guards(text, &helpers);
        for (i, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            let leaks = dropped.contains(&(i + 1)) || LEAKS.iter().any(|l| line.contains(l));
            if leaks || (!allowed && names_temp_dir(line)) {
                let at = file.strip_prefix(&root).unwrap().display();
                found.push(format!("{at}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "use tempfile::tempdir() and keep the guard while the path is in use:\n{}",
        found.join("\n")
    );
}
