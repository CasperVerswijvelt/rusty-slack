//! The barrier of the tests, `Core::settle_for_test`: what it waits for, and what it does not.

use crate::launch::launch;
use crate::sync_support::*;
use slack_core::*;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(20);
const CHANNEL: &str = "CDEMOGEN";

fn demo() -> Core {
    let source = Source::Demo {
        live: false,
        workspace: DemoWorkspace::Main,
    };
    let core = Core::start(
        "".into(),
        source,
        chrono_tz::UTC,
        None,
        Prefs::default(),
        || {},
    );
    core.settle_for_test(LIMIT);
    assert_ne!(core.view().selected.as_deref(), Some(CHANNEL));
    core
}

fn open(core: &Core) {
    core.send(Command::OpenChannel(CHANNEL.into()));
}

#[test]
fn an_earlier_command_has_its_view_published() {
    let core = demo();
    open(&core);
    core.settle_for_test(LIMIT);
    let v = core.view();
    assert_eq!(v.selected.as_deref(), Some(CHANNEL));
    assert!(!v.messages.is_empty() && !v.bookmarks.is_empty());
}

/// A held call waits on purpose. Released, its answer is in at the next barrier.
#[test]
fn a_held_call_does_not_block_it() {
    let core = demo();
    set_demo_hold(true);
    open(&core);
    core.settle_for_test(LIMIT);
    let v = core.view();
    assert_eq!(v.selected.as_deref(), Some(CHANNEL));
    assert!(v.bookmarks.is_empty());
    set_demo_hold(false);
    core.settle_for_test(LIMIT);
    assert!(!core.view().bookmarks.is_empty());
}

#[test]
fn held_commands_do_not_block_it_and_run_in_order() {
    let core = demo();
    set_command_hold(true);
    open(&core);
    core.send(Command::OpenChannel("CDEMOANN".into()));
    core.settle_for_test(LIMIT);
    assert_ne!(core.view().selected.as_deref(), Some(CHANNEL));
    set_command_hold(false);
    core.settle_for_test(LIMIT);
    assert_eq!(core.view().selected.as_deref(), Some("CDEMOANN"));
}

#[test]
fn a_file_is_read_and_uploaded() {
    let (_tmp, dir) = scratch();
    let file = dir.join("notes.txt");
    std::fs::write(&file, "x".repeat(1 << 20)).unwrap();
    let core = demo();
    core.send(Command::AttachFiles {
        key: CHANNEL.into(),
        paths: vec![file],
    });
    core.settle_for_test(LIMIT);
    let v = core.view();
    let row = &v.pending_files[CHANNEL].files[0];
    assert_eq!((row.progress, &row.failed), (None, &None));
}

#[test]
fn no_session_and_signed_out_return_at_once() {
    let (_tmp, dir) = scratch();
    let sessions = ScriptedSessions {
        teams: vec!["T1".into()],
        loads: Mutex::new(vec![Ok(vec![])]),
        gate: None,
        calls: Arc::default(),
        deleted: Arc::default(),
    };
    let (core, _rx) = launch(&dir, sessions);
    core.settle_for_test(LIMIT);
    assert_eq!(core.view().status, Status::NoSession);
    core.settle_for_test(LIMIT);

    let core = demo();
    core.send(Command::SignOut);
    core.settle_for_test(LIMIT);
    assert_eq!(core.view().status, Status::SignedOut { by_user: true });
    core.settle_for_test(LIMIT);
}
