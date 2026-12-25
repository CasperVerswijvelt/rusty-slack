//! The accessibility rule test: Rune's audit over every scene, so a new scene is covered by
//! itself. What fails today is listed in `a11y_known.rs`.

use super::{SCENES, scene};
use known::KNOWN;
use rune::A11yAuditRule;

#[path = "a11y_known.rs"]
mod known;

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

fn audit(part: usize) {
    let mut failures = Vec::new();
    for (name, setup) in SCENES.iter().skip(part).step_by(PARTS) {
        // Shown with a failure: a setup that panics does not name its scene.
        eprintln!("scene {name}");
        let rt = scene(name, *setup, false);
        let issues = rt.a11y_audit();
        let mut used = Vec::new();
        for issue in &issues {
            let subject = match &issue.key {
                Some(key) => key.clone(),
                None => format!("{}: {}", issue.role, issue.detail),
            };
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
                if k.seen == *name && !used.contains(&i) {
                    let rule = k.rule.as_str();
                    failures.push(format!(
                        "{name}: {}: {rule}: listed as known and gone, remove the entry",
                        k.pattern
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}\n", failures.join("\n"));
}

#[test]
fn every_known_issue_names_a_scene() {
    let lost: Vec<&str> = KNOWN
        .iter()
        .copied()
        .flatten()
        .filter(|k| !SCENES.iter().any(|(name, _)| *name == k.seen))
        .map(|k| k.seen)
        .collect();
    // The PDF scenes exist on macOS only.
    assert!(
        lost.is_empty() || cfg!(not(target_os = "macos")),
        "{lost:?}"
    );
}

#[test]
fn audit_1() {
    audit(0);
}

#[test]
fn audit_2() {
    audit(1);
}

#[test]
fn audit_3() {
    audit(2);
}

#[test]
fn audit_4() {
    audit(3);
}

#[test]
fn audit_5() {
    audit(4);
}

#[test]
fn audit_6() {
    audit(5);
}

#[test]
fn audit_7() {
    audit(6);
}

#[test]
fn audit_8() {
    audit(7);
}
