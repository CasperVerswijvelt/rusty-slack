//! `/away`.

use super::*;

#[tokio::test(start_paused = true)]
async fn away_toggles_from_current_presence() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(&r, typed("/away"));
    let v = r.until(|v| v.self_presence == Some(Presence::Away)).await;
    assert_eq!(v.self_presence, Some(Presence::Away));
    r.settle().await;
    // Away now: the next one goes back to automatic.
    run(&r, typed("/away"));
    r.until(|v| v.self_presence == Some(Presence::Active)).await;
    r.settle().await;
    assert_eq!(calls(&r), ["presence away", "presence auto"]);
    // Slack's own report of being away counts as well.
    r.event(Event::ManualPresenceChange {
        presence: Presence::Away,
    });
    r.until(|v| v.self_presence == Some(Presence::Away)).await;
    run(&r, typed("/away"));
    r.settle().await;
    assert_eq!(calls(&r).last().unwrap(), "presence auto");
}

/// Away for being idle is not away by hand: the first `/away` sets it.
#[tokio::test(start_paused = true)]
async fn away_when_idle_sets_away_by_hand() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.event(Event::ManualPresenceChange {
        presence: Presence::Active,
    });
    r.event(Event::PresenceChange {
        users: vec![ME.into()],
        presence: Presence::Away,
    });
    r.until(|v| v.self_presence == Some(Presence::Away)).await;
    run(&r, typed("/away"));
    r.until(|v| v.self_away).await;
    r.settle().await;
    assert_eq!(calls(&r), ["presence away"]);
}

/// Unknown whether by hand: the dot decides.
#[tokio::test(start_paused = true)]
async fn away_follows_the_dot_until_slack_says() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.event(Event::PresenceChange {
        users: vec![ME.into()],
        presence: Presence::Away,
    });
    r.until(|v| v.self_presence == Some(Presence::Away)).await;
    run(&r, typed("/away"));
    r.until(|v| v.self_presence == Some(Presence::Active)).await;
    r.settle().await;
    assert_eq!(calls(&r), ["presence auto"]);
}
