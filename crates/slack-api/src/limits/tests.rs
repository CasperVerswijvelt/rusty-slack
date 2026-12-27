use super::*;
use std::cell::RefCell;
use std::rc::Rc;

const CAP: Duration = Duration::from_secs(60);

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// A Slack that refuses until `open`, and writes down what it is asked and when.
#[derive(Clone)]
struct Server {
    start: Instant,
    open: Instant,
    asked: Duration,
    seen: Rc<RefCell<Vec<(usize, u64)>>>,
}

impl Server {
    fn new(closed: Duration, asked: Duration) -> Self {
        let start = Instant::now();
        Self {
            start,
            open: start + closed,
            asked,
            seen: Rc::default(),
        }
    }

    async fn call(&self, n: usize) -> Result<usize, Error> {
        let at = (Instant::now() - self.start).as_secs();
        self.seen.borrow_mut().push((n, at));
        let refused = Instant::now() < self.open;
        tokio::time::sleep(Duration::from_millis(100)).await;
        if refused {
            return Err(Error::limited(self.asked));
        }
        Ok(n)
    }

    async fn run(&self, limits: &Limits, key: &str, n: usize) -> Result<usize, Error> {
        limits.run(key, CAP, || self.call(n)).await
    }

    fn order(&self) -> Vec<usize> {
        self.seen.borrow().iter().map(|(n, _)| *n).collect()
    }
}

fn wait_of<T>(r: Result<T, Error>) -> Duration {
    match r {
        Err(Error::RateLimited { retry_after }) => retry_after,
        _ => panic!("not rate limited"),
    }
}

/// Fifty calls while the method is paused: each is sent once, one at a time after the pause.
#[tokio::test(start_paused = true)]
async fn calls_after_a_limit_wait_and_go_one_by_one() {
    let (limits, server) = (Limits::default(), Server::new(secs(5), secs(5)));
    let first = server.run(&limits, "chat.update", 0);
    let rest = async {
        // The first is refused by now.
        tokio::time::sleep(Duration::from_millis(200)).await;
        futures_util::future::join_all((1..=50).map(|n| server.run(&limits, "chat.update", n)))
            .await
    };
    let (first, rest) = tokio::join!(first, rest);
    assert_eq!(first.unwrap(), 0);
    assert!(rest.iter().all(Result::is_ok));
    let seen = server.seen.borrow().clone();
    assert_eq!(seen.len(), 52, "one refused, then each once");
    assert_eq!(server.order()[1..], (0..=50).collect::<Vec<_>>());
    assert!(seen[1..].iter().all(|(_, at)| *at >= 5));
    // 100 ms each and never two at a time.
    assert!(seen[51].1 >= 10, "{seen:?}");
}

/// Without a usable `Retry-After` the wait doubles from 1 s to 30 s. A wait past the cap fails
/// at once, and so does the next call, unsent.
#[tokio::test(start_paused = true)]
async fn an_unnamed_wait_doubles() {
    let (limits, server) = (Limits::default(), Server::new(secs(600), Duration::ZERO));
    let left = wait_of(server.run(&limits, "chat.update", 0).await);
    let at: Vec<u64> = server.seen.borrow().iter().map(|(_, at)| *at).collect();
    assert_eq!(at, [0, 1, 3, 7, 15, 31]);
    assert_eq!(left, secs(30));
    // Now the wait fits: the pause has 30 s left.
    tokio::time::sleep(secs(601)).await;
    server.run(&limits, "chat.update", 1).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_long_wait_fails_at_once_and_is_kept_an_hour() {
    let (limits, server) = (Limits::default(), Server::new(secs(1), secs(86_400)));
    let hour = secs(3600);
    assert_eq!(wait_of(server.run(&limits, "a", 0).await), hour);
    tokio::time::sleep(secs(600)).await;
    assert_eq!(wait_of(server.run(&limits, "a", 1).await), secs(3000));
    let once = limits.once("a", CAP, server.call(2)).await;
    assert_eq!(wait_of(once), secs(3000));
    // Another method is not held.
    server.run(&limits, "b", 3).await.unwrap();
    tokio::time::sleep(secs(3000)).await;
    server.run(&limits, "a", 4).await.unwrap();
    assert_eq!(server.order(), [0, 3, 4]);
}

/// The round trip does not count, nor does a call beside it that is refused a moment later.
#[tokio::test(start_paused = true)]
async fn a_wait_as_long_as_the_cap_is_waited() {
    let (limits, server) = (Limits::default(), Server::new(CAP, CAP));
    let second = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        server.run(&limits, "a", 1).await
    };
    let (first, second) = tokio::join!(server.run(&limits, "a", 0), second);
    assert_eq!((first.unwrap(), second.unwrap()), (0, 1));
    let past = CAP + secs(1);
    let server = Server::new(past, past);
    assert_eq!(wait_of(server.run(&limits, "b", 0).await), past);
    assert_eq!(server.order(), [0]);
}

