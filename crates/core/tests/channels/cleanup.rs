//! "Clean up your channel list": what a confirm sends.

use super::*;

fn with(extra: &[&'static str]) -> Shared {
    Shared {
        extra: extra.to_vec(),
        ..Shared::default()
    }
}

fn leave(team: &str, channels: &[&str]) -> Command {
    Command::Cleanup(CleanupCommand::Apply {
        team: team.into(),
        action: CleanupAction::Leave,
        channels: channels.iter().map(|c| (*c).into()).collect(),
    })
}

fn left(r: &Run) -> Vec<String> {
    r.s.leaves.lock().unwrap().clone()
}

#[tokio::test(start_paused = true)]
async fn leaves_in_turn_and_names_what_slack_refused() {
    let r = start_with(Shared {
        refused_leave: Some("C3"),
        limited_leaves: 1.into(),
        ..with(&["C3", "C4"])
    })
    .await;
    r.send(Command::Cleanup(CleanupCommand::Open));
    let v = r.until(|v| v.cleanup.is_some()).await;
    assert_eq!(v.cleanup.as_ref().unwrap().team, "T1");
    // Neither opening nor another workspace's confirm sends anything.
    r.send(leave("T9", &["C2"]));
    r.settle().await;
    assert_eq!(left(&r), [""; 0]);

    r.send(leave("T1", &["C2", "C3", "C4"]));
    let v = r.until(|v| v.toast.is_some() && !v.cleanup_running).await;
    // The rate limited one is sent again, and is no failure.
    assert_eq!(left(&r), ["C2", "C2", "C3", "C4"]);
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't leave #c3. Try again."
    );
    assert!(rows(&v).contains(&"C3".to_string()));
    assert!(!rows(&v).contains(&"C4".to_string()));
}

#[tokio::test(start_paused = true)]
async fn a_stop_leaves_the_rest_alone() {
    let r = start_with(with(&["C3"])).await;
    r.send(leave("T1", &["C2", "C3"]));
    r.until(|v| !rows(v).contains(&"C2".to_string())).await;
    r.settle().await;
    r.send(Command::Cleanup(CleanupCommand::Stop));
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(left(&r), ["C2"]);
    assert!(rows(&r.core.view()).contains(&"C3".to_string()));
}
