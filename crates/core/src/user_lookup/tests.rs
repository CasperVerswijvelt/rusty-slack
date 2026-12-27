use super::*;

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

/// What goes out now, in order.
fn out(l: &UserLookup) -> Vec<String> {
    let mut out = Vec::new();
    while let Next::Ask(id) = l.state.lock().unwrap().next(true) {
        out.push(id);
    }
    out
}

#[tokio::test(start_paused = true)]
async fn each_id_once_and_the_last_ask_first() {
    let l = UserLookup::default();
    l.refresh(&ids(&["U1", "U2"]));
    l.ask(ids(&["U3", "U4"]), Want::Soon);
    l.ask(ids(&["U5"]), Want::Now);
    // Wanted twice, and sooner than before.
    l.ask(ids(&["U2", "U4", "U6"]), Want::Now);
    assert_eq!(out(&l), ["U2", "U4", "U6", "U5", "U3", "U1"]);
    // In flight: no second call.
    l.ask(ids(&["U2"]), Want::Now);
    l.refresh(&ids(&["U3"]));
    assert_eq!(out(&l), [""; 0]);
}

/// 20 at once, 10 of them kept for what the user looks at, then 80 a minute.
#[tokio::test(start_paused = true)]
async fn calls_are_paced() {
    let l = UserLookup::default();
    l.ask((0..500).map(|n| format!("S{n}")), Want::Soon);
    assert_eq!(out(&l).len(), 10);
    l.ask((0..50).map(|n| format!("N{n}")), Want::Now);
    let now = out(&l);
    assert_eq!(now.len(), 10);
    assert!(now.iter().all(|id| id.starts_with('N')));
    let mut minute = 0;
    for _ in 0..240 {
        tokio::time::advance(Duration::from_millis(250)).await;
        minute += out(&l).len();
    }
    assert_eq!(minute, 80 - 10, "the kept part fills up again first");
}

#[tokio::test(start_paused = true)]
async fn a_limited_id_keeps_its_place() {
    let l = UserLookup::default();
    l.ask(ids(&["U1", "U2", "U3"]), Want::Now);
    let first = l.state.lock().unwrap().next(true);
    assert_eq!(first, Next::Ask("U1".into()));
    let wait = Duration::from_secs(20);
    l.state.lock().unwrap().put_back("U1".into(), wait);
    let until = Instant::now() + wait;
    assert_eq!(l.state.lock().unwrap().next(true), Next::At(until));
    tokio::time::advance(wait).await;
    assert_eq!(out(&l), ["U1", "U2", "U3"]);
}

/// Asked for by the user while in flight, and then not answered.
#[tokio::test(start_paused = true)]
async fn an_ask_raises_an_id_in_flight() {
    let l = UserLookup::default();
    l.refresh(&ids(&["U1"]));
    assert_eq!(out(&l), ["U1"]);
    l.ask(ids(&["U2", "U3"]), Want::Soon);
    l.ask(ids(&["U1"]), Want::Now);
    // A later, lesser ask does not lower it.
    l.refresh(&ids(&["U1"]));
    l.ask(ids(&["U1"]), Want::Soon);
    let wait = Duration::from_secs(20);
    l.state.lock().unwrap().put_back("U1".into(), wait);
    tokio::time::advance(wait).await;
    assert_eq!(out(&l), ["U1", "U2", "U3"]);
}

#[tokio::test(start_paused = true)]
async fn an_unknown_id_is_remembered_ten_minutes() {
    let l = UserLookup::default();
    let nobody = || {
        let mut s = l.state.lock().unwrap();
        s.nobody.insert("U1".into(), Instant::now());
    };
    nobody();
    l.ask(ids(&["U1"]), Want::Now);
    assert_eq!(out(&l), [""; 0]);
    tokio::time::advance(NOBODY_FOR).await;
    l.ask(ids(&["U1"]), Want::Now);
    assert_eq!(out(&l), ["U1"]);
    l.state.lock().unwrap().sent.clear();
    // An event that names them ends it.
    nobody();
    l.exists("U1");
    l.ask(ids(&["U1"]), Want::Now);
    assert_eq!(out(&l), ["U1"]);
}
