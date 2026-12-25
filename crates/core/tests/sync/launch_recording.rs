//! A recording sent to a core that has no session.

use crate::launch::launch;
use crate::sync_support::*;
use slack_core::*;
use std::sync::mpsc::channel;
use std::sync::{Arc, Barrier, Mutex};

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
    let waits = Core::launch_team(
        data,
        team,
        sessions(),
        chrono_tz::UTC,
        None,
        Default::default(),
        wake,
    );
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

/// Answers given on several threads at once, as at a quit: the last view holds every one.
#[test]
fn answers_published_at_once_are_all_in_the_last_view() {
    const SENDERS: usize = 4;
    let dir = temp_dir("racing-recordings");
    let (core, rx) = launch(
        &dir,
        ScriptedSessions {
            teams: vec![],
            loads: Mutex::new(vec![Ok(vec![])]),
            gate: None,
            calls: Arc::default(),
            deleted: Arc::default(),
        },
    );
    wait_for(&core, &rx, |v| v.status == Status::NoSession);
    // The thread ends right after: from here every send is answered on the caller's thread.
    let send = |id: String| {
        core.send(Command::SendRecording {
            id,
            key: "C1".into(),
            path: dir.join("voice.m4a"),
            doc: Doc::from_mrkdwn("keep me"),
            broadcast: false,
        })
    };
    send("first".into());
    wait_for(&core, &rx, |v| v.recordings_sent.len() == 1);
    for round in 0..300 {
        let seen = core.view().recordings_sent.iter().map(|o| o.seq).max();
        core.recordings_seen(seen.expect("an answer"));
        let start = Barrier::new(SENDERS);
        std::thread::scope(|s| {
            for i in 0..SENDERS {
                let (start, send) = (&start, &send);
                s.spawn(move || {
                    start.wait();
                    send(format!("{round}-{i}"));
                });
            }
        });
        assert_eq!(core.view().recordings_sent.len(), SENDERS, "round {round}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
