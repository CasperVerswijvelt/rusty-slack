//! Durations live in the `Motion` module only (`docs/motion.md`).

use std::fs;
use std::path::{Path, PathBuf};

/// Rune animation calls whose first argument is a duration or delay. A number written right after
/// the opening bracket is a literal.
const ANIMATION_CALLS: &[&str] = &[
    "Curve::tween(",
    "Curve::linear(",
    "Curve::ease_in_out(",
    "Curve::tween_proportional(",
    ".enter_delay(",
    ".exit_delay(",
    ".delay(",
];

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// What is wrong with this line, if anything.
fn violation(line: &str) -> Option<String> {
    if line.trim_start().starts_with("//") {
        return None;
    }
    for pat in ["Duration::from_", "Duration::new("] {
        if line.contains(pat) {
            return Some(format!("`{pat}`"));
        }
    }
    for call in ANIMATION_CALLS {
        for (at, _) in line.match_indices(call) {
            let arg = line[at + call.len()..].trim_start();
            if arg.starts_with(|c: char| c.is_ascii_digit()) {
                return Some(format!("a literal passed to `{call}`"));
            }
        }
    }
    None
}

#[test]
fn no_literal_durations_outside_motion() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    let motion = src.join("ui").join("motion.rs");
    let mut found = Vec::new();
    for file in files.iter().filter(|f| **f != motion) {
        let text = fs::read_to_string(file).unwrap();
        for (i, line) in text.lines().enumerate() {
            if let Some(what) = violation(line) {
                let rel = file.strip_prefix(&src).unwrap().display();
                found.push(format!("{rel}:{}: {what}", i + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "durations belong in ui/motion.rs (Motion):\n{}",
        found.join("\n")
    );
}

#[test]
fn the_rule_catches_literals() {
    assert!(violation("let d = Duration::from_millis(5);").is_some());
    assert!(violation("x.enter_delay(0.1)").is_some());
    assert!(violation("Curve::tween(0.25, e)").is_some());
    assert!(violation("x.enter_delay(Motion::fade_of(d).as_secs_f32())").is_none());
    assert!(violation("// Duration::from_millis(5)").is_none());
}
