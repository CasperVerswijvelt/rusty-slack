//! Launch, Keychain sessions, multiple teams and sign-out.

use crate::sync_support::*;
use slack_core::*;
use slack_store::{ConversationKind, ConversationRecord, Store};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

#[test]
fn cached_state_shows_before_session_loads() {
    let dir = std::env::temp_dir().join(format!("slack-core-launch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cache = Store::open(&dir.join("cache-T1.sqlite")).unwrap();
    cache
        .put_conversations(&[ConversationRecord {
            id: "C1".into(),
            name: "general".into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: vec![],
            last_read: None,
        }])
        .unwrap();
    drop(cache);

    let (release, wait) = channel();
    let sessions = SlowSessions {
        teams: vec!["T1".into()],
        release: Mutex::new(wait),
    };
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let started = Instant::now();
    let core = Core::launch(dir.clone(), sessions, chrono_tz::UTC, None, move || {
        let _ = tx.lock().unwrap().send(());
    });
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "launch returned at once"
    );
    assert_eq!(core.view().status, Status::Loading);

    // The Keychain read is still waiting: the cache shows anyway.
    let v = wait_for(&core, &rx, |v| !v.sections.is_empty());
    assert_eq!(v.status, Status::Loading);
    assert_eq!(row_names(&v, 0), ["general"]);

    // No session in the Keychain: the sign-in screen's status.
    release.send(()).unwrap();
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(v.status, Status::NoSession);
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

fn launch(dir: &std::path::Path, sessions: ScriptedSessions) -> (Core, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::launch(
        dir.to_path_buf(),
        sessions,
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (core, rx)
}

/// A denied or failed Keychain read is an error with a retry, never the sign-in screen (which
/// could overwrite a session that still exists). "Try again" reads the Keychain again.
#[test]
fn keychain_read_failure_is_an_error_not_sign_in() {
    let dir = temp_dir("keychain-fail");
    let calls = Arc::new(AtomicUsize::new(0));
    let sessions = ScriptedSessions {
        teams: vec![],
        loads: Mutex::new(vec![
            Err(slack_auth::Error::Keychain("denied".into())),
            Ok(vec![]),
        ]),
        gate: None,
        calls: calls.clone(),
        deleted: Arc::default(),
    };
    let (core, rx) = launch(&dir, sessions);
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    // The store's name in the text differs per OS.
    assert!(
        matches!(&v.status, Status::Error(m) if m.starts_with("Could not read your saved Slack session")),
        "{:?}",
        v.status
    );
    let quit = std::time::Instant::now();
    core.flush_drafts();
    assert!(
        quit.elapsed() < Duration::from_millis(500),
        "quit does not wait on the Keychain"
    );

    core.send(Command::Refresh);
    let v = wait_for(&core, &rx, |v| v.status == Status::NoSession);
    assert_eq!(v.status, Status::NoSession);
    assert_eq!(calls.load(Ordering::SeqCst), 2, "retried the Keychain read");
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The cached rows show, so a clip can be pressed: it fails at once, each press anew.
#[test]
fn a_clip_asked_for_while_the_keychain_is_unreadable_fails() {
    let dir = temp_dir("keychain-fail-clip");
    cache_with(&dir, "T1", "C1", "general");
    let failing = |teams: Vec<String>| ScriptedSessions {
        teams,
        loads: Mutex::new(vec![Err(slack_auth::Error::Keychain("denied".into()))]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let key = ClipKey {
        channel: "C1".into(),
        ts: "1.000000".into(),
        file_id: "F1".into(),
    };
    let ask = |core: &Core, rx: &Receiver<()>| {
        let seen = core.view().clip_load.as_ref().map(|l| l.seq);
        core.send(Command::LoadClip(key.clone()));
        let v = wait_for(core, rx, |v| v.clip_load.as_ref().map(|l| l.seq) != seen);
        let load = v.clip_load.clone().unwrap();
        assert_eq!((load.key, load.state), (key.clone(), ClipLoadState::Failed));
        assert!(matches!(v.status, Status::Error(_)), "the status stays");
    };

    let (core, rx) = launch(&dir, failing(vec!["T1".into()]));
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    ask(&core, &rx);
    ask(&core, &rx);
    drop(core);

    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let sessions = failing(vec!["T1".into()]);
    let core = Core::launch_team(
        dir.clone(),
        "T1".into(),
        sessions,
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    ask(&core, &rx);
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A number the app has seen would read as the old answer, and the ring would stay.
#[test]
fn clip_load_numbers_go_on_after_a_keychain_retry() {
    let dir = temp_dir("keychain-retry-clip");
    cache_with(&dir, "T1", "C1", "general");
    let closed: url::Url = "http://127.0.0.1:9/".parse().unwrap();
    let secrets = FakeSessions::new(&["T1"], &["T1"]);
    let mut session = secrets.secrets.lock().unwrap()["T1"].clone();
    session.team_url = closed;
    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![
            Err(slack_auth::Error::Keychain("denied".into())),
            Ok(vec![session]),
        ]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let (core, rx) = launch(&dir, sessions);
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    let ask = |file: &str| {
        core.send(Command::LoadClip(ClipKey {
            channel: "C1".into(),
            ts: "1.000000".into(),
            file_id: file.into(),
        }));
        let of_file = |v: &ViewState| v.clip_load.as_ref().is_some_and(|l| l.key.file_id == file);
        wait_for(&core, &rx, of_file)
            .clip_load
            .as_ref()
            .unwrap()
            .seq
    };
    let refused = ask("F1");
    core.send(Command::Refresh);
    wait_for(&core, &rx, |v| v.clip_load.is_none());
    assert!(ask("F2") > refused);
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Sign out" on the Keychain error screen forgets the previewed team: its cache file and its
/// saved session. Nothing reads the Keychain again.
#[test]
fn launch_sign_out_while_keychain_unreadable_forgets_team() {
    let dir = temp_dir("keychain-fail-sign-out");
    cache_with(&dir, "T1", "C1", "general");
    let calls = Arc::new(AtomicUsize::new(0));
    let deleted: Arc<Mutex<Vec<String>>> = Arc::default();
    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![Err(slack_auth::Error::Keychain("denied".into()))]),
        gate: None,
        calls: calls.clone(),
        deleted: deleted.clone(),
    };
    let (core, rx) = launch(&dir, sessions);
    wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    core.send(Command::SignOut);
    wait_for(&core, &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert_eq!(*deleted.lock().unwrap(), ["T1"]);
    assert!(!dir.join("cache-T1.sqlite").exists(), "cache file deleted");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "no second Keychain read");
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Recent searches live in the team's cache file: signing out deletes them with it.
#[test]
fn launch_sign_out_removes_recent_searches() {
    let dir = temp_dir("sign-out-searches");
    cache_with(&dir, "T1", "C1", "general");
    let path = dir.join("cache-T1.sqlite");
    Store::open(&path)
        .unwrap()
        .touch_search("launch", 1)
        .unwrap();
    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![Err(slack_auth::Error::Keychain("denied".into()))]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let (core, rx) = launch(&dir, sessions);
    let v = wait_for(&core, &rx, |v| matches!(v.status, Status::Error(_)));
    assert_eq!(v.searches, ["launch"], "restored from the cache");
    core.send(Command::SignOut);
    wait_for(&core, &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert!(!path.exists(), "the cache file, searches included, is gone");
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

fn cache_with(dir: &std::path::Path, team: &str, id: &str, name: &str) {
    let cache = Store::open(&dir.join(format!("cache-{team}.sqlite"))).unwrap();
    cache
        .put_conversations(&[ConversationRecord {
            id: id.into(),
            name: name.into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: vec![],
            last_read: None,
        }])
        .unwrap();
}

/// sessions.json lists A then B but only B has a Keychain item: B's cache replaces A's preview
/// before B syncs, and a channel of A opened during the preview never reaches B's Core.
#[test]
fn launch_switches_to_the_team_whose_session_loads() {
    let dir = temp_dir("launch-switch");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    cache_with(&dir, "TB", "CB1", "beta-room");
    let session_b = slack_auth::StoredSession {
        team_id: "TB".into(),
        team_name: "Beta".into(),
        // A closed local port: sync fails at once, never the network.
        team_url: "http://127.0.0.1:1/".parse().unwrap(),
        token: secrecy::SecretString::from("t"),
        d_cookie: secrecy::SecretString::from("d"),
    };
    let (release, wait) = channel();
    let sessions = ScriptedSessions {
        teams: vec!["TA".into(), "TB".into()],
        loads: Mutex::new(vec![Ok(vec![session_b])]),
        gate: Some(Mutex::new(wait)),
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    // Every published view, in order.
    let seen: Arc<Mutex<Vec<Arc<ViewState>>>> = Arc::default();
    let cell: Arc<std::sync::OnceLock<std::sync::Weak<Core>>> = Arc::default();
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let (seen2, cell2) = (seen.clone(), cell.clone());
    let core = Arc::new(Core::launch(
        dir.clone(),
        sessions,
        chrono_tz::UTC,
        None,
        move || {
            if let Some(core) = cell2.get().and_then(std::sync::Weak::upgrade) {
                seen2.lock().unwrap().push(core.view());
            }
            let _ = tx.lock().unwrap().send(());
        },
    ));
    cell.set(Arc::downgrade(&core)).unwrap();

    let v = wait_for(&core, &rx, |v| !v.sections.is_empty());
    assert_eq!(row_names(&v, 0), ["alpha-room"], "A's cache previews");
    core.send(Command::OpenChannel("CA1".into()));

    release.send(()).unwrap();
    let v = wait_for(&core, &rx, |v| v.status != Status::Loading);
    assert_eq!(row_names(&v, 0), ["beta-room"]);
    let switched = seen.lock().unwrap().iter().any(|v| {
        v.status == Status::Loading && !v.sections.is_empty() && row_names(v, 0) == ["beta-room"]
    });
    assert!(switched, "B's cache published before its sync ended");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(core.view().selected, None, "A's channel never opened in B");
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A session store whose clones share state. `secrets` holds the teams with a saved session.
/// Records the thread of each `load`, and each `delete`.
#[derive(Clone, Default)]
struct FakeSessions {
    teams: Arc<Mutex<Vec<String>>>,
    secrets: Arc<Mutex<HashMap<String, slack_auth::StoredSession>>>,
    loads: Arc<Mutex<Vec<(String, std::thread::ThreadId)>>>,
    deleted: Arc<Mutex<Vec<String>>>,
}

impl FakeSessions {
    /// Lists `teams`; those in `with_secret` have a session aimed at a closed local port, so
    /// sync fails at once and never reaches the network.
    fn new(teams: &[&str], with_secret: &[&str]) -> Self {
        let f = FakeSessions::default();
        *f.teams.lock().unwrap() = teams.iter().map(|t| t.to_string()).collect();
        for t in with_secret {
            f.secrets.lock().unwrap().insert(
                t.to_string(),
                slack_auth::StoredSession {
                    team_id: t.to_string(),
                    team_name: format!("Team {t}"),
                    team_url: "http://127.0.0.1:1/".parse().unwrap(),
                    token: secrecy::SecretString::from("t"),
                    d_cookie: secrecy::SecretString::from("d"),
                },
            );
        }
        f
    }
}

impl slack_auth::SessionStore for FakeSessions {
    fn save(&self, _: &slack_auth::StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(self.teams.lock().unwrap().clone())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<slack_auth::StoredSession>> {
        panic!("a core reads only its own team's secret");
    }
    fn load(&self, team_id: &str) -> slack_auth::Result<Option<slack_auth::StoredSession>> {
        let at = (team_id.to_string(), std::thread::current().id());
        self.loads.lock().unwrap().push(at);
        Ok(self.secrets.lock().unwrap().get(team_id).cloned())
    }
    fn delete(&self, team_id: &str) -> slack_auth::Result<()> {
        self.deleted.lock().unwrap().push(team_id.into());
        self.teams.lock().unwrap().retain(|t| t != team_id);
        self.secrets.lock().unwrap().remove(team_id);
        Ok(())
    }
}

fn launch_all(dir: &std::path::Path, sessions: FakeSessions) -> (Vec<Core>, Receiver<()>) {
    let (tx, rx) = channel();
    let tx = Arc::new(Mutex::new(tx));
    let cores = Core::launch_all(
        dir.to_path_buf(),
        sessions,
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    (cores, rx)
}

fn team_ids(cores: &[Core]) -> Vec<String> {
    cores.iter().map(|c| c.view().team_id.clone()).collect()
}

#[test]
fn launch_all_one_core_per_session_in_order() {
    let dir = temp_dir("launch-all");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    cache_with(&dir, "TB", "CB1", "beta-room");
    let sessions = FakeSessions::new(&["TA", "TB"], &["TA", "TB"]);
    let (cores, rx) = launch_all(&dir, sessions.clone());
    assert_eq!(team_ids(&cores), ["TA", "TB"], "known before any read");
    for (core, room) in cores.iter().zip(["alpha-room", "beta-room"]) {
        let v = wait_for(core, &rx, |v| v.status != Status::Loading);
        assert_eq!(v.status, Status::Offline, "synced with its own session");
        assert_eq!(row_names(&v, 0), [room], "its own cache");
    }
    let mut loads = sessions.loads.lock().unwrap().clone();
    assert!(
        loads.iter().all(|(_, t)| *t != std::thread::current().id()),
        "secrets are read on the core threads"
    );
    loads.sort_by(|a, b| a.0.cmp(&b.0));
    let teams: Vec<_> = loads.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(teams, ["TA", "TB"], "each core read its own team once");
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn launch_all_team_without_secret_is_no_session() {
    let dir = temp_dir("launch-all-nosecret");
    let sessions = FakeSessions::new(&["TA", "TB"], &["TB"]);
    let (cores, rx) = launch_all(&dir, sessions.clone());
    let v = wait_for(&cores[0], &rx, |v| v.status != Status::Loading);
    assert_eq!(
        (v.status.clone(), v.team_id.as_str()),
        (Status::NoSession, "TA")
    );
    let v = wait_for(&cores[1], &rx, |v| v.status != Status::Loading);
    assert!(
        matches!(v.status, Status::Error(_)),
        "TB syncs: {:?}",
        v.status
    );
    // A team without a secret can still be signed out of, which drops its index entry.
    cores[0].send(Command::SignOut);
    wait_for(&cores[0], &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert_eq!(*sessions.deleted.lock().unwrap(), ["TA"]);
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sign_out_deletes_session_and_cache_file() {
    let dir = temp_dir("sign-out");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    let cache = dir.join("cache-TA.sqlite");
    let sidecars = [
        dir.join("cache-TA.sqlite-wal"),
        dir.join("cache-TA.sqlite-shm"),
    ];
    for s in &sidecars {
        std::fs::write(s, b"").unwrap();
    }
    cache_with(&dir, "TB", "CB1", "beta-room");
    let sessions = FakeSessions::new(&["TA", "TB"], &["TA", "TB"]);
    let (cores, rx) = launch_all(&dir, sessions.clone());
    wait_for(&cores[0], &rx, |v| v.status == Status::Offline);
    cores[0].send(Command::SignOut);
    let v = wait_for(&cores[0], &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert!(!v.connecting_banner);
    assert!(!cache.exists(), "cache file deleted");
    for s in &sidecars {
        assert!(!s.exists(), "{} deleted", s.display());
    }
    assert_eq!(*sessions.deleted.lock().unwrap(), ["TA"]);
    assert_eq!(
        slack_auth::SessionStore::team_ids(&sessions).unwrap(),
        ["TB"]
    );
    assert!(dir.join("cache-TB.sqlite").exists(), "other workspace kept");
    // Later commands do nothing: the status stays.
    cores[0].send(Command::Refresh);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(cores[0].view().status, Status::SignedOut { by_user: true });
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sign_out_deletes_team_media_only() {
    let dir = temp_dir("sign-out-media");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    cache_with(&dir, "TB", "CB1", "beta-room");
    let (media_a, media_b) = (dir.join("media").join("TA"), dir.join("media").join("TB"));
    for m in [&media_a, &media_b] {
        std::fs::create_dir_all(m).unwrap();
        std::fs::write(m.join("0a1b"), b"img").unwrap();
    }
    let sessions = FakeSessions::new(&["TA", "TB"], &["TA", "TB"]);
    let (cores, rx) = launch_all(&dir, sessions.clone());
    wait_for(&cores[0], &rx, |v| v.status == Status::Offline);
    cores[0].send(Command::SignOut);
    wait_for(&cores[0], &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert!(!media_a.exists(), "signed-out team's media deleted");
    assert!(
        media_b.join("0a1b").exists(),
        "other workspace's media kept"
    );
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A local server: `/done.mp4` answers in full, `/slow.mp4` sends half, reports on the returned
/// receiver and sends the rest once told to. Anything else is a 404. Returns its base URL.
fn clip_server() -> (url::Url, Receiver<()>, std::sync::mpsc::Sender<()>) {
    use std::io::{BufRead, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let ((half, halfway), (finish, finishing)) = (channel(), channel());
    let finishing = Arc::new(Mutex::new(finishing));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, half, finishing) = (stream.unwrap(), half.clone(), finishing.clone());
            std::thread::spawn(move || {
                let reader = std::io::BufReader::new(stream.try_clone().unwrap());
                let head: Vec<String> = reader
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|l| !l.is_empty())
                    .collect();
                let path = head.first().and_then(|l| l.split(' ').nth(1));
                let ok = "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: 8\r\nConnection: close\r\n\r\n";
                let _ = match path {
                    Some("/done.mp4") => write!(stream, "{ok}abcdefgh"),
                    Some("/slow.mp4") => {
                        write!(stream, "{ok}abcd").unwrap();
                        half.send(()).unwrap();
                        let _ = finishing.lock().unwrap().recv();
                        write!(stream, "efgh")
                    }
                    _ => write!(
                        stream,
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    ),
                };
            });
        }
    });
    (base.parse().unwrap(), halfway, finish)
}

#[test]
fn sign_out_removes_clips_and_writes_none_after() {
    let dir = temp_dir("sign-out-clips");
    cache_with(&dir, "TA", "CA1", "alpha-room");
    let (base, halfway, finish) = clip_server();
    let mut m = cached_msg("CA1", "1.000100", "clips");
    m.files = ["done", "slow"]
        .map(|name| slack_store::FileRecord {
            id: name.into(),
            mimetype: Some("video/mp4".into()),
            url_private: Some(format!("{base}{name}.mp4")),
            ..Default::default()
        })
        .into();
    Store::open(&dir.join("cache-TA.sqlite"))
        .unwrap()
        .put_messages("CA1", &[m])
        .unwrap();
    let sessions = FakeSessions::new(&["TA"], &["TA"]);
    let mut secrets = sessions.secrets.lock().unwrap();
    secrets.get_mut("TA").unwrap().team_url = base;
    drop(secrets);
    let (cores, rx) = launch_all(&dir, sessions);
    let load = |id: &str| {
        cores[0].send(Command::LoadClip(ClipKey {
            channel: "CA1".into(),
            ts: "1.000100".into(),
            file_id: id.into(),
        }));
    };
    let ready = |v: &ViewState| match v.clip_load.as_ref()?.state.clone() {
        ClipLoadState::Ready(path) => Some(path),
        _ => None,
    };
    load("done");
    let path = ready(&wait_for(&cores[0], &rx, |v| ready(v).is_some())).unwrap();
    let media = dir.join("media").join("TA");
    assert_eq!(path.parent(), Some(media.as_path()));
    assert_eq!(std::fs::read(&path).unwrap(), b"abcdefgh");
    load("slow");
    halfway.recv().unwrap();
    cores[0].send(Command::SignOut);
    // The core is gone after this one.
    load("done");
    let v = wait_for(&cores[0], &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert_eq!(v.clip_load, None);
    let left = || std::fs::read_dir(dir.join("media")).unwrap().count();
    assert_eq!(left(), 0, "the folder is gone");
    let _ = finish.send(());
    // The channel ends with the core thread: nothing can write any more.
    let core = cores.into_iter().next().unwrap();
    drop(core);
    while rx.recv().is_ok() {}
    assert_eq!(left(), 0, "and stays gone");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a crash left of a signed-out team's folder goes at the next launch.
#[test]
fn half_deleted_media_removed_at_launch() {
    let dir = temp_dir("gone-media");
    let media = dir.join("media");
    for team in ["TA", "TB.gone"] {
        std::fs::create_dir_all(media.join(team)).unwrap();
        std::fs::write(media.join(team).join("0a1b"), b"x").unwrap();
    }
    let (cores, _rx) = launch_all(&dir, FakeSessions::new(&["TA"], &[]));
    assert!(!media.join("TB.gone").exists());
    assert!(media.join("TA").join("0a1b").exists());
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Earlier builds kept every team's media flat in `<data dir>/media/`: those files go once at
/// launch, the team folders stay.
#[test]
fn legacy_flat_media_removed_at_launch() {
    let dir = temp_dir("legacy-media");
    let media = dir.join("media");
    std::fs::create_dir_all(media.join("TA")).unwrap();
    std::fs::write(media.join("0a1b"), b"old").unwrap();
    std::fs::write(media.join("0a1c.part"), b"old").unwrap();
    std::fs::write(media.join("TA").join("0a1d"), b"new").unwrap();
    let sessions = FakeSessions::new(&["TA"], &[]);
    let (cores, _rx) = launch_all(&dir, sessions);
    assert!(!media.join("0a1b").exists(), "flat file deleted");
    assert!(!media.join("0a1c.part").exists(), "flat part file deleted");
    assert!(media.join("TA").join("0a1d").exists(), "team folder kept");
    drop(cores);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A sync still in flight at sign-out finishes later: its publish keeps the signed-out status.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn late_task_after_sign_out_does_not_republish() {
    let gate = Arc::new(Semaphore::new(0));
    let mut f = fake(AuthResult::Ok);
    f.auth_gate = Some(gate.clone());
    let publishes = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let counted = publishes.clone();
    let core = Core::start_in_runtime(
        cached_store(),
        f,
        chrono_tz::UTC,
        MediaOptions::default(),
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
            let _ = tx.lock().unwrap().send(());
        },
    );
    core.send(Command::SignOut);
    wait_for(&core, &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    let before = publishes.load(Ordering::SeqCst);
    // The held sync goes on to boot and publishes.
    gate.add_permits(1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while publishes.load(Ordering::SeqCst) == before {
        assert!(Instant::now() < deadline, "the late sync never published");
        let _ = rx.recv_timeout(Duration::from_millis(50));
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(core.view().status, Status::SignedOut { by_user: true });
}

#[test]
fn sign_out_in_demo_touches_nothing_on_disk() {
    let dir = temp_dir("demo-sign-out");
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let core = Core::start(
        dir.clone(),
        Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        },
        chrono_tz::UTC,
        None,
        move || {
            let _ = tx.lock().unwrap().send(());
        },
    );
    core.send(Command::SignOut);
    let v = wait_for(&core, &rx, |v| {
        v.status == Status::SignedOut { by_user: true }
    });
    assert!(!v.sections.is_empty(), "memory only: the demo data stays");
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert!(files.is_empty(), "{files:?}");
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// After a restart only the people the sidebar needs are loaded. A full name of anyone else in
/// the cache must still search on Enter, not complete to a longer name that starts with it.
#[test]
fn a_name_only_the_cache_holds_searches_on_enter() {
    let dir = temp_dir("cached-name");
    let cache = Store::open(&dir.join("cache-T1.sqlite")).unwrap();
    let user = |id: &str, name: &str| slack_store::UserRecord {
        id: id.into(),
        name: name.to_lowercase(),
        real_name: name.into(),
        display_name: name.into(),
        ..Default::default()
    };
    cache
        .put_users(&[user("U1", "Bobby"), user("U2", "Bob")])
        .unwrap();
    cache
        .put_conversations(&[ConversationRecord {
            id: "D1".into(),
            name: String::new(),
            kind: ConversationKind::Im,
            is_private: true,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: Some("U1".into()),
            mpim_members: vec![],
            last_read: None,
        }])
        .unwrap();
    drop(cache);

    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![Ok(vec![])]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let (core, rx) = launch(&dir, sessions);
    let v = wait_for(&core, &rx, |v| !v.jump_items().is_empty());
    let text = "from:@Bob";
    let menu = v.search_menu(text, text.len(), MenuOpen::Shortcut);
    let selected = menu.rows().nth(menu.selected).expect("a row");
    assert_eq!(selected.action, MenuAction::Search(text.into()));
    drop(core);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A recording sent without a session answers: while the core waits for one, with the sign-out
/// it ends on, and after that.
#[test]
fn a_recording_sent_without_a_session_reports_failed() {
    let dir = temp_dir("no-session-recording");
    let sessions = || ScriptedSessions {
        teams: vec![],
        loads: Mutex::new(vec![Ok(vec![])]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let send = |core: &Core, id: &str| {
        core.send(Command::SendRecording {
            id: id.into(),
            key: "C1".into(),
            path: dir.join("voice.m4a"),
            doc: Doc::from_mrkdwn("keep me"),
            broadcast: false,
        })
    };
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    let wake = move || {
        let _ = tx.lock().unwrap().send(());
    };
    let (data, team) = (dir.clone(), "T1".to_string());
    let waits = Core::launch_team(data, team, sessions(), chrono_tz::UTC, None, wake);
    wait_for(&waits, &rx, |v| v.status == Status::NoSession);
    send(&waits, "one");
    wait_for(&waits, &rx, |v| v.recordings_sent.len() == 1);
    waits.send(Command::SignOut);
    send(&waits, "two");
    let signed_out = Status::SignedOut { by_user: true };
    wait_for(&waits, &rx, |v| {
        v.recordings_sent.len() == 2 && v.status == signed_out
    });
    // Without any team the core has ended.
    let (ended, ended_rx) = launch(&dir, sessions());
    wait_for(&ended, &ended_rx, |v| v.status == Status::NoSession);
    send(&ended, "three");
    wait_for(&ended, &ended_rx, |v| v.recordings_sent.len() == 1);
    for core in [&waits, &ended] {
        for o in core.view().recordings_sent.iter() {
            assert!(o.result.is_err());
            assert_eq!(o.text, Some(Doc::from_mrkdwn("keep me")));
        }
    }
    drop((waits, ended));
    let _ = std::fs::remove_dir_all(&dir);
}
