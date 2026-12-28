//! Durations live in the `Motion` module only (`docs/motion.md`).

use std::fs;
use std::path::{Path, PathBuf};

/// Rune animation calls whose first argument is a duration or delay, and `Spring` constructors.
/// A number written right after the opening bracket is a literal.
const ANIMATION_CALLS: &[&str] = &[
    "Curve::tween(",
    "Curve::linear(",
    "Curve::ease_in_out(",
    "Curve::tween_proportional(",
    "Spring::new(",
    "Spring {",
    ".enter_delay(",
    ".exit_delay(",
    ".delay(",
    ".skip_delay(",
    ".fade(",
    "rotation(",
];

/// Field assignments (`a.delay = 0.1`, `delay: 0.1`) whose value is a number.
const TIMING_FIELDS: &[&str] = &["delay =", "delay:", "duration =", "duration:"];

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

/// The code of `src` as one string: comments dropped, whitespace (rustfmt line breaks too) collapsed
/// to single spaces, each char with its 1-based source line.
fn flatten(src: &str) -> (String, Vec<usize>) {
    let mut flat = String::new();
    let mut lines = Vec::new();
    for (i, line) in src.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("");
        for word in code.split_whitespace() {
            if !flat.is_empty() {
                flat.push(' ');
                lines.push(i + 1);
            }
            for _ in word.chars() {
                lines.push(i + 1);
            }
            flat.push_str(word);
        }
    }
    (flat, lines)
}

fn starts_with_number(s: &str) -> bool {
    s.trim_start().starts_with(|c: char| c.is_ascii_digit())
}

/// The top-level arguments of a call, `rest` being the text after its opening bracket.
fn call_args(rest: &str) -> Vec<&str> {
    let (mut depth, mut start, mut args) = (0usize, 0usize, Vec::new());
    for (i, c) in rest.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => {
                args.push(&rest[start..i]);
                return args;
            }
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                args.push(&rest[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    args.push(&rest[start..]);
    args
}

/// `(line, what)` for each duration literal in `src`.
fn violations(src: &str) -> Vec<(usize, String)> {
    let (flat, lines) = flatten(src);
    let mut out = Vec::new();
    let mut at = |i: usize, what: String| out.push((lines[flat[..i].chars().count()], what));
    for pat in ["Duration::from_", "Duration::new("] {
        for (i, _) in flat.match_indices(pat) {
            at(i, format!("`{pat}`"));
        }
    }
    for call in ANIMATION_CALLS {
        for (i, _) in flat.match_indices(call) {
            let rest = &flat[i + call.len()..];
            // A struct literal holds literals anywhere before its closing brace.
            let hit = if call.ends_with('{') {
                let body = rest.split('}').next().unwrap_or("");
                body.split(':').skip(1).any(starts_with_number)
            } else {
                call_args(rest).iter().any(|a| starts_with_number(a))
            };
            if hit {
                at(i, format!("a literal in `{call}`"));
            }
        }
    }
    for field in TIMING_FIELDS {
        for (i, _) in flat.match_indices(field) {
            if starts_with_number(&flat[i + field.len()..]) {
                at(i, format!("a literal assigned by `{field}`"));
            }
        }
    }
    out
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
        for (line, what) in violations(&text) {
            let rel = file.strip_prefix(&src).unwrap().display();
            found.push(format!("{rel}:{line}: {what}"));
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
    let bad = |src: &str| !violations(src).is_empty();
    assert!(bad("let d = Duration::from_millis(5);"));
    assert!(bad("x.enter_delay(0.1)"));
    assert!(bad("Curve::tween(0.25, e)"));
    assert!(bad("LoopSpec::rotation(0.9)"));
    // Arguments rustfmt wrapped onto the next line.
    assert!(bad("Curve::tween(\n        0.3,\n        e,\n    )"));
    assert!(bad("x.exit_delay(\n    0.1,\n)"));
    // Any argument, not only the first.
    assert!(bad("x.fade(Motion::A, 0.2, 1.0)"));
    assert!(!bad(
        "x.fade(Motion::A.as_secs_f64(), Motion::B.as_secs_f64(), Motion::C)"
    ));
    // Springs and fields.
    assert!(bad("Spring::new(120.0, 14.0)"));
    assert!(bad("Spring::new(\n    120.0,\n    14.0,\n)"));
    assert!(bad("Spring { stiffness: 120.0, damping: 14.0 }"));
    assert!(bad("Spring {\n    stiffness: k,\n    damping: 14.0,\n}"));
    assert!(bad("a.delay = 0.1;"));
    assert!(bad("a.delay =\n    0.1;"));
    assert!(bad("Anim { delay: 0.1, ..d }"));
    assert!(bad("Anim { duration:\n 0.2 }"));
    // Clean code.
    assert!(!bad("x.enter_delay(Motion::fade_of(d).as_secs_f32())"));
    assert!(!bad("// Duration::from_millis(5)"));
    assert!(!bad("x.y(); // Curve::tween(0.3, e)"));
    assert!(!bad("spring: Spring::NONE,"));
    assert!(!bad("Spring { stiffness: k, damping: d }"));
    assert!(!bad("a.delay = delay.as_secs_f32();"));
    assert_eq!(violations("a\nb\n  x.enter_delay(\n 0.1)")[0].0, 3);
}

/// Files that may call `.modal(` or `.modal_tx(` themselves: the dialog wrapper, and the popovers
/// and the image viewer, which have no scrim (they appear at once, `docs/motion.md`).
const OWN_MODAL: &[&str] = &[
    "modal.rs",
    "menu.rs",
    "card.rs",
    "pins.rs",
    "list_over.rs",
    "day_jump.rs",
    "emoji_picker.rs",
    "workspace_menu.rs",
    "nav_bar.rs",
    "popover.rs",
    "picker.rs",
    "filter_chips.rs",
    "theme_picker.rs",
    "viewer/mod.rs",
];

/// A dialog is built by `modal::layer` or `modal::scrim`, which own its scrim and panel fade. A
/// dialog that calls `.modal(` itself would skip them and open and close at once.
#[test]
fn dialogs_go_through_the_shared_wrapper() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    let mut bad = Vec::new();
    for file in files {
        let mut name = file.file_name().unwrap().to_string_lossy().to_string();
        // A `mod.rs` is named by its folder too.
        if name == "mod.rs" {
            let folder = file.parent().unwrap().file_name().unwrap();
            name = format!("{}/{name}", folder.to_string_lossy());
        }
        let text = fs::read_to_string(&file).unwrap();
        let (flat, _) = flatten(&text);
        let own = flat.contains(".modal(") || flat.contains(".modal_tx(");
        if own && !OWN_MODAL.contains(&name.as_str()) {
            bad.push(name);
        }
    }
    assert!(
        bad.is_empty(),
        "build a dialog with modal::layer or modal::scrim (fades in and out), not .modal(): {bad:?}"
    );
}

/// Rune drops movement and scale under Reduce Motion by itself, unless the app says otherwise:
/// a loop marked essential, or the flag set back.
#[test]
fn nothing_opts_out_of_reduce_motion() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    let mut bad = Vec::new();
    for file in files {
        let (flat, _) = flatten(&fs::read_to_string(&file).unwrap());
        if flat.contains(".essential(") || flat.contains("reduced_motion(false)") {
            bad.push(file.strip_prefix(&src).unwrap().display().to_string());
        }
    }
    assert!(bad.is_empty(), "these opt out of Reduce Motion: {bad:?}");
}
