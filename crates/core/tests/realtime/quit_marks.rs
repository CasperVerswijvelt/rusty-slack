//! A quit inside the second a read mark waits out: sent as if the user left the conversation.

use crate::realtime_support::*;
use crate::windows::*;
use crate::windows_live::start_with;
use crate::windows_read::*;
use tokio::task::JoinHandle;

/// Flushes the cores as a quit (`quit`) or a window close does. Tokio's paused clock stands
/// still until it is done: one that ends waited for no timer.
fn flush(runs: &[&Arc<Run>], quit: bool) -> JoinHandle<()> {
    let runs: Vec<_> = runs.iter().map(|r| Arc::clone(r)).collect();
    for r in &runs {
        // Real time: a slow runner answers in it.
        r.core.set_quit_wait(Duration::from_secs(60));
    }
    tokio::task::spawn_blocking(move || Core::flush_all(runs.iter().map(|r| &r.core), quit))
}

/// Until `count` marks were asked for, with the clock standing still.
async fn asked(calls: &Calls, count: usize, quit: &JoinHandle<()>) {
    while calls.now().len() < count {
        assert!(!quit.is_finished(), "the quit did not wait for the mark");
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_quit_inside_the_second_sends_the_mark_once() {
    // In view still, scrolled up since, in another conversation since.
    for leave in [
        None,
        Some(scrolled_away("C1")),
        Some(Command::OpenChannel("C2".into())),
    ] {
        let (r, _gw, calls, _) = watched().await;
        let r = Arc::new(r);
        if let Some(leave) = leave {
            r.send(leave);
        }
        flush(&[&r], true).await.unwrap();
        assert_eq!(calls.now(), [format!("mark C1 {E}")]);
        flush(&[&r], true).await.unwrap();
        assert_eq!(calls.marks().await.len(), 1);
    }
}

/// The window closes on the way to a quit, which sends the mark: the quit waits for the answer.
#[tokio::test(start_paused = true)]
async fn a_quit_waits_for_a_mark_on_its_way() {
    let (f, gw) = three();
    let gate = hold_next(&f.mark_gate);
    let (r, _gw, calls, _) = watched_on((f, gw)).await;
    let r = Arc::new(r);
    front(&r, None);
    let answered = Arc::new(AtomicBool::new(false));
    let slack = answered.clone();
    let quit = flush(&[&r], true);
    // Late enough for a quit that does not wait to end first.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        slack.store(true, Ordering::SeqCst);
        gate.add_permits(1);
    });
    quit.await.unwrap();
    assert!(answered.load(Ordering::SeqCst), "the quit did not wait");
    assert_eq!(calls.marks().await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_quit_with_nothing_waiting_sends_nothing() {
    let (f, gw) = three();
    let calls = Calls(f.calls.clone());
    let r = Arc::new(start_with(f, gw, &[]).await);
    front(&r, Some(Win::Main));
    r.send(viewed("C1"));
    flush(&[&r], true).await.unwrap();
    assert_eq!(calls.marks().await, [""; 0]);
}

/// What leaving the conversation would not mark, a quit does not either.
#[tokio::test(start_paused = true)]
async fn a_quit_marks_no_more_than_leaving_does() {
    // Marked unread by hand: only that goes out.
    let (r, _gw, calls, _) = watched().await;
    let r = Arc::new(r);
    let (channel, ts) = ("C1".into(), E.into());
    r.send(Command::MarkUnread { channel, ts });
    r.settle().await;
    flush(&[&r], true).await.unwrap();
    assert_eq!(calls.marks().await.len(), 1);
    assert!(row(&r.core.view(), "C1").unread);

    // Only the user marks read.
    let (r, _gw, calls, _) = watched().await;
    let r = Arc::new(r);
    r.send(Command::SetChoices(Choices {
        on_view: OnView::NewestUnread,
        ..Choices::default()
    }));
    flush(&[&r], true).await.unwrap();
    assert_eq!(calls.marks().await, [""; 0]);

    // It came while scrolled up.
    let (f, gw) = three();
    let calls = Calls(f.calls.clone());
    let r = Arc::new(start_with(f, gw, &[]).await);
    front(&r, Some(Win::Main));
    r.send(viewed("C1"));
    r.send(scrolled_away("C1"));
    r.settle().await;
    r.event(new_message("C1", msg(E, "U1", "below")));
    r.settle().await;
    flush(&[&r], true).await.unwrap();
    assert_eq!(calls.marks().await, [""; 0]);

    // Opened unread: it shows unread until its second is over.
    let (f, gw, calls) = unread();
    let r = Arc::new(start_with(f, gw, &[]).await);
    front(&r, Some(Win::Main));
    r.send(viewed("C1"));
    flush(&[&r], true).await.unwrap();
    assert_eq!(calls.now(), [""; 0]);
    assert!(row(&r.core.view(), "C1").unread);
}

/// Every workspace asks before any wait ends, so they share the half second.
#[tokio::test(start_paused = true)]
async fn a_dead_network_holds_a_quit_for_one_wait_over_all_workspaces() {
    let mut runs = Vec::new();
    for _ in 0..3 {
        let (f, gw) = three();
        let gate = hold_next(&f.mark_gate);
        let (r, _gw, calls, _) = watched_on((f, gw)).await;
        runs.push((Arc::new(r), calls, gate));
    }
    // Their seconds are over by now, but for the last one's: each views one more.
    for (r, calls, gate) in &runs {
        gate.add_permits(1);
        calls.marks().await;
        r.event(new_message("C1", msg("1700000600.000100", "U1", "more")));
    }
    runs[0].0.settle().await;
    let all: Vec<_> = runs.iter().map(|(r, ..)| r).collect();
    let quit = flush(&all, true);
    for (_, calls, _) in &runs {
        asked(calls, 2, &quit).await;
    }
    assert!(!quit.is_finished());
    tokio::time::advance(Duration::from_millis(600)).await;
    quit.await.unwrap();
    for (r, calls, _) in &runs {
        assert_eq!(calls.marks().await.len(), 2);
        assert!(r.core.view().toast.is_none());
    }
}

#[tokio::test(start_paused = true)]
async fn a_window_close_leaves_the_mark_to_its_second() {
    let (r, _gw, calls, _) = watched().await;
    let r = Arc::new(r);
    flush(&[&r], false).await.unwrap();
    assert_eq!(calls.now(), [""; 0]);
    assert_eq!(calls.marks().await, [format!("mark C1 {E}")]);
}
