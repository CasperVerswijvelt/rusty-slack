//! A session that ended stays ended, and what a wake reads again.

use crate::realtime_support::*;

const ENDED: Status = Status::SignedOut { by_user: false };

fn asked(calls: &Mutex<Vec<String>>, what: &str) -> usize {
    calls.lock().unwrap().iter().filter(|c| *c == what).count()
}

/// Neither a call that fails after it nor a sync that began before it hides the way back in.
#[tokio::test(start_paused = true)]
async fn an_ended_session_stays_ended() {
    let (f, gw) = fake();
    let (calls, boot, limits) = (
        f.calls.clone(),
        f.boot_gate.clone(),
        f.history_limits.clone(),
    );
    let r = start(f, gw).await;
    r.open("C1", 2).await;
    calls.lock().unwrap().clear();
    hold(&boot);
    r.send(Command::Refresh);
    while asked(&calls, "boot") == 0 {
        r.settle().await;
    }
    r.gateway(GatewayEvent::AuthFailed);
    r.until(|v| v.status == ENDED).await;

    limits.lock().unwrap().push(Duration::from_secs(1));
    r.send(Command::OpenChannel("C2".into()));
    while asked(&calls, "history C2") == 0 {
        r.settle().await;
    }
    r.settle().await;
    assert_eq!(r.core.view().status, ENDED, "after a later error");

    release(&boot);
    r.settle().await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(
        r.core.view().status,
        ENDED,
        "after the sync that was on its way"
    );
}

/// More than ten minutes away may have changed the conversation list, ten did not.
#[tokio::test(start_paused = true)]
async fn a_wake_reads_the_list_again_only_after_a_long_sleep() {
    for (quiet, boots) in [(600, 0), (3600, 1)] {
        let (f, gw) = fake();
        let calls = f.calls.clone();
        let r = start(f, gw).await;
        r.open("C1", 2).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        calls.lock().unwrap().clear();
        let quiet = Duration::from_secs(quiet);
        r.gateway(GatewayEvent::Woke);
        r.gateway(GatewayEvent::Disconnected {
            retry_in: Duration::ZERO,
        });
        r.gateway(GatewayEvent::Away { quiet });
        r.gateway(GatewayEvent::Connected);
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(asked(&calls, "boot"), boots, "{quiet:?}");
        assert_eq!(asked(&calls, "counts"), 1, "{quiet:?}");
        assert_eq!(asked(&calls, "history C1"), 1, "{quiet:?}");
        // The next short drop is not a long one.
        reconnect(&r).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(asked(&calls, "boot"), boots, "{quiet:?}, then a drop");
    }
}
