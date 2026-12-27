//! Keeps the tests independent of how fast the core and the machine are: see "Slow run" in
//! `docs/platforms.md`. Every count is exact, so a list only gets shorter.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The `sleep(` of each app test file.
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
    ("record/main.rs", 1),
    ("record/video.rs", 1),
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

/// The `sleep(` of each core test file that runs on the real clock. A file whose tests all start
/// paused sleeps in virtual time and is left out.
const CORE_SLEEPS: &[(&str, usize)] = &[
    ("activity/main.rs", 1),
    ("details_support/mod.rs", 2),
    ("dialogs.rs", 6),
    ("later/main.rs", 1),
    ("media/download_all.rs", 2),
    ("media/downloads.rs", 1),
    ("media/loader.rs", 21),
    ("media/open.rs", 1),
    ("notify_support/mod.rs", 2),
    ("pins_support/run.rs", 1),
    ("read_state/main.rs", 3),
    ("read_state/mark_unread.rs", 5),
    ("realtime/connection.rs", 3),
    ("realtime/presence.rs", 5),
    ("realtime/realtime_support/mod.rs", 1),
    ("section_writes/main.rs", 1),
    ("sections.rs", 1),
    ("send_blocks.rs", 4),
    ("slash.rs", 1),
    ("status.rs", 5),
    ("sync/drafts.rs", 1),
    ("sync/jump.rs", 5),
    ("sync/jump_date.rs", 2),
    ("sync/launch.rs", 1),
    ("sync/search.rs", 3),
    ("sync/sync_support/mod.rs", 1),
    ("sync/writes.rs", 3),
    ("update.rs", 3),
    ("uploads/broadcast.rs", 6),
    ("uploads/main.rs", 1),
    ("uploads/new_message.rs", 1),
    ("views/main.rs", 2),
];

/// Folders whose sleeps are not waits of a test: the shared waits, and the tools run by hand.
const NOT_COUNTED: [&str; 3] = ["support", "bench", "rules"];

/// Blocking work of core that is counted apart from the call that starts it: the file, how many,
/// and where it is counted.
const RAW: &[(&str, usize, &str)] = &[
    ("sync/kept_files.rs", 1, "`counted(looks.join_next())`"),
    ("sync/pdf.rs", 1, "`counted(kept)`"),
];

/// Threads of core that `settle_for_test` does not wait for: the file, how many, and why that is
/// fine.
const THREADS: &[(&str, usize, &str)] = &[
    ("custom_emoji.rs", 1, "a unit test with its own deadline"),
    (
        "login_start.rs",
        2,
        "started by the window, which shows the answer in a row",
    ),
    (
        "media/folder.rs",
        1,
        "started by the window, which shows the answer in a row",
    ),
    (
        "media/open.rs",
        1,
        "reaps the opener, which nothing waits for",
    ),
];

/// Every `.rs` file under `dir` of this crate, named from there with `/`.
fn rust_files(dir: &str) -> Vec<(String, PathBuf)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let mut found = Vec::new();
    let mut dirs = vec![dir.clone()];
    while let Some(d) = dirs.pop() {
        for entry in fs::read_dir(d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = path.strip_prefix(&dir).unwrap().components();
                let name: Vec<_> = name.map(|c| c.as_os_str().to_string_lossy()).collect();
                found.push((name.join("/"), path));
            }
        }
    }
    found
}

/// The code of `text` without comment lines and spaces, so that where rustfmt wraps a call does
/// not matter.
fn squeeze(text: &str) -> String {
    let code = text.lines().filter(|l| !l.trim_start().starts_with("//"));
    code.flat_map(str::split_whitespace).collect()
}

/// Every test of the file starts paused.
fn all_paused(text: &str) -> bool {
    let mut tests = text
        .lines()
        .map(str::trim_start)
        .filter(|l| l.starts_with("#[test]") || l.starts_with("#[tokio::test"))
        .peekable();
    tests.peek().is_some() && tests.all(|l| l.contains("start_paused"))
}

/// How often blocking work starts outside a `counted(` call.
fn uncounted(code: &str) -> usize {
    let starts = ["spawn_blocking(", "tokio::fs"];
    let starts = starts.iter().flat_map(|what| code.match_indices(what));
    starts
        .filter(|(at, _)| {
            let before = code[..*at].trim_end_matches("tokio::task::");
            !before.ends_with("counted(")
        })
        .count()
}

/// Fails for each file of `dir` whose count differs from the listed one.
fn assert_listed<'a>(
    dir: &str,
    count: impl Fn(&str, &str) -> usize,
    listed: impl Iterator<Item = (&'a str, usize)>,
    why: &str,
) {
    let found: BTreeMap<String, usize> = rust_files(dir)
        .into_iter()
        .map(|(name, path)| {
            let n = count(&name, &fs::read_to_string(path).unwrap());
            (name, n)
        })
        .collect();
    let listed: BTreeMap<String, usize> = listed.map(|(f, n)| (f.to_string(), n)).collect();
    let names: BTreeSet<&String> = found.keys().chain(listed.keys()).collect();
    let wrong: Vec<String> = names
        .into_iter()
        .filter_map(|name| {
            let is = found.get(name).copied().unwrap_or(0);
            let may = listed.get(name).copied().unwrap_or(0);
            (is != may).then(|| format!("{name}: {is} found, {may} listed"))
        })
        .collect();
    assert!(wrong.is_empty(), "{why}: {wrong:?}");
}

const SLEEP: &str = "a fixed sleep fails on a slow machine. Wait with `settle` or on a condition \
                     (`support`), or lower the list when one went";

#[test]
fn no_new_fixed_sleeps_in_app_tests() {
    let count = |name: &str, text: &str| match name.split('/').next() {
        Some(folder) if NOT_COUNTED.contains(&folder) => 0,
        _ => squeeze(text).matches("sleep(").count(),
    };
    assert_listed("tests", count, SLEEPS.iter().copied(), SLEEP);
}

#[test]
fn no_new_fixed_sleeps_in_core_tests() {
    let count = |_: &str, text: &str| match all_paused(text) {
        true => 0,
        false => squeeze(text).matches("sleep(").count(),
    };
    assert_listed("../core/tests", count, CORE_SLEEPS.iter().copied(), SLEEP);
}

#[test]
fn core_counts_its_blocking_work() {
    let count = |name: &str, text: &str| match name {
        "idle.rs" => 0,
        _ => uncounted(&squeeze(text)),
    };
    let listed = RAW.iter().map(|(f, n, _)| (*f, *n));
    let why = "`settle_for_test` does not see this work: start it through `counted` \
               (crates/core/src/idle.rs)";
    assert_listed("../core/src", count, listed, why);
}

#[test]
fn core_starts_no_thread_it_cannot_wait_for() {
    let count = |name: &str, text: &str| match name {
        "idle.rs" => 0,
        _ => squeeze(text).matches("thread::spawn(").count(),
    };
    let listed = THREADS.iter().map(|(f, n, _)| (*f, *n));
    let why = "`settle_for_test` does not see this thread: use `counted`, or list it with why";
    assert_listed("../core/src", count, listed, why);
}
