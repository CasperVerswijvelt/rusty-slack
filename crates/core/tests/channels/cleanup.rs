//! "Clean up your channel list": what a confirm sends.

use super::*;

/// The mute writes the fake took.
#[derive(Default)]
pub(super) struct Mutes {
    /// "channel value", in the order sent.
    sent: Mutex<Vec<String>>,
    refused: Mutex<Option<&'static str>>,
    /// This many are rate limited first.
    limited: AtomicUsize,
}

impl Mutes {
    pub(super) fn take(
        &self,
        value: &str,
        target: &slack_api::NotifyTarget,
    ) -> slack_api::Result<()> {
        let slack_api::NotifyTarget::Channel(id) = target else {
            return Ok(());
        };
        self.sent.lock().unwrap().push(format!("{id} {value}"));
        if self.limited.load(Ordering::SeqCst) > 0 {
            self.limited.fetch_sub(1, Ordering::SeqCst);
            let retry_after = Duration::from_secs(5);
            return Err(slack_api::Error::RateLimited { retry_after });
        }
        if *self.refused.lock().unwrap() == Some(id) {
            return Err(slack("internal_error"));
        }
        Ok(())
    }

    fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }
}

fn mute(channels: &[&str]) -> Command {
    Command::Cleanup(CleanupCommand::Apply {
        team: "T1".into(),
        action: CleanupAction::Mute,
        channels: channels.iter().map(|c| (*c).into()).collect(),
    })
}

fn muted(v: &ViewState, id: &str) -> bool {
    let rows = v.sections.iter().flat_map(|s| &s.rows);
    rows.into_iter().any(|r| r.id == id && r.muted)
}

#[tokio::test(start_paused = true)]
async fn mutes_in_turn_and_puts_back_what_slack_refused() {
    let r = start_with(with(&["C3", "C4"])).await;
    *r.s.mutes.refused.lock().unwrap() = Some("C3");
    r.send(mute(&["C2", "C3", "C4"]));
    let v = r
        .until(|v| v.toast.is_some() && v.cleanup_run.is_none())
        .await;
    assert_eq!(r.s.mutes.sent(), ["C2 true", "C3 true", "C4 true"]);
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't mute #c3. Try again."
    );
    assert!(muted(&v, "C2") && muted(&v, "C4") && !muted(&v, "C3"));
}

#[tokio::test(start_paused = true)]
async fn a_rate_limit_wait_holds_up_no_change_of_yours() {
    let r = start_with(with(&["C3"])).await;
    r.s.mutes.limited.store(1, Ordering::SeqCst);
    r.send(mute(&["C2", "C3"]));
    r.settle().await;
    // Yours go at once, and the unmute is the last word: the run does not mute it again.
    for (channel, muted) in [("C3", false), ("C2", true), ("C2", false)] {
        let channel = channel.into();
        r.send(Command::SetMuted { channel, muted });
    }
    r.settle().await;
    let yours = ["C2 true", "C3 false", "C2 true", "C2 false"];
    assert_eq!(r.s.mutes.sent(), yours);
    let v = r.until(|v| v.cleanup_run.is_none()).await;
    assert_eq!(r.s.mutes.sent()[4..], ["C3 true"]);
    assert!(!muted(&v, "C2"));
}

#[tokio::test(start_paused = true)]
async fn a_stopped_run_says_how_far_it_got() {
    let r = start_with(with(&["C3"])).await;
    r.send(leave("T1", &["C2", "C3"]));
    let v = r
        .until(|v| v.cleanup_run.is_some_and(|p| p.done == 1))
        .await;
    let progress = v.cleanup_run.unwrap();
    assert_eq!(progress.line(), "Leaving channels, 1 of 2");
    r.send(Command::Cleanup(CleanupCommand::Stop));
    r.send(Command::Cleanup(CleanupCommand::Stopped(progress)));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Stopped leaving channels after 1 of 2. The rest was not changed."
    );
}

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
    let v = r
        .until(|v| v.toast.is_some() && v.cleanup_run.is_none())
        .await;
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
