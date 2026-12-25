//! Keeps the system temp folder clean: temp files live in a `tempfile::TempDir`, which removes
//! itself on drop, also when a test panics.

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
const LEAKS: &[&str] = &[".keep()", "TempDir::keep", "into_path(", "disable_cleanup("];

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

#[test]
fn temp_files_live_in_a_temp_dir() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("tools"), &mut files);
    let mut found = Vec::new();
    for file in files {
        // This file spells out what it looks for.
        if file.ends_with("tests/rules/temp_dirs.rs") {
            continue;
        }
        let allowed = ALLOWED.iter().any(|(path, _)| file.ends_with(path));
        let text = fs::read_to_string(&file).unwrap();
        for (i, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            let leaks = LEAKS.iter().any(|l| line.contains(l));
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
