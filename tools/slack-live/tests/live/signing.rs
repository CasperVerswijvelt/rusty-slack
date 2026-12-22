//! `scripts/sign-live-tool` on copies in a temp dir: an unhardened binary must never pass, or an
//! injected library could fake the approval of a press.

use super::*;
use std::path::Path;
use std::process::{Command, Output};

fn sign_tool(args: &[&str], file: &Path) -> Output {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/sign-live-tool");
    Command::new(script).args(args).arg(file).output().unwrap()
}

/// What `codesign -d` prints about `file`, from `key` to the end of the line.
fn detail(file: &Path, key: &str) -> String {
    let out = Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=4"])
        .arg(file)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let at = text.find(key).unwrap_or_else(|| panic!("no {key}: {text}"));
    text[at..].lines().next().unwrap().to_owned()
}

#[test]
fn only_a_hardened_binary_without_entitlements_passes() {
    let dir = pace_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let built = Path::new(env!("CARGO_BIN_EXE_slack-live"));
    let tool = dir.join("slack-live.new.1");
    std::fs::copy(built, &tool).unwrap();

    let refused = |why: &str| {
        let out = sign_tool(&["--check"], &tool);
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!out.status.success() && err.contains(why), "{why}: {err}");
    };
    refused("hardened runtime");

    let out = sign_tool(&[], &tool);
    assert!(out.status.success(), "{out:?}");
    let checked = sign_tool(&["--check"], &tool);
    assert!(checked.status.success(), "{checked:?}");
    // The sitting compares this line between the install and a later check.
    let cdhash = detail(&tool, "CDHash=").replace("CDHash=", "cdhash: ");
    for out in [&out, &checked] {
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end(), cdhash);
    }
    assert!(detail(&tool, "flags=").contains("runtime"));
    // Not the temp file's name: that would make every install a changed binary.
    assert_eq!(detail(&tool, "Identifier="), detail(built, "Identifier="));
    let help = Command::new(&tool).arg("help").output().unwrap();
    assert!(help.status.success(), "{help:?}");

    let plist = dir.join("entitlements.plist");
    std::fs::write(
        &plist,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>com.apple.security.get-task-allow</key><true/></dict></plist>"#,
    )
    .unwrap();
    let weak = Command::new("/usr/bin/codesign")
        .args([
            "--force",
            "--options",
            "runtime",
            "-s",
            "-",
            "--entitlements",
        ])
        .args([&plist, &tool])
        .status()
        .unwrap();
    assert!(weak.success());
    refused("entitlements");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_unsigned_binary_is_refused_with_a_message() {
    let dir = pace_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let tool = dir.join("slack-live.new.1");
    std::fs::copy(env!("CARGO_BIN_EXE_slack-live"), &tool).unwrap();
    let stripped = Command::new("/usr/bin/codesign")
        .arg("--remove-signature")
        .arg(&tool)
        .status()
        .unwrap();
    assert!(stripped.success());

    for (args, why) in [
        (&[][..], "no signing identifier"),
        (&["--check"][..], "the signature is not valid"),
    ] {
        let out = sign_tool(args, &tool);
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!out.status.success(), "{args:?}");
        assert!(
            err.contains(&format!("sign-live-tool: {why}")),
            "{args:?}: {err}"
        );
    }

    std::fs::remove_dir_all(&dir).unwrap();
}
