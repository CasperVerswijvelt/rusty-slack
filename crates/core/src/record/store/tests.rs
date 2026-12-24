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

/// A recording of `team` whose media file holds `data`, of a run that is over.
fn make(store: &RecordingStore, team: &str, data: &[u8]) -> Entry {
    let id = new_id();
    let e = RecordingStore::new(store.dir.clone())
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
    let missing = dir
        .store()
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
    let e = dir
        .store()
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
            "composer",
            "duration",
            "file",
            "finished",
            "kind",
            "levels",
            "send_started",
            "team"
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
#[test]
fn what_another_running_copy_records_is_left_alone() {
    let dir = Dir::new();
    let (store, other) = (dir.store(), dir.store());
    let start = |by: &RecordingStore, data: &[u8]| {
        let file = format!("{}.m4a", new_id());
        let e = by.create(&target("T1"), RecordKind::Voice, &file).unwrap();
        fs::write(&e.path, data).unwrap();
        e
    };
    let empty = start(&other, b"");
    assert_eq!(store.restore(), Restored::default());
    // Signed out of here, still being recorded there.
    store.delete_team("T1").unwrap();
    assert!(empty.path.exists() && sidecar(&store, &empty.id).exists());
    other.finish(&empty.id, 1.0, &[]).unwrap();
    let half = start(&other, b"half");
    assert_eq!(store.restore().entries, []);
    assert!(half.path.exists());
    // It dies: nothing hides its recording, whatever runs under its number now.
    drop(other);
    assert_eq!(store.restore().entries, [half]);
    store.delete_team("T1").unwrap();
    assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 0);
}

/// The device of a cancelled recording may close its file when nobody is left to delete it.
#[test]
fn restore_removes_our_files_that_have_no_sidecar() {
    let dir = Dir::new();
    let (store, other) = (dir.store(), dir.store());
    let orphan = |ext: &str| {
        let path = store.dir.join(format!("{}.{ext}", new_id()));
        fs::create_dir_all(&store.dir).unwrap();
        fs::write(&path, b"late").unwrap();
        path
    };
    let ours = ["mov", "m4a", "wav"].map(orphan);
    let foreign = [
        "holiday.mov",
        "2024-01-02.mov",
        "1234567890123-1-x00001.mov",
    ]
    .map(|name| {
        fs::write(store.dir.join(name), b"theirs").unwrap();
        store.dir.join(name)
    });
    let text = orphan("txt");
    // Being recorded, whatever became of its sidecar.
    let file = format!("{}.mov", new_id());
    let running = other.create(&target("T1"), RecordKind::Video, &file);
    let running = running.unwrap();
    fs::write(&running.path, b"half").unwrap();
    fs::remove_file(sidecar(&store, &running.id)).unwrap();
    let kept = make(&store, "T1", b"sound");

    let restored = store.restore();
    assert_eq!((restored.entries, restored.unread), (vec![kept], false));
    assert!(ours.iter().all(|p| !p.exists()));
    assert!(foreign.iter().chain([&text]).all(|p| p.exists()));
    assert!(running.path.exists());
}

/// A sidecar that is there but cannot be looked at is not a missing one.
#[cfg(unix)]
#[test]
fn restore_keeps_a_file_whose_sidecar_cannot_be_read() {
    use std::os::unix::fs::symlink;
    let dir = Dir::new();
    let store = dir.store();
    let e = make(&store, "T1", b"sound");
    // A link to nowhere: reading it says "not found", the entry is there.
    fs::remove_file(sidecar(&store, &e.id)).unwrap();
    symlink("/nowhere/at/all", sidecar(&store, &e.id)).unwrap();
    let restored = store.restore();
    assert_eq!((restored.entries, restored.unread), (vec![], true));
    assert!(e.path.exists());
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

#[test]
fn an_old_sidecar_loads_as_never_sent() {
    let dir = Dir::new();
    let store = dir.store();
    let e = make(&store, "T1", b"sound");
    let old = format!(
        r#"{{"team":"T1","composer":"C1","kind":"Voice","file":"{}.m4a","duration":2.0,"levels":[1],"finished":true}}"#,
        e.id
    );
    fs::write(sidecar(&store, &e.id), old).unwrap();
    let restored = store.restore().entries;
    assert_eq!(restored.len(), 1);
    assert!(!restored[0].send_started);
}

#[test]
fn the_send_flag_round_trips() {
    let dir = Dir::new();
    let store = dir.store();
    let e = make(&store, "T1", b"sound");
    assert!(!e.send_started);
    store.set_send_started(&e.id, true).unwrap();
    // A later finish keeps it.
    store.finish(&e.id, 3.0, &[4]).unwrap();
    assert!(dir.store().restore().entries[0].send_started);
    store.set_send_started(&e.id, false).unwrap();
    assert!(!store.entry(&e.id).unwrap().send_started);
    // Nothing is made for a recording that is gone.
    store.delete(&e.id).unwrap();
    assert!(store.set_send_started(&e.id, true).is_err());
    assert!(!sidecar(&store, &e.id).exists());
}
