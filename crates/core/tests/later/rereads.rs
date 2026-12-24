//! Stars and saved items read again after a live event or a reconnect.

use super::*;

/// Triggers this close together share one read.
pub const JOIN: Duration = Duration::from_secs(2);
/// The least time between two rereads of a list, with room for the read itself.
pub const MINUTE: Duration = Duration::from_secs(61);

impl Run {
    fn star_reads(&self) -> usize {
        self.s.star_reads.load(Ordering::SeqCst)
    }

    pub fn saved_reads(&self) -> usize {
        self.s.saved_reads.load(Ordering::SeqCst)
    }

    fn reconnect(&self) {
        let retry_in = Duration::from_secs(1);
        self.gw
            .send(GatewayEvent::Disconnected { retry_in })
            .unwrap();
        self.gw.send(GatewayEvent::Connected).unwrap();
    }

    /// The rows of the Starred section.
    fn starred(&self) -> Vec<String> {
        let v = self.core.view();
        let stars = v.sections.iter().find(|s| s.title == "Starred");
        let mut ids: Vec<_> = stars
            .iter()
            .flat_map(|s| &s.rows)
            .map(|r| r.id.clone())
            .collect();
        ids.sort();
        ids
    }

    fn set_stars(&self, ids: &[&str]) {
        *self.s.stars.lock().unwrap() = ids.iter().map(|s| s.to_string()).collect();
    }
}

async fn secs(n: u64) {
    tokio::time::sleep(Duration::from_secs(n)).await;
}

