//! Time to the first frame with real rows when starting from a filled cache, headless, on
//! generated data: no account, no Keychain, no network (#67). A dev tool, not part of the app.
//!
//! Run: `cargo run --release -p rusty-slack --features snap --example first_frame -- --first-pixels`
//! (`-- --snap <file.png>` draws the measured frame instead).
//!
//! It writes a cache of [`CHANNELS`], [`DMS`], [`GROUPS`], [`USERS`] and [`MESSAGES`] into a new
//! temp dir and starts the signed-in path (`State::launch`) on it, with a session store whose
//! secret read never returns, like a Keychain prompt nobody answers. So the frame shows what the
//! cache alone gives, and nothing syncs. It takes no data dir, and [`in_temp`] keeps what it
//! writes, the `--snap` file too, inside the system temp dir.
//!
//! The run waits for the sidebar rows before it hands the state to Rune, so `headless_ms` in
//! Rune's `rune-first-pixels` line adds the cache load, the GPU setup and the frame one after the
//! other. The app loads the cache beside the GPU setup, so it is an upper bound. The clock starts
//! with Rune's headless run, so process launch and app setup are not in it.

use rune::{App, AppSpec};
use rusty_slack::ui::{self, State};
use slack_auth::{SessionStore, StoredSession};
use slack_store::{ConversationKind, ConversationRecord, MessageRecord, Store, UserRecord};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

const TEAM: &str = "TBENCH";
const CHANNELS: usize = 200;
const DMS: usize = 80;
const GROUPS: usize = 20;
const USERS: usize = 3_000;
const MESSAGES: usize = 100_000;

/// `path` with its links resolved, unless that lands in `data_dir`, the app's own. Never opens
/// or lists `data_dir`: a path that names it is refused before the disk is asked, and only its
/// parent is resolved. Case is ignored, as macOS and Windows do.
fn outside(path: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    let refuse = || Err(format!("{} is not allowed here", path.display()));
    let inside = |p: &Path, dir: &Path| {
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        lower(p).starts_with(lower(dir))
    };
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    if path.components().any(|c| c == Component::ParentDir) || inside(&path, data_dir) {
        return refuse();
    }
    // The deepest part that exists is resolved; the rest is still to be created.
    let Some(known) = path.ancestors().find(|p| p.symlink_metadata().is_ok()) else {
        return refuse();
    };
    // A link that leads nowhere cannot be checked.
    let Ok(real) = known.canonicalize() else {
        return refuse();
    };
    let resolved = real.join(path.strip_prefix(known).map_err(|e| e.to_string())?);
    let real_data = data_dir
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .zip(data_dir.file_name())
        .map(|(parent, name)| parent.join(name));
    if inside(&resolved, data_dir) || real_data.is_some_and(|d| inside(&resolved, &d)) {
        return refuse();
    }
    Ok(resolved)
}

/// Where the system keeps temp files. None of these is the data dir under another name.
#[cfg(unix)]
const TEMP_ROOTS: [&str; 4] = [
    "/tmp",
    "/private/tmp",
    "/var/folders",
    "/private/var/folders",
];

/// `path` resolved, only when it lands inside `temp`. An allow list, since the data dir has
/// names that a comparison misses (`/System/Volumes/Data/...`, or a changed `HOME`). `temp`
/// comes from `TMPDIR`, so on Unix it must be one of [`TEMP_ROOTS`].
fn in_temp(path: &Path, temp: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    let temp = outside(temp, data_dir)?;
    #[cfg(unix)]
    if !TEMP_ROOTS.iter().any(|root| temp.starts_with(root)) {
        return Err(format!("{} is not a system temp dir", temp.display()));
    }
    let resolved = outside(path, data_dir)?;
    if !resolved.starts_with(&temp) {
        return Err(format!("{} is not in {}", path.display(), temp.display()));
    }
    Ok(resolved)
}

/// Lists one team and never hands out its secret. Nothing here touches the Keychain.
#[derive(Clone)]
struct NoSecret;

impl SessionStore for NoSecret {
    fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
        unreachable!("the benchmark never signs in")
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(vec![TEAM.into()])
    }
    fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
        loop {
            std::thread::park();
        }
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        unreachable!("the benchmark never signs out")
    }
}

fn user_id(i: usize) -> String {
    format!("U{i:05}")
}

