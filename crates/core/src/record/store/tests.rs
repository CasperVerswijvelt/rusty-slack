use super::*;
use std::path::PathBuf;

/// A store in a temp dir of its own, removed on drop.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("slack-core-record-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn store(&self) -> RecordingStore {
        RecordingStore::new(self.0.join("recordings"))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn target(team: &str) -> RecordTarget {
    RecordTarget {
        team: team.into(),
        composer: "C1".into(),
    }
}

/// A recording of `team` whose media file holds `data`.
fn make(store: &RecordingStore, team: &str, data: &[u8]) -> Entry {
    let id = new_id();
    let e = store
        .create(&target(team), RecordKind::Voice, &format!("{id}.m4a"))
        .unwrap();
    fs::write(&e.path, data).unwrap();
    e
}

fn sidecar(store: &RecordingStore, id: &str) -> PathBuf {
    store.dir.join(format!("{id}.json"))
}

#[test]
fn a_finished_recording_is_restored() {
    let dir = Dir::new();
    let store = dir.store();
    let e = make(&store, "T1", b"sound");
    store.finish(&e.id, 7.5, &[1, 2, 3]).unwrap();
    let restored = dir.store().restore().entries;
    assert_eq!(restored.len(), 1);
    let r = &restored[0];
    assert_eq!((r.id.as_str(), &r.target), (e.id.as_str(), &target("T1")));
    assert_eq!((r.duration, r.finished), (7.5, true));
    assert_eq!(r.levels, [1, 2, 3]);
    assert_eq!(r.path, e.path);
    assert_eq!(store.entry(&e.id), Some(r.clone()));
}

#[test]
fn an_unfinished_non_empty_file_is_restored() {
    let dir = Dir::new();
    let store = dir.store();
    let first = make(&store, "T1", b"half");
    let second = make(&store, "T1", b"half");
    let restored = store.restore().entries;
    let ids: Vec<&str> = restored.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, [&first.id, &second.id], "oldest first");
    assert_eq!((restored[0].duration, restored[0].finished), (0.0, false));
}

#[test]
fn an_empty_file_and_its_sidecar_are_removed() {
    let dir = Dir::new();
    let store = dir.store();
    let empty = make(&store, "T1", b"");
    let id = new_id();
    let missing = store
        .create(&target("T1"), RecordKind::Voice, &format!("{id}.m4a"))
        .unwrap();
    assert_eq!(store.restore().entries, []);
    assert!(!empty.path.exists());
    assert!(!sidecar(&store, &empty.id).exists());
    assert!(!sidecar(&store, &missing.id).exists());
}

#[test]
fn the_sidecar_names_the_real_file() {
    let dir = Dir::new();
    let store = dir.store();
    let id = new_id();
    let e = store
        .create(&target("T1"), RecordKind::Voice, &format!("{id}.wav"))
        .unwrap();
    assert_eq!(e.id, id);
    let text = fs::read_to_string(sidecar(&store, &id)).unwrap();
    assert!(text.contains(&format!("{id}.wav")), "{text}");
    fs::write(&e.path, b"RIFF").unwrap();
    assert_eq!(
        store.restore().entries[0].path,
        store.dir.join(format!("{id}.wav"))
    );
}

#[test]
fn a_file_name_cannot_leave_the_folder() {
    let dir = Dir::new();
    let store = dir.store();
    for name in [
        "../a.m4a",
        "a/b.m4a",
        "/tmp/a.m4a",
        "a.json",
        "noext",
        ".m4a",
        "..",
        "",
    ] {
        assert!(
            store
                .create(&target("T1"), RecordKind::Voice, name)
                .is_err(),
            "{name}"
        );
    }
    // A sidecar pointing elsewhere is broken: nothing is read or removed.
    let e = make(&store, "T1", b"sound");
    let outside = dir.0.join("outside");
    fs::write(&outside, b"").unwrap();
    let text = fs::read_to_string(sidecar(&store, &e.id)).unwrap();
    let file = format!("{}.m4a", e.id);
    for name in ["../outside", outside.to_str().unwrap()] {
        fs::write(sidecar(&store, &e.id), text.replace(&file, name)).unwrap();
        assert_eq!(store.restore().entries, []);
        store.delete(&e.id).unwrap();
        assert!(outside.exists());
        fs::write(&e.path, b"sound").unwrap();
    }
}

#[test]
fn ids_are_unique() {
    let ids: std::collections::HashSet<String> = (0..1000).map(|_| new_id()).collect();
    assert_eq!(ids.len(), 1000);
}

#[test]
fn delete_removes_both_files() {
    let dir = Dir::new();
    let store = dir.store();
    let e = make(&store, "T1", b"sound");
    let kept = make(&store, "T1", b"sound");
    store.delete(&e.id).unwrap();
    assert!(!e.path.exists() && !sidecar(&store, &e.id).exists());
    assert!(kept.path.exists() && sidecar(&store, &kept.id).exists());
    store.delete(&e.id).unwrap();
}

