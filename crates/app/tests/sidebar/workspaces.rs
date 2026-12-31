//! Several workspaces in one `State`: the demo starts both, the first is active, and each keeps
//! its own images.

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::notify::RecordingNotifier;
use rusty_slack::ui::{self, State};
use slack_auth::{SessionStore, StoredSession};
use slack_core::{Command, Core, Doc, MediaKey, Prefs, Status};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::support;

fn demo() -> State {
    let mut s = State::demo(None, false, chrono_tz::Tz::UTC, None);
    s.record_commands();
    s
}

#[test]
fn demo_starts_two_workspaces_first_active() {
    let s = demo();
    let (teams, active) = s.workspace_teams();
    assert_eq!(teams, ["TDEMO", "TDEMO2"]);
    assert_eq!(active, 0);
    assert_eq!(s.view_state().team_id, "TDEMO");
}

#[test]
fn image_cache_keys_by_team() {
    let s = demo();
    // The same key asked in both workspaces goes to each team's own core: a cache keyed by the
    // media key alone would treat the second ask as already pending.
    let key = MediaKey("demo:avatar-0".into());
    assert_eq!(s.image_size_in("TDEMO", &key), None);
    assert_eq!(s.image_size_in("TDEMO2", &key), None);
    assert_eq!(s.media_requests(), [key.clone(), key.clone()]);
    // Asking again while pending sends nothing more, per team.
    assert_eq!(s.image_size_in("TDEMO", &key), None);
    assert_eq!(s.image_size_in("TDEMO2", &key), None);
    assert_eq!(s.media_requests().len(), 2);
}

/// A session store in memory: `teams` are listed, only `with_secret` have a secret.
#[derive(Clone)]
struct FakeSessions {
    teams: Vec<&'static str>,
    with_secret: Vec<&'static str>,
}

impl SessionStore for FakeSessions {
    fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(self.teams.iter().map(|t| t.to_string()).collect())
    }
    fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
        Ok(Vec::new())
    }
    fn load(&self, team: &str) -> slack_auth::Result<Option<StoredSession>> {
        Ok(self.with_secret.contains(&team).then(|| StoredSession {
            team_id: team.into(),
            team_name: format!("Team {team}"),
            // Nothing listens there: the sync fails, it never reaches a network.
            team_url: "http://127.0.0.1:1/".parse().unwrap(),
            token: secrecy::SecretString::from("t"),
            d_cookie: secrecy::SecretString::from("d"),
        }))
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
}

fn launch(dir: &Path, sessions: FakeSessions) -> State {
    State::launch(None, dir.to_path_buf(), sessions, chrono_tz::Tz::UTC, false)
}