/// Two waits that fit the cap only one by one.
#[tokio::test(start_paused = true)]
async fn waits_add_up_to_the_cap() {
    let (limits, server) = (Limits::default(), Server::new(secs(600), secs(40)));
    assert_eq!(wait_of(server.run(&limits, "a", 0).await), secs(40));
    assert_eq!(server.order(), [0, 0]);
}

#[tokio::test(start_paused = true)]
async fn the_last_read_asked_goes_first() {
    let (limits, server) = (Limits::default(), Server::new(secs(5), secs(5)));
    let calls = (0..5).map(|n| {
        let (limits, server) = (&limits, &server);
        async move {
            tokio::time::sleep(Duration::from_millis(200 * n as u64)).await;
            server.run(limits, "conversations.history", n).await
        }
    });
    futures_util::future::join_all(calls).await;
    assert_eq!(server.order(), [0, 0, 4, 3, 2, 1]);
}

/// A waiting call that is dropped passes its turn on, the one whose turn it is too.
#[tokio::test(start_paused = true)]
async fn a_dropped_call_does_not_hold_the_rest() {
    let (limits, server) = (Limits::default(), Server::new(secs(5), secs(5)));
    let short = |n| tokio::time::timeout(secs(2), server.run(&limits, "a", n));
    let last = async {
        tokio::time::sleep(secs(1)).await;
        server.run(&limits, "a", 3).await
    };
    let (a, b, c, d) = tokio::join!(short(0), short(1), short(2), last);
    assert!(a.is_err() && b.is_err() && c.is_err());
    assert_eq!(d.unwrap(), 3);
}

#[tokio::test(start_paused = true)]
async fn once_never_sends_again() {
    let (limits, server) = (Limits::default(), Server::new(secs(5), secs(5)));
    assert_eq!(
        wait_of(limits.once("a", CAP, server.call(0)).await),
        secs(5)
    );
    assert_eq!(server.order(), [0]);
    // The pause holds for the calls that may wait.
    server.run(&limits, "a", 1).await.unwrap();
    assert_eq!(*server.seen.borrow(), [(0, 0), (1, 5)]);
}

#[test]
fn reads_the_header() {
    let read = |asked: Option<&str>, date: Option<&str>| {
        let mut h = HeaderMap::new();
        for (name, v) in [(RETRY_AFTER, asked), (DATE, date)] {
            if let Some(v) = v {
                h.insert(name, v.parse().unwrap());
            }
        }
        retry_after(&h)
    };
    let now = Some("Wed, 21 Oct 2026 07:28:00 GMT");
    assert_eq!(read(Some(" 30 "), None), secs(30));
    assert_eq!(read(Some("0"), None), secs(0));
    assert_eq!(read(Some(&"9".repeat(40)), None), secs(u64::MAX));
    let later = "Wed, 21 Oct 2026 07:28:20 GMT";
    assert_eq!(read(Some(later), now), secs(20));
    for odd in [None, Some(""), Some("-5"), Some("1.5"), Some("soon")] {
        assert_eq!(read(odd, now), secs(0), "{odd:?}");
    }
    assert_eq!(
        read(Some(later), None),
        secs(0),
        "no date to read it against"
    );
    assert_eq!(read(now, Some(later)), secs(0), "past");
}

/// A call that got through may end while an older refusal's pause runs, and another refusal
/// follow.
#[test]
fn a_refusal_after_a_success_within_the_pause() {
    let lane = Lane {
        newest_first: false,
        state: Mutex::default(),
    };
    lane.hit(secs(5));
    lane.state().misses = 0;
    assert_eq!(lane.hit(secs(9)), secs(9));
}
