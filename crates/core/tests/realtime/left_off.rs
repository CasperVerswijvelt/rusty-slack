//! "Start me where I left off": where the list opens and what it loads for it.

use crate::realtime_support::*;

const ALL: [(&str, &str, &str); 4] = [
    (A, "U1", "one"),
    (B, "U1", "two"),
    (C, ME, "mine"),
    (D, "U2", "four"),
];

/// C1 read up to `read` with `history` as its newest page, C2 read; nothing open yet.
async fn left_off(read: &str, history: &[(&str, &str, &str)], has_more: bool) -> (Run, Gates) {
    let (mut f, gw) = fake();
    *f.counts.lock().unwrap() = counts(&[("C1", true, 0, D, read), ("C2", false, 0, A, A)]);
    let newest = page(history, has_more);
    f.history.lock().unwrap().insert("C1".into(), newest);
    f.history
        .lock()
        .unwrap()
        .insert("C2".into(), page(&[(A, "U1", "other")], false));
    f.older
        .insert(("C1".into(), A.into()), page(&[(A, "U1", "one")], false));
    f.older
        .insert(("C1".into(), String::new()), page(&ALL[1..], false));
    let gates = Gates {
        history: f.history_gate.clone(),
        limits: f.history_limits.clone(),
        calls: f.calls.clone(),
    };
    let r = start(f, gw).await;
    r.send(Command::SetChoices(Choices {
        on_view: OnView::LeftOff,
        ..Choices::default()
    }));
    (r, gates)
}

struct Gates {
    history: Gate,
    limits: Arc<Mutex<Vec<Duration>>>,
    calls: Arc<Mutex<Vec<String>>>,
}

fn to(v: &ViewState) -> Option<(Option<&str>, bool)> {
    v.day_scroll.as_ref().map(|s| (s.to.as_deref(), s.row))
}

#[tokio::test(start_paused = true)]
async fn a_cached_first_unread_is_placed_in_the_same_step_as_the_open() {
    let (r, g) = left_off(A, &ALL, true).await;
    // Cached by a first visit, then left without reading.
    r.open("C1", 4).await;
    r.open("C2", 1).await;
    hold(&g.history);
    r.send(Command::OpenChannel("C1".into()));
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert_eq!(to(&v), Some((Some(B), true)));
    assert!(v.messages.iter().any(|m| m.ts == B && m.new_divider));
    let seq = v.day_scroll.as_ref().unwrap().seq;
    // The refetch agrees: no second scroll. Neither does opening it again.
    release(&g.history);
    r.settle().await;
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    assert_eq!(r.core.view().day_scroll.as_ref().unwrap().seq, seq);
}

#[tokio::test(start_paused = true)]
async fn it_waits_for_the_history_without_a_cache() {
    let (r, g) = left_off(A, &ALL, true).await;
    hold(&g.history);
    r.send(Command::OpenChannel("C1".into()));
    let v = r.until(|v| v.selected.as_deref() == Some("C1")).await;
    assert_eq!(to(&v), None);
    release(&g.history);
    let v = r.until(|v| v.day_scroll.is_some()).await;
    assert_eq!(to(&v), Some((Some(B), true)));
    assert_eq!(v.messages.len(), 4);
}

/// The first unread is before the newest page: the window around it is loaded, the mark that
/// waits keeps its target, and opening it again moves nothing.
#[tokio::test(start_paused = true)]
async fn a_first_unread_before_the_newest_page_is_loaded() {
    let (r, g) = left_off(A, &ALL[2..], true).await;
    r.send(Command::OpenChannel("C1".into()));
    r.send(Command::ConversationSeen(Some("C1".into())));
    let v = r.until(|v| v.day_scroll.is_some()).await;
    assert_eq!(to(&v), Some((Some(B), true)));
    assert_eq!(v.messages[0].ts, A);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let marks = |g: &Gates| {
        let calls = g.calls.lock().unwrap();
        let marks = calls.iter().filter(|c| c.starts_with("mark "));
        marks.cloned().collect::<Vec<_>>()
    };
    assert_eq!(marks(&g), [format!("mark C1 {D}")]);
    let seq = r.core.view().day_scroll.as_ref().unwrap().seq;
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.day_scroll.as_ref().unwrap().seq, seq);
    assert_eq!(v.messages[0].ts, A);
}

#[tokio::test(start_paused = true)]
async fn it_opens_at_the_newest_when_there_is_no_place() {
    // The history does not load.
    let (r, g) = left_off(A, &ALL, true).await;
    *g.limits.lock().unwrap() = vec![Duration::from_secs(1)];
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    assert_eq!(to(&r.core.view()), None);
    // Only your own after the cursor, everything read, and never read at all.
    for read in [B, D, "0000000000.000000"] {
        let history = if read == B { &ALL[..3] } else { &ALL[..] };
        let (r, _) = left_off(read, history, true).await;
        r.open("C1", history.len()).await;
        r.settle().await;
        assert_eq!(to(&r.core.view()), None, "{read}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_jump_to_a_message_wins() {
    let (r, _) = left_off(A, &ALL, true).await;
    r.send(Command::JumpToMessage {
        channel: "C1".into(),
        ts: D.into(),
        thread_ts: None,
    });
    r.settle().await;
    let v = r.core.view();
    assert_eq!(to(&v), None);
    assert!(v.highlight.is_some());
}

#[tokio::test(start_paused = true)]
async fn the_newest_choices_ask_for_no_place() {
    for on_view in [OnView::Newest, OnView::NewestUnread] {
        let (r, _) = left_off(A, &ALL, true).await;
        r.send(Command::SetChoices(Choices {
            on_view,
            ..Choices::default()
        }));
        r.open("C1", 4).await;
        r.settle().await;
        assert_eq!(to(&r.core.view()), None);
    }
}