#[test]
fn no_session_workspace_dropped_keeps_active() {
    let (_tmp, dir) = support::scratch();
    let sessions = FakeSessions {
        teams: vec!["TA", "TB"],
        with_secret: vec!["TB"],
    };
    let mut s = launch(&dir, sessions.clone());
    s.record_commands();
    assert_eq!(s.workspace_teams().0, ["TA", "TB"]);
    support::wait_state(&mut s, "TA dropped", |s| s.workspace_teams().0 == ["TB"]);
    assert_eq!(s.workspace_teams().1, 0);
    assert_eq!(s.view_state().team_id, "TB");
    // The workspace that took over the window is told it is shown.
    assert_eq!(s.focus_sent().last(), Some(&("TB".to_string(), true)));

    // Dropping one before the active workspace keeps the same one active.
    std::fs::write(dir.join("settings.json"), r#"{"active_team":"TB"}"#).unwrap();
    let mut s = launch(&dir, sessions);
    assert_eq!(s.workspace_teams().1, 1);
    support::wait_state(&mut s, "TA dropped", |s| s.workspace_teams().0 == ["TB"]);
    assert_eq!(s.workspace_teams().1, 0);
    assert_eq!(s.view_state().team_id, "TB");
}

#[test]
fn active_team_setting_picks_that_workspace() {
    let (_tmp, dir) = support::scratch();
    let sessions = FakeSessions {
        teams: vec!["TA", "TB", "TC"],
        with_secret: vec!["TA", "TB", "TC"],
    };
    let s = launch(&dir, sessions.clone());
    assert_eq!(s.workspace_teams().1, 0, "no setting: the first");
    std::fs::write(dir.join("settings.json"), r#"{"active_team":"TB"}"#).unwrap();
    let s = launch(&dir, sessions.clone());
    assert_eq!(
        s.workspace_teams(),
        (vec!["TA".into(), "TB".into(), "TC".into()], 1)
    );
    std::fs::write(dir.join("settings.json"), r#"{"active_team":"TZ"}"#).unwrap();
    let s = launch(&dir, sessions);
    assert_eq!(s.workspace_teams().1, 0, "unknown team: the first");
}

#[test]
fn click_for_unknown_team_does_nothing() {
    let mut s = demo();
    s.notification_clicked_in("TGONE", "C1", None);
    assert_eq!(s.workspace_teams().1, 0);
    assert!(s.sent_commands().is_empty());
}

#[test]
fn notification_click_switches_workspace() {
    let mut s = demo();
    assert_eq!(s.workspace_teams().1, 0);
    s.notification_clicked_in("TDEMO2", "CNWLGEN", Some("1700000000.000100"));
    assert_eq!(s.workspace_teams().1, 1);
    let sent = s.sent_commands();
    assert!(sent.contains(&Command::OpenChannel("CNWLGEN".into())));
    assert!(
        matches!(sent.last(), Some(Command::OpenThread { channel, .. }) if channel == "CNWLGEN")
    );
}

#[test]
fn a_notification_click_to_another_workspace_stops_a_people_lookup() {
    let mut rt = Runtime::new(demo(), ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.click("CDEMOENG");
    support::wait(&mut rt, "#engineering", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    rt.click("header-name");
    support::wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    support::settle(&mut rt);
    rt.click("details-tab-members");
    support::settle(&mut rt);
    rt.click("details-add-people");
    support::settle(&mut rt);
    rt.state.record_commands();
    // The answer is only taken up on a refresh, so the lookup is still under way.
    rt.paste("ken@example.com; grace");
    rt.frame(1.0 / 60.0);
    assert!(
        (rt.state.sent_commands().iter()).any(|c| matches!(c, Command::AddPeopleMany(_))),
        "the list is being looked up"
    );
    rt.state.notification_clicked_in("TDEMO2", "CNWLGEN", None);
    let stop = Command::AddPeopleSearch {
        conversation: String::new(),
        query: String::new(),
        picked: Vec::new(),
    };
    assert!(rt.state.sent_commands().contains(&stop));
}

#[test]
fn hidden_workspace_selected_conversation_still_notifies() {
    let notes = RecordingNotifier::default();
    let mut s = demo();
    s.set_notifier(Arc::new(notes.clone()));
    // The second workspace is hidden and has a DM open; the window is focused.
    s.open_channel_in("TDEMO2", "DNWL1");
    // One tick at a time: a slow core would only queue them up against a time limit.
    for _ in 0..200 {
        if notes.posted().iter().any(|n| n.channel == "DNWL1") {
            break;
        }
        s.demo_tick_in("TDEMO2");
        s.settle_cores(support::scaled(Duration::from_secs(10)));
        s.refresh();
    }
    let n = notes
        .posted()
        .into_iter()
        .find(|n| n.channel == "DNWL1")
        .expect("no notification for the open DM");
    assert!(
        n.subtitle.is_some(),
        "two workspaces: the notification names its workspace"
    );
}

#[test]
fn hidden_workspace_never_marks_read() {
    let mut rt = Runtime::new(demo(), ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let viewed = |s: &State| {
        let reads = s.sent_reads().iter();
        reads
            .filter(|c| matches!(c, Command::ViewedLatest { .. }))
            .count()
    };
    let channel = rt.state.view_state().selected.clone().unwrap();
    assert_eq!(viewed(&rt.state), 1, "the list at its bottom is read");

    rt.state.notification_clicked_in("TDEMO2", "CNWLGEN", None);
    assert_eq!(rt.state.workspace_teams().1, 1);
    assert!(
        rt.state
            .sent_reads()
            .contains(&Command::ScrolledAway { channel }),
        "the old workspace reports its list scrolled away"
    );
    // New messages in the hidden workspace's open conversation are not seen.
    let before = rt.state.view_state().team_id.clone();
    assert_eq!(before, "TDEMO2");
    for _ in 0..8 {
        rt.state.demo_tick_in("TDEMO");
        std::thread::sleep(Duration::from_millis(20));
        rt.state.refresh();
    }
    assert_eq!(
        viewed(&rt.state),
        1,
        "a hidden workspace marks nothing read"
    );
}

#[test]
fn add_session_appends_activates_and_replaces_the_same_team() {
    let (_tmp, dir) = support::scratch();
    let sessions = FakeSessions {
        teams: vec!["TA"],
        with_secret: vec!["TA", "TB"],
    };
    let mut s = launch(&dir, sessions.clone());
    s.add_session("TB", dir.clone(), sessions.clone(), chrono_tz::Tz::UTC);
    assert_eq!(s.workspace_teams(), (vec!["TA".into(), "TB".into()], 1));
    // The same team again replaces its workspace in place and takes over.
    s.add_session("TA", dir.clone(), sessions, chrono_tz::Tz::UTC);
    assert_eq!(s.workspace_teams(), (vec!["TA".into(), "TB".into()], 0));
}

#[test]
fn a_workspace_added_under_the_search_menu_closes_it() {
    let (_tmp, dir) = support::scratch();
    let sessions = FakeSessions {
        teams: vec!["TA"],
        with_secret: vec!["TA", "TB"],
    };
    // A new workspace, and the active one replaced by signing in again.
    for team in ["TB", "TDEMO"] {
        let sessions = FakeSessions {
            with_secret: vec!["TA", "TB", "TDEMO"],
            ..sessions.clone()
        };
        let mut rt = support::launch(demo(), true);
        support::press(&mut rt, Key::Command('k'), Mods::CMD);
        support::type_text(&mut rt, "engi");
        assert!(support::has_key(&rt, "search-menu"));
        rt.state
            .add_session(team, dir.clone(), sessions, chrono_tz::Tz::UTC);
        rt.invalidate();
        support::settle(&mut rt);
        assert!(!support::has_key(&rt, "search-menu"), "{team}");
        assert!(!rt.state.search_focused(), "{team}");
        let focused = support::focused_key(&rt);
        assert_ne!(focused.as_deref(), Some("search-field"), "{team}");
    }
}

/// Signing in again to a workspace whose session ended: what was typed in the New message pane
/// is still there.
#[test]
fn signing_in_again_keeps_a_new_message() {
    let (_tmp, dir) = support::scratch();
    let sessions = FakeSessions {
        teams: vec!["TA"],
        with_secret: vec!["TA", "TDEMO"],
    };
    let mut rt = support::launch(demo(), true);
    support::press(&mut rt, Key::Command('n'), Mods::CMD);
    support::settle(&mut rt);
    rt.click("composer-input");
    support::type_text(&mut rt, "not lost");
    let typed = |rt: &Runtime<State>| rt.state.new_message_text().map(str::to_string);
    assert_eq!(typed(&rt).as_deref(), Some("not lost"));
    let mut ended = rt.state.view_state().clone();
    ended.status = Status::SignedOut { by_user: false };
    rt.state.publish_view(Arc::new(ended));
    support::settle(&mut rt);
    assert_eq!(typed(&rt).as_deref(), Some("not lost"));

    rt.state
        .add_session("TDEMO", dir, sessions, chrono_tz::Tz::UTC);
    rt.invalidate();
    support::settle(&mut rt);
    assert_eq!(typed(&rt).as_deref(), Some("not lost"));
}

/// Someone else signed in to the same team: the text goes once Slack says who it is.
#[test]
fn a_new_message_stays_with_its_writer() {
    let sessions = FakeSessions {
        teams: vec!["TA"],
        with_secret: vec!["TA", "TDEMO"],
    };
    for same in [true, false] {
        let (_tmp, dir) = support::scratch();
        let mut rt = support::launch(demo(), true);
        support::press(&mut rt, Key::Command('n'), Mods::CMD);
        support::settle(&mut rt);
        rt.click("composer-input");
        support::type_text(&mut rt, "mine");
        let mut view = rt.state.view_state().clone();
        assert!(view.self_id.is_some());
        rt.state
            .add_session("TDEMO", dir, sessions.clone(), chrono_tz::Tz::UTC);
        assert_eq!(rt.state.new_message_text(), Some("mine"), "not known yet");
        if !same {
            view.self_id = Some("UOTHER".into());
        }
        let view = Arc::new(view);
        rt.state.publish_view(view.clone());
        rt.invalidate();
        support::settle(&mut rt);
        assert_eq!(rt.state.new_message_text(), same.then_some("mine"));
        if same {
            continue;
        }
        // What the second person types is theirs.
        support::press(&mut rt, Key::Command('n'), Mods::CMD);
        support::settle(&mut rt);
        rt.click("composer-input");
        support::type_text(&mut rt, "theirs");
        rt.state.publish_view(view);
        support::settle(&mut rt);
        assert_eq!(rt.state.new_message_text(), Some("theirs"));
    }
}

/// The secret store is locked, as a keyring can be at login.
#[derive(Clone)]
struct Locked;

impl SessionStore for Locked {
    fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(vec!["TA".into()])
    }
    fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
        Ok(Vec::new())
    }
    fn load(&self, _: &str) -> slack_auth::Result<Option<StoredSession>> {
        Err(slack_auth::Error::Keychain("locked".into()))
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
}

#[test]
fn a_background_start_opens_when_the_session_cannot_be_read() {
    let (_tmp, dir) = support::scratch();
    let mut s = State::launch(None, dir.clone(), Locked, chrono_tz::Tz::UTC, true);
    s.start_in_background();
    support::wait_state(&mut s, "the window", |s| !s.is_window_closed());
}

/// Two teams whose secrets cannot be read: each core shows its cache and waits.
#[derive(Clone)]
struct LockedPair;

impl SessionStore for LockedPair {
    fn save(&self, _: &StoredSession) -> slack_auth::Result<()> {
        Ok(())
    }
    fn team_ids(&self) -> slack_auth::Result<Vec<String>> {
        Ok(vec!["TA".into(), "TB".into()])
    }
    fn load_all(&self) -> slack_auth::Result<Vec<StoredSession>> {
        Ok(Vec::new())
    }
    fn load(&self, _: &str) -> slack_auth::Result<Option<StoredSession>> {
        Err(slack_auth::Error::Keychain("locked".into()))
    }
    fn delete(&self, _: &str) -> slack_auth::Result<()> {
        Ok(())
    }
}

/// The saved active workspace's restored pane, in its view before the workspaces are added, is
/// on screen and says so; the other one's is not.
#[test]
fn only_the_saved_active_workspace_says_its_restored_pane_is_shown() {
    for active in ["TB", "TA"] {
        let (_tmp, dir) = support::scratch();
        let cores = || {
            let tz = chrono_tz::Tz::UTC;
            let downloads = None::<std::path::PathBuf>;
            Core::launch_all(
                dir.clone(),
                LockedPair,
                tz,
                downloads,
                Prefs::default(),
                || {},
            )
        };
        // An earlier run leaves a New message in each cache.
        for core in cores() {
            core.send(Command::KeepNewMessage {
                users: vec!["U1".into()],
                doc: Doc::from_mrkdwn("half"),
            });
            core.flush_drafts();
        }
        let cores = cores();
        let deadline = Instant::now() + Duration::from_secs(20);
        while cores.iter().any(|c| c.view().new_message_kept.is_none()) {
            assert!(Instant::now() < deadline, "timed out waiting for the panes");
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut s = State::new(None, None, chrono_tz::Tz::UTC);
        s.record_commands();
        s.add_launched(cores, Some(active));
        assert_eq!(s.new_message_text(), Some("half"));
        assert_eq!(s.pane_shown_teams(), [active]);
        // Its restored files go up now, the other one's once it is switched to.
        assert_eq!(s.opened_teams(), [active]);
        let other = if active == "TA" { "TB" } else { "TA" };
        s.notification_clicked_in(other, "C1", None);
        assert_eq!(s.opened_teams(), [active, other]);
    }
}

#[test]
fn a_background_start_opens_only_the_active_workspace() {
    let (_tmp, dir) = support::scratch();
    let mut s = State::launch(None, dir.clone(), LockedPair, chrono_tz::Tz::UTC, true);
    // Restored files wait for a window, and none was told of one.
    assert!(s.launched_no_window());
    assert_eq!(s.opened_teams(), [""; 0]);
    s.start_in_background();
    s.window_reopened();
    assert_eq!(s.opened_teams(), ["TA"]);
}