#[test]
fn sign_out_removes_only_that_team() {
    let dir = Dir::new();
    let store = dir.store();
    let mine = make(&store, "T1", b"sound");
    let other = make(&store, "T2", b"sound");
    store.delete_team("T1").unwrap();
    assert!(!mine.path.exists() && !sidecar(&store, &mine.id).exists());
    assert!(other.path.exists() && sidecar(&store, &other.id).exists());
}

#[test]
fn a_broken_sidecar_keeps_the_media_file() {
    let dir = Dir::new();
    let store = dir.store();
    let e = make(&store, "T1", b"sound");
    fs::write(sidecar(&store, &e.id), b"{\"team\":").unwrap();
    let restored = store.restore();
    assert_eq!((restored.entries, restored.unread), (vec![], true));
    store.delete_team("T1").unwrap();
    assert!(e.path.exists() && sidecar(&store, &e.id).exists());
}

#[test]
fn the_sidecar_holds_no_url_or_token() {
    let dir = Dir::new();
    let store = dir.store();
    let e = make(&store, "T1", b"sound");
    store.finish(&e.id, 1.0, &[1]).unwrap();
    let text = fs::read_to_string(sidecar(&store, &e.id)).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "composer", "duration", "file", "finished", "kind", "levels", "team"
        ]
    );
    assert!(!text.contains("http") && !text.contains("xox"));
    // Written through a temp file that is gone afterwards.
    assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 2);
}

#[cfg(unix)]
#[test]
fn a_read_error_deletes_nothing() {
    let dir = Dir::new();
    let store = dir.store();
    // The media file's metadata fails with something else than "not found".
    let e = make(&store, "T1", b"sound");
    let text = fs::read_to_string(sidecar(&store, &e.id)).unwrap();
    let long = format!("{}.{}", e.id, "a".repeat(300));
    let text = text.replace(&format!("{}.m4a", e.id), &long);
    fs::write(sidecar(&store, &e.id), text).unwrap();
    // A sidecar that cannot be read.
    let unreadable = new_id();
    fs::create_dir(sidecar(&store, &unreadable)).unwrap();
    let media = store.dir.join(format!("{unreadable}.m4a"));
    fs::write(&media, b"").unwrap();
    let restored = store.restore();
    assert_eq!((restored.entries, restored.unread), (vec![], true));
    assert!(e.path.exists() && sidecar(&store, &e.id).exists());
    assert!(media.exists() && sidecar(&store, &unreadable).exists());
}

#[test]
fn an_unreadable_folder_is_said_and_left_alone() {
    let dir = Dir::new();
    assert_eq!(dir.store().restore(), Restored::default(), "no folder yet");
    assert!(!dir.store().has_team("T1"));
    fs::write(dir.0.join("recordings"), b"x").unwrap();
    assert!(dir.store().restore().unread);
    assert!(dir.store().has_team("T1"), "it may");
    assert!(dir.0.join("recordings").exists());
}

/// Two copies of the app can run at once, also on macOS (`open -n`).
#[cfg(unix)]
#[test]
fn what_another_running_copy_records_is_left_alone() {
    let dir = Dir::new();
    let store = dir.store();
    let start = |pid: u32, n: u32| {
        let id = format!("{:013}-{pid}-{n:06}", 1);
        store
            .create(&target("T1"), RecordKind::Voice, &format!("{id}.m4a"))
            .unwrap()
    };
    // The process that started this one runs.
    let other = std::os::unix::process::parent_id();
    let empty = start(other, 1);
    fs::write(&empty.path, b"").unwrap();
    let half = start(other, 2);
    fs::write(&half.path, b"half").unwrap();
    let done = start(other, 3);
    fs::write(&done.path, b"sound").unwrap();
    store.finish(&done.id, 1.0, &[]).unwrap();
    // Its own from an earlier process with the same number, and one of a process that is gone.
    let own = start(std::process::id(), 4);
    let mut child = std::process::Command::new("true").spawn().unwrap();
    child.wait().unwrap();
    let dead = start(child.id(), 5);
    let found = store.restore().entries;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, done.id);
    assert!(sidecar(&store, &empty.id).exists() && empty.path.exists());
    assert!(!sidecar(&store, &own.id).exists() && !sidecar(&store, &dead.id).exists());
    // One too old to be running comes back whatever now has that number.
    let old = SystemTime::now() - MAKING * 2;
    let file = fs::File::open(sidecar(&store, &half.id)).unwrap();
    file.set_modified(old).unwrap();
    let ids: Vec<String> = (store.restore().entries.into_iter())
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, [half.id, done.id]);
}

#[test]
fn holds_and_has_team_look_at_the_disk() {
    let dir = Dir::new();
    let store = dir.store();
    let e = make(&store, "T1", b"sound");
    assert!(store.holds(&e.id) && store.has_team("T1") && !store.has_team("T2"));
    store.delete(&e.id).unwrap();
    assert!(!store.holds(&e.id) && !store.has_team("T1"));
}

#[cfg(unix)]
#[test]
fn free_bytes_reads_the_disk_before_the_folder_exists() {
    let dir = Dir::new();
    assert!(dir.store().free_bytes().is_some_and(|b| b > 0));
}
