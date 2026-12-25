//! No wall-clock limit under 5 s in tests: a slow runner (CI on Windows) takes that long for a
//! disk write, so the test goes red with nothing wrong.

use std::fs;
use std::path::{Path, PathBuf};

const MIN_SECS: u64 = 5;
/// What a measured time is called: `x.elapsed()`, or a variable holding one.
const MEASURED: [&str; 6] = [
    "elapsed()",
    "elapsed().as_secs()",
    "elapsed().as_millis()",
    "waited",
    "took",
    "fastest",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if !["target", "bench", "benches", "examples"].contains(&name.as_str()) {
                rust_files(&path, out);
            }
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// The part of a source file that is test code.
fn test_code<'a>(path: &Path, text: &'a str) -> &'a str {
    let in_tests = path.components().any(|c| c.as_os_str() == "tests");
    if in_tests || path.ends_with("tests.rs") {
        text
    } else {
        text.find("#[cfg(test)]").map_or("", |at| &text[at..])
    }
}

/// The limit in seconds that follows a `<`, given what measured `unit` it is compared in.
fn limit_secs(left: &str, right: &str) -> Option<u64> {
    let right = right.trim_start_matches('=').trim_start();
    let right = right.strip_prefix("std::time::").unwrap_or(right);
    let number = |s: &str| {
        let digits: String = s
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '_')
            .collect();
        digits.replace('_', "").parse::<u64>().ok()
    };
    if let Some(n) = right.strip_prefix("Duration::from_secs(") {
        number(n)
    } else if let Some(n) = right.strip_prefix("Duration::from_millis(") {
        number(n).map(|ms| ms / 1000)
    } else if left.ends_with("as_secs()") {
        number(right)
    } else if left.ends_with("as_millis()") {
        number(right).map(|ms| ms / 1000)
    } else {
        None
    }
}

/// Lines (from 1) that hold a measured time under a limit of less than [`MIN_SECS`]. A line
/// after a comment naming a paused clock is virtual time and passes.
fn tight_limits(code: &str) -> Vec<usize> {
    let mut found = Vec::new();
    for (at, _) in code.match_indices('<') {
        let left = code[..at].trim_end();
        let measured = MEASURED.iter().any(|m| {
            let before = left.strip_suffix(m);
            before.is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        });
        if !measured || !limit_secs(left, code[at + 1..].trim_start()).is_some_and(|s| s < MIN_SECS)
        {
            continue;
        }
        let line = code[..at].matches('\n').count();
        let above = code.lines().take(line).collect::<Vec<_>>();
        let paused = above
            .iter()
            .rev()
            .take(2)
            .any(|l| l.contains("paused clock"));
        if !paused {
            found.push(line + 1);
        }
    }
    found
}

#[test]
fn no_tight_time_limits_in_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("tools"), &mut files);
    let mut tight = Vec::new();
    for f in files
        .iter()
        .filter(|f| !f.ends_with("rules/time_limits.rs"))
    {
        let text = fs::read_to_string(f).unwrap();
        let code = test_code(f, &text);
        let skipped = text[..text.len() - code.len()].matches('\n').count();
        for line in tight_limits(code) {
            tight.push(format!("{}:{}", f.display(), line + skipped));
        }
    }
    assert!(
        tight.is_empty(),
        "a time limit under {MIN_SECS} s fails on a slow runner. Assert the behaviour (an event, \
         a call count, a paused clock), or make what must not be waited for much longer and \
         limit at half of it: {tight:?}"
    );
}

#[test]
fn the_scan_finds_tight_limits() {
    let found = |code: &str| !tight_limits(code).is_empty();
    assert!(found("assert!(t.elapsed() < Duration::from_millis(500));"));
    assert!(found(
        "assert!(\n    took <= std::time::Duration::from_secs(4)\n);"
    ));
    assert!(found("assert!(t.elapsed().as_millis() < 4_999);"));
    assert!(!found("assert!(t.elapsed() < Duration::from_secs(5));"));
    assert!(!found("assert!(t.elapsed() >= Duration::from_millis(1));"));
    assert!(!found(
        "// A paused clock.\nassert!(t.elapsed() < Duration::from_millis(1));"
    ));
}