/// Fills `cache-TBENCH.sqlite` in `dir` with invented data.
fn fill(dir: &Path) -> slack_store::Result<()> {
    let store = Store::open(&dir.join(format!("cache-{TEAM}.sqlite")))?;
    store.put_workspace(&slack_store::WorkspaceRecord {
        team_id: TEAM.into(),
        team_name: "Benchmark".into(),
        team_url: "https://benchmark.invalid/".into(),
        self_user_id: user_id(0),
        icon_url: None,
    })?;
    let users: Vec<UserRecord> = (0..USERS)
        .map(|i| UserRecord {
            id: user_id(i),
            name: format!("person{i}"),
            real_name: format!("Person Number {i}"),
            display_name: format!("person {i}"),
            title: Some("Invented for a benchmark".into()),
            status_text: Some(String::new()),
            ..UserRecord::default()
        })
        .collect();
    store.put_users(&users)?;
    let total = CHANNELS + DMS + GROUPS;
    let per_conversation = MESSAGES / total;
    let ts = |conv: usize, n: usize| format!("{}.{conv:06}", 1_790_000_000 + n * 60);
    let conversations: Vec<ConversationRecord> = (0..total)
        .map(|i| {
            let dm = (CHANNELS..CHANNELS + DMS).contains(&i);
            let group = i >= CHANNELS + DMS;
            ConversationRecord {
                id: format!("C{i:05}"),
                name: format!("channel-{i}"),
                kind: match (dm, group) {
                    (true, _) => ConversationKind::Im,
                    (_, true) => ConversationKind::Mpim,
                    _ => ConversationKind::Channel,
                },
                is_private: dm || group || i % 5 == 0,
                unread: i % 7 == 0,
                mentions: u32::from(i % 29 == 0),
                latest_ts: Some(ts(i, per_conversation - 1)),
                dm_peer: dm.then(|| user_id(i)),
                mpim_members: if group {
                    (i..i + 4).map(user_id).collect()
                } else {
                    Vec::new()
                },
                last_read: Some(ts(i, per_conversation - 2)),
            }
        })
        .collect();
    store.put_conversations(&conversations)?;
    for (i, c) in conversations.iter().enumerate() {
        // The remainder goes to the first conversations.
        let count = per_conversation + usize::from(i < MESSAGES % total);
        let messages: Vec<MessageRecord> = (0..count)
            .map(|n| MessageRecord {
                channel: c.id.clone(),
                ts: ts(i, n),
                user: Some(user_id((i + n) % USERS)),
                text: format!(
                    "Message {n}: the build is green again, I moved the check into its own step \
                     and left a note for <@{}>.",
                    user_id(n % USERS)
                ),
                edited: false,
                reply_count: 0,
                subtype: None,
                author_name: None,
                bot_id: None,
                app_id: None,
                bot: None,
                thread_ts: None,
                latest_reply: None,
                reactions: Vec::new(),
                files: Vec::new(),
                attachments: Vec::new(),
                blocks: Vec::new(),
                pinned_to: Vec::new(),
                rich_text: Vec::new(),
            })
            .collect();
        store.put_messages(&c.id, &messages)?;
    }
    Ok(())
}

/// The arguments it runs with: Rune reads them itself, and without one it would open a window.
fn check_args(args: &[String], data_dir: &Path) -> Result<(), String> {
    match args {
        [flag] if flag == "--first-pixels" => Ok(()),
        [flag, png] if flag == "--snap" => {
            in_temp(Path::new(png), &std::env::temp_dir(), data_dir).map(drop)
        }
        _ => Err("usage: first_frame --first-pixels | --snap <file.png>".into()),
    }
}

