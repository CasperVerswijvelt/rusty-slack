//! Several workspaces in one `State`: the demo starts both, the first is active, and each keeps
//! its own images.

use rusty_slack::ui::State;
use slack_core::MediaKey;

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
