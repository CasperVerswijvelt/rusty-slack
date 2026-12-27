//! UI copy says "Couldn't", not "Could not", and ends on one ellipsis character.

use std::fs;
use std::path::Path;

/// In any case.
const BANNED: [&str; 2] = ["could not ", "..."];

/// Labels as Slack writes them.
const ALLOWED: [&str; 2] = ["Reply...", "Jump to..."];

/// The string literals of `src` with their lines; comments and char literals are skipped.
fn literals(src: &str) -> Vec<(usize, String)> {
    let (mut out, mut line) = (Vec::new(), 1);
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => line += 1,
            '/' if chars.peek() == Some(&'/') => while chars.next_if(|&c| c != '\n').is_some() {},
            '\'' => {
                // `'x'` or `'\x'`; a lifetime has no closing quote and is left alone.
                let mut ahead = chars.clone();
                if ahead.next() == Some('\\') {
                    ahead.next();
                }
                ahead.next();
                if ahead.next() == Some('\'') {
                    chars = ahead;
                }
            }
            '"' => {
                let (start, mut text) = (line, String::new());
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => {
                            let escaped = chars.next();
                            // A continued string ends its line here.
                            line += usize::from(escaped == Some('\n'));
                            text.extend(escaped);
                        }
                        c => text.push(c),
                    }
                    line += usize::from(c == '\n');
                }
                out.push((start, text));
            }
            _ => {}
        }
    }
    out
}

/// `src` up to its inline test module; a `mod tests;` declaration ends nothing.
fn without_tests(src: &str) -> &str {
    const MARK: &str = "#[cfg(test)]\nmod ";
    let inline = src.match_indices(MARK).find(|(at, _)| {
        let name = src[at + MARK.len()..].lines().next();
        name.is_some_and(|l| l.ends_with('{'))
    });
    inline.map_or(src, |(at, _)| &src[..at])
}

/// Every offending literal under `dir`, demo data, tests and log lines apart.
fn scan(dir: &Path, found: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("demo") || name.starts_with("tests") {
            continue;
        }
        if path.is_dir() {
            scan(&path, found);
            continue;
        }
        let src = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let code = without_tests(&src);
        let lines: Vec<&str> = code.lines().collect();
        for (line, text) in literals(code) {
            let log = ["eprintln!", "tracing::"]
                .iter()
                .any(|m| lines[line - 1].contains(m));
            let lower = text.to_lowercase();
            let banned = BANNED.iter().any(|b| lower.contains(b));
            if banned && !log && !ALLOWED.contains(&text.as_str()) {
                found.push(format!("{}:{line}: {text}", path.display()));
            }
        }
    }
}

#[test]
fn ui_strings_keep_the_house_wording() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    for dir in ["src", "../core/src"] {
        scan(&app.join(dir), &mut found);
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}