fn run() -> Result<(), String> {
    if !cfg!(any(debug_assertions, feature = "snap")) {
        return Err("a release build needs --features snap".into());
    }
    let data_dir = slack_auth::data_dir().map_err(|e| e.to_string())?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    check_args(&args, &data_dir)?;
    let name = format!("rusty-slack-first-frame-{}", std::process::id());
    let temp = std::env::temp_dir();
    let dir = in_temp(&temp.join(name), &temp, &data_dir)?;
    // Fails on an existing folder, so it only ever fills and removes its own.
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    fill(&dir).map_err(|e| e.to_string())?;
    let size = std::fs::metadata(dir.join(format!("cache-{TEAM}.sqlite")))
        .map_err(|e| e.to_string())?
        .len();
    println!(
        "cache: {CHANNELS} channels, {DMS} DMs, {GROUPS} group DMs, {USERS} users, \
         {MESSAGES} messages, {:.1} MB",
        size as f64 / 1e6
    );

    let app = App::new(AppSpec {
        poll: Some(ui::poll),
        fonts: &[
            include_bytes!("../assets/fonts/Lato-Regular.ttf"),
            include_bytes!("../assets/fonts/Lato-Bold.ttf"),
            include_bytes!("../assets/fonts/Lato-Italic.ttf"),
            include_bytes!("../assets/fonts/Lato-BoldItalic.ttf"),
        ],
        families: ("Lato, Inter", "ui-monospace"),
        setup: Some(|s: &mut State, waker| s.setup(waker)),
        min_size: Some(ui::theme::MIN_WINDOW),
        ..AppSpec::without_init(slack_core::APP_NAME, (1200.0, 800.0), ui::view)
    });
    let handle = Some(app.handle());
    let data = dir.clone();
    app.init(move || {
        let start = Instant::now();
        let mut state = State::launch(handle, data, NoSecret, chrono_tz::Tz::UTC);
        let rows = loop {
            state.refresh();
            let sections = &state.view_state().sections;
            let rows: usize = sections.iter().map(|s| s.rows.len()).sum();
            if rows > 0 {
                break rows;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "no cached rows");
            std::thread::sleep(Duration::from_micros(200));
        };
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!("cache_rows_ms {ms:.1} ({rows} sidebar rows)");
        state
    })
    .run();
    std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("first_frame: {e}");
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the app's data dir inside a temp root of its own.
    fn roots(test: &str) -> (PathBuf, PathBuf) {
        let name = format!("rusty-slack-guard-{test}-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let data = root.join("support").join("rusty-slack");
        std::fs::create_dir_all(&data).unwrap();
        (root.canonicalize().unwrap(), data)
    }

    #[test]
    fn the_data_dir_and_anything_in_it_is_refused() {
        let (root, data) = roots("inside");
        for path in [data.clone(), data.join("scratch"), data.join("a.png")] {
            assert!(outside(&path, &data).is_err(), "{}", path.display());
        }
        let cased = root.join("support").join("RUSTY-SLACK").join("x");
        std::fs::create_dir_all(cased.parent().unwrap()).unwrap();
        assert!(outside(&cased, &data).is_err(), "case");
        let dots = root.join("support").join("..").join("support");
        assert!(outside(&dots.join("rusty-slack").join("x"), &data).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_into_the_data_dir_is_refused() {
        let (root, data) = roots("link");
        let link = root.join("link");
        std::os::unix::fs::symlink(&data, &link).unwrap();
        assert!(outside(&link.join("scratch"), &data).is_err());
        assert!(outside(&link, &data).is_err(), "the link itself");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_beside_it_is_allowed() {
        let (root, data) = roots("beside");
        let beside = root.join("support").join("rusty-slack-bench");
        assert_eq!(outside(&beside, &data), Ok(beside.clone()));
        assert!(check_args(&["--first-pixels".into()], &data).is_ok());
        let snap = data.join("a.png").display().to_string();
        assert!(check_args(&["--snap".into(), snap], &data).is_err());
        assert!(check_args(&["--data-dir".into(), "x".into()], &data).is_err());
        assert!(check_args(&[], &data).is_err(), "it would open a window");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_path_in_the_temp_dir_is_allowed() {
        let (root, data) = roots("temp");
        let temp = std::env::temp_dir();
        assert!(in_temp(&root.join("a.png"), &temp, &data).is_ok());
        // Outside temp, whatever it is called: the data dir by another name, or the real one
        // after `HOME` moved `data` elsewhere.
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let alias = Path::new("/System/Volumes/Data/Users/nobody/a.png");
        for path in [&manifest.join("a.png"), alias] {
            assert!(in_temp(path, &temp, &data).is_err(), "{}", path.display());
            let snap = vec!["--snap".into(), path.display().to_string()];
            assert!(check_args(&snap, &data).is_err(), "{}", path.display());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_temp_dir_itself_is_checked() {
        let (root, data) = roots("tmpdir");
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(in_temp(&manifest.join("a.png"), manifest, &data).is_err());
        assert!(in_temp(&data.join("a.png"), &data, &data).is_err());
        let link = root.join("link");
        std::os::unix::fs::symlink(manifest, &link).unwrap();
        assert!(in_temp(&link.join("a.png"), &std::env::temp_dir(), &data).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