#[tokio::test(start_paused = true)]
async fn star_event_rereads_once_per_burst() {
    let r = start(vec![]).await;
    r.set_stars(&["C1"]);
    let (stars, saved) = (r.star_reads(), r.saved_reads());
    for _ in 0..3 {
        r.event(Event::StarsChanged);
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(r.star_reads(), stars);
    secs(1).await;
    assert_eq!(r.star_reads(), stars + 1);
    assert_eq!(r.starred(), ["C1"]);
    secs(200).await;
    assert_eq!(r.star_reads(), stars + 1);
    assert_eq!(r.saved_reads(), saved, "a star event leaves Later alone");
}

#[tokio::test(start_paused = true)]
async fn reconnect_rereads_stars_and_saved() {
    let r = start(vec![]).await;
    r.open_general().await;
    r.set_stars(&["C1"]);
    r.s.saved.lock().unwrap().push(saved(T1, 10, None, None));
    r.reconnect();
    secs(3).await;
    assert_eq!(r.starred(), ["C1"]);
    assert_eq!(row_saved(&r.core.view(), T1), Some(true));
    assert_eq!((r.star_reads(), r.saved_reads()), (2, 2));
}

#[tokio::test(start_paused = true)]
async fn first_connect_does_not_read_twice() {
    let r = start(vec![]).await;
    secs(200).await;
    assert_eq!((r.star_reads(), r.saved_reads()), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn crossed_reread_runs_again_after_the_write() {
    for fail in [false, true] {
        let r = start(vec![]).await;
        r.open_general().await;
        r.s.fail_writes.store(fail, Ordering::SeqCst);
        r.set_stars(&["D1"]);
        r.s.saved.lock().unwrap().push(saved(T2, 10, None, None));
        r.s.hold_stars.store(true, Ordering::SeqCst);
        r.s.hold_list.store(true, Ordering::SeqCst);
        r.reconnect();
        secs(3).await;
        assert_eq!((r.star_reads(), r.saved_reads()), (2, 2));

        // Both reads are out; the writes start and reach Slack only later.
        r.s.hold_writes.store(true, Ordering::SeqCst);
        r.send(Command::SetStarred {
            channels: vec!["C1".into()],
            starred: true,
        });
        r.send(Command::SaveMessage {
            channel: "C1".into(),
            ts: T1.into(),
        });
        r.settle().await;
        r.s.hold_stars.store(false, Ordering::SeqCst);
        r.s.hold_list.store(false, Ordering::SeqCst);
        r.s.release_stars.notify_one();
        r.s.release_list.notify_one();
        secs(200).await;
        let v = r.core.view();
        assert_eq!(r.starred(), ["C1"], "the crossed answer is dropped");
        assert_eq!(
            (row_saved(&v, T1), row_saved(&v, T2)),
            (Some(true), Some(false))
        );
        assert_eq!(
            (r.star_reads(), r.saved_reads()),
            (2, 2),
            "no read while a write runs"
        );

        r.s.release_write.notify_waiters();
        r.settle().await;
        let v = r.core.view();
        assert_eq!((r.star_reads(), r.saved_reads()), (3, 3), "fail: {fail}");
        let stars: &[&str] = if fail { &["D1"] } else { &["C1", "D1"] };
        assert_eq!(r.starred(), stars);
        assert_eq!(
            (row_saved(&v, T1), row_saved(&v, T2)),
            (Some(!fail), Some(true))
        );
        secs(200).await;
        assert_eq!((r.star_reads(), r.saved_reads()), (3, 3));
    }
}

fn section_event(moved_in: bool) -> Event {
    let (section, channels) = ("LST".into(), vec!["C1".into()]);
    match moved_in {
        true => Event::SectionChannelsUpserted { section, channels },
        false => Event::SectionChannelsRemoved { section, channels },
    }
}

#[tokio::test(start_paused = true)]
async fn section_event_drops_the_star_reread_it_crosses() {
    for moved_in in [false, true] {
        let (old, new): (&[&str], &[&str]) = match moved_in {
            true => (&[], &["C1"]),
            false => (&["C1"], &[]),
        };
        let s = Shared::default();
        *s.stars.lock().unwrap() = old.iter().map(|s| s.to_string()).collect();
        let r = start_with(s, MediaOptions::default()).await;
        assert_eq!(r.starred(), old);
        r.s.hold_stars.store(true, Ordering::SeqCst);
        r.event(Event::StarsChanged);
        secs(3).await;
        assert_eq!(r.star_reads(), 2);

        r.event(section_event(moved_in));
        r.settle().await;
        r.s.hold_stars.store(false, Ordering::SeqCst);
        r.s.release_stars.notify_one();
        r.settle().await;
        assert_eq!(r.starred(), new, "the crossed answer is dropped");

        // Read again, a minute after the dropped one.
        r.set_stars(&["D1"]);
        secs(50).await;
        assert_eq!(r.star_reads(), 2);
        secs(15).await;
        assert_eq!((r.star_reads(), r.starred()), (3, vec!["D1".into()]));

        // With no read out, a section event asks for none.
        r.event(section_event(true));
        r.event(section_event(false));
        secs(200).await;
        assert_eq!(r.star_reads(), 3);
    }
}

#[tokio::test(start_paused = true)]
async fn section_event_across_the_launch_read_owes_a_reread() {
    let s = Shared::default();
    s.hold_stars.store(true, Ordering::SeqCst);
    let r = start_with(s, MediaOptions::default()).await;
    r.event(section_event(true));
    r.settle().await;
    r.s.hold_stars.store(false, Ordering::SeqCst);
    r.s.release_stars.notify_one();
    r.settle().await;
    assert_eq!((r.star_reads(), r.starred()), (1, vec!["C1".into()]));
    r.set_stars(&["C1", "D1"]);
    secs(200).await;
    assert_eq!(r.star_reads(), 2);
    assert_eq!(r.starred(), ["C1", "D1"]);
}

#[tokio::test(start_paused = true)]
async fn rereads_are_limited_with_a_trailing_one() {
    let r = start(vec![]).await;
    for _ in 0..10 {
        r.reconnect();
        secs(5).await;
    }
    assert_eq!((r.star_reads(), r.saved_reads()), (2, 2));
    // The last change still comes, a minute after the first reread.
    r.set_stars(&["C1"]);
    r.event(Event::StarsChanged);
    secs(5).await;
    assert_eq!(r.star_reads(), 2);
    secs(10).await;
    assert_eq!((r.star_reads(), r.saved_reads()), (3, 3));
    assert_eq!(r.starred(), ["C1"]);
    secs(200).await;
    assert_eq!((r.star_reads(), r.saved_reads()), (3, 3));
}

#[tokio::test(start_paused = true)]
async fn failed_reread_keeps_the_list_and_does_not_loop() {
    let s = Shared::default();
    *s.stars.lock().unwrap() = vec!["C1".into()];
    *s.saved.lock().unwrap() = vec![saved(T1, 10, None, None)];
    let r = start_with(s, MediaOptions::default()).await;
    r.later(1).await;
    let saved = r.saved_reads();
    r.s.fail_list.store(true, Ordering::SeqCst);
    r.reconnect();
    secs(200).await;
    assert_eq!((r.star_reads(), r.saved_reads()), (2, saved + 1));
    assert_eq!(r.starred(), ["C1"]);
    let v = r.core.view();
    assert_eq!(later_ts(&v), [T1]);
    assert_eq!(v.side.as_ref().unwrap().state, ViewStatus::Ready);
}

#[tokio::test(start_paused = true)]
async fn sign_out_cancels_a_pending_reread() {
    let r = start(vec![]).await;
    r.reconnect();
    r.settle().await;
    r.send(Command::SignOut);
    secs(200).await;
    assert_eq!((r.star_reads(), r.saved_reads()), (1, 1));
}

/// The first load failed: the reread that brings the list is its arrival, not a user's toggle.
#[tokio::test(start_paused = true)]
async fn a_reread_after_a_failed_first_load_is_the_lists_arrival() {
    let s = Shared::default();
    s.fail_list.store(true, Ordering::SeqCst);
    let r = start_with(s, MediaOptions::default()).await;
    r.until(|v| v.saved_loaded).await;
    assert!(!r.core.view().saved_arrived);
    r.s.fail_list.store(false, Ordering::SeqCst);
    r.reconnect();
    secs(3).await;
    assert!(r.core.view().saved_arrived);
}
