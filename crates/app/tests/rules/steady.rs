//! Keeps the tests independent of how fast the core and the machine are: see "Slow run" in
//! `docs/platforms.md`.

use std::fs;
use std::path::{Path, PathBuf};

/// The `sleep(` of each app test file when the rule came. Only lower these.
const SLEEPS: &[(&str, usize)] = &[
    ("bookmarks_late.rs", 2),
    ("channels/list_fades.rs", 2),
    ("composer/join_bar.rs", 1),
    ("composer/slash_write.rs", 1),
    ("composer/take_back.rs", 1),
    ("layout/app_controls.rs", 1),
    ("layout/app_dialog.rs", 2),
    ("layout/app_dialog_controls.rs", 1),
    ("layout/app_dialog_motion.rs", 2),
    ("layout/modal_motion.rs", 2),
    ("media/copy_image.rs", 1),
    ("media/fold_motion.rs", 2),
    ("media/media.rs", 3),
    ("media/text_cards.rs", 1),
    ("media/viewer.rs", 1),
    ("messages/custom_emoji.rs", 5),
    ("messages/day_menu.rs", 1),
    ("messages/edit_motion.rs", 1),
    ("messages/late_bar_save.rs", 2),
    ("messages/save_while_loading.rs", 2),
    ("messages/saved_motion.rs", 3),
    ("messages/thread_layout.rs", 1),
    ("reading/on_view.rs", 1),
    ("reading/opening_a_channel.rs", 1),
    ("reading/switching_back.rs", 1),
    ("reading/unread_bar.rs", 3),
    ("scenes/a11y_dialogs.rs", 1),
    ("scenes/app_dialogs.rs", 1),
    ("scenes/pictures.rs", 1),
    ("scenes/shell.rs", 1),
    ("scenes/snippets.rs", 1),
    ("scenes/viewer_text.rs", 1),
    ("settings/prefs.rs", 3),
    ("sidebar/section_menus.rs", 1),
    ("sidebar/section_motion.rs", 1),
    ("sidebar/workspaces.rs", 2),
    ("system/background.rs", 1),
    ("system/dialog_returns.rs", 2),
    ("system/notifications.rs", 4),
    ("system/settle.rs", 4),
    ("system/startup.rs", 1),
];

/// Folders whose sleeps are not waits of a test: the shared waits, and the tools run by hand.
const NOT_COUNTED: [&str; 4] = ["support", "bench", "record", "rules"];

/// Blocking work of core that is counted apart from the line that starts it: the file, how many,
/// and where it is counted.
const RAW: &[(&str, usize, &str)] = &[
    ("sync/kept_files.rs", 1, "`counted(looks.join_next())`"),
    ("sync/pdf.rs", 1, "`counted(kept)`"),
];

/// Every `.rs` file under `dir`, named from there with `/`.
fn rust_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for entry in fs::read_dir(d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.strip_prefix(dir).unwrap().components();
                let name: Vec<_> = name.map(|c| c.as_os_str().to_string_lossy()).collect();
                found.push((name.join("/"), path));
            }
        }
    }
    found
}

/// How many lines of code hold one of `what`, lines holding `but` and comments left out.
fn lines_with(text: &str, what: &[&str], but: Option<&str>) -> usize {
    let code = text.lines().filter(|l| !l.trim_start().starts_with("//"));
    code.filter(|l| what.iter().any(|w| l.contains(w)) && !but.is_some_and(|b| l.contains(b)))
        .count()
}

#[test]
fn no_new_fixed_sleeps_in_app_tests() {
    let mut found = Vec::new();
    for (name, path) in rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")) {
        if NOT_COUNTED.contains(&name.split('/').next().unwrap()) {
            continue;
        }
        let allowed = SLEEPS.iter().find(|(f, _)| *f == name).map_or(0, |a| a.1);
        let text = fs::read_to_string(path).unwrap();
        let sleeps = lines_with(&text, &["sleep("], None);
        if sleeps > allowed {
            found.push(format!("{name}: {sleeps} sleeps, {allowed} allowed"));
        }
    }
    assert!(
        found.is_empty(),
        "a fixed sleep fails on a slow machine. Wait with `settle` or on a condition \
         (`support`): {found:?}"
    );
}

#[test]
fn core_counts_its_blocking_work() {
    let mut found = Vec::new();
    for (name, path) in rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/src")) {
        if name == "idle.rs" {
            continue;
        }
        let allowed = RAW.iter().find(|(f, ..)| *f == name).map_or(0, |a| a.1);
        let text = fs::read_to_string(path).unwrap();
        let raw = lines_with(&text, &["spawn_blocking(", "tokio::fs"], Some("counted("));
        if raw > allowed {
            found.push(format!("{name}: {raw} uncounted, {allowed} allowed"));
        }
    }
    assert!(
        found.is_empty(),
        "`settle_for_test` does not see this work: start it through `counted` \
         (crates/core/src/idle.rs): {found:?}"
    );
}
