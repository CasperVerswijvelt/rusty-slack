//! Which dialogs open, how they stack and how they close.

use super::*;
use std::time::Duration;

fn ids(d: &mut Dialogs) -> Vec<String> {
    let mut ids = Vec::new();
    while let Some(c) = d.close(false, token("c")) {
        ids.push(c.view_id);
    }
    ids
}

fn plain_view(id: &str) -> View {
    let mut v = view(id, vec![optional(typed("q", LINE, None))]);
    v.notify_on_close = true;
    v
}

/// A stack of `V1` and so on, each opened over the one before.
fn stack(depth: usize) -> Dialogs {
    let mut d = with(plain_view("V1"));
    for i in 2..=depth {
        let previous = format!("V{}", i - 1);
        let v = plain_view(&format!("V{i}"));
        assert_eq!(open(&mut d, Some(&previous), v), Change::Shown);
    }
    d
}

#[test]
fn a_token_opens_once_within_its_time() {
    let v = || opened("t", None, view("V1", vec![]));
    let at = |sent: i64, now: i64, timeout: Option<u64>| {
        let mut tokens = Tokens::default();
        tokens.record(token("t"), sent);
        let e = ViewOpened {
            timeout: timeout.map(Duration::from_millis),
            ..v()
        };
        Dialogs::default().opened(&e, &mut tokens, now)
    };
    assert_eq!(at(1_000, 10_999, None), Change::Shown);
    assert_eq!(at(1_000, 11_000, None), Change::Ignored);
    assert_eq!(at(1_000, 3_999, Some(3_000)), Change::Shown);
    assert_eq!(at(1_000, 4_000, Some(3_000)), Change::Ignored);
    // Never longer than 10 s.
    assert_eq!(at(1_000, 11_000, Some(60_000)), Change::Ignored);

    let mut d = Dialogs::default();
    let mut tokens = Tokens::default();
    tokens.record(token("other"), 0);
    assert_eq!(d.opened(&v(), &mut tokens, 0), Change::Ignored, "unknown");
    let none = ViewOpened {
        client_token: None,
        ..v()
    };
    assert_eq!(d.opened(&none, &mut tokens, 0), Change::Ignored, "without");
    assert!(d.view(&Nobody, Tz::UTC).is_none());

    tokens.record(token("t"), 0);
    assert_eq!(d.opened(&v(), &mut tokens, 1), Change::Shown);
    d.close(false, token("c"));
    assert_eq!(d.opened(&v(), &mut tokens, 2), Change::Ignored, "used");
}

#[test]
fn fresh_tokens_differ_within_a_millisecond() {
    let mut tokens = Tokens::default();
    let all = [tokens.fresh(5), tokens.fresh(5), tokens.fresh(3)];
    assert_eq!(all, [token("web-5"), token("web-6"), token("web-7")]);
}

#[test]
fn an_event_without_its_view_loads_it() {
    let mut d = Dialogs::default();
    let mut tokens = Tokens::default();
    tokens.record(token("t"), 0);
    let e = ViewOpened {
        view: None,
        submit: Some("Order".into()),
        ..opened("t", None, view("V1", vec![]))
    };
    let Change::Fetch(id, number) = d.opened(&e, &mut tokens, 0) else {
        panic!("nothing to fetch");
    };
    assert_eq!(id, "V1");
    let v = drawn(&d);
    assert_eq!((v.title.as_str(), v.phase), ("Order lunch", Phase::Loading));
    assert_eq!(d.submit(token("s")), Err(Refused::NotNow));

    let full = || view("V1", vec![typed("q", LINE, None)]);
    let mut failed = Dialogs::default();
    tokens.record(token("t"), 0);
    let Change::Fetch(_, n) = failed.opened(&e, &mut tokens, 0) else {
        panic!("nothing to fetch");
    };
    assert!(failed.load_failed(n, "Could not load this"));
    assert_eq!(
        drawn(&failed).phase,
        Phase::Failed("Could not load this".into())
    );
    // Only Close: there is nothing to send, whatever the event announced.
    let v = drawn(&failed);
    assert_eq!((v.submit, v.submit_enabled), (None, false));

    assert!(d.loaded(number, full()));
    assert_eq!(drawn(&d).phase, Phase::Ready);
    // An answer nobody waits for would undo a newer update.
    assert!(!d.loaded(number, full()));
    d.close(false, token("c"));
    assert!(!d.loaded(number, full()));
}

#[test]
fn dialogs_stack_three_deep() {
    let mut d = stack(3);
    assert_eq!(drawn(&d).depth, 3);
    let fourth = open(&mut d, Some("V3"), plain_view("V4"));
    assert_eq!(fourth, Change::Ignored);
    assert_eq!(ids(&mut d), ["V3", "V2", "V1"]);

    // Its dialog was closed while the app worked.
    let mut d = stack(1);
    assert_eq!(open(&mut d, Some("V0"), plain_view("V2")), Change::Ignored);

    let mut d = stack(3);
    let s = send(&mut d);
    assert!(d.submitted(s.number, SubmitReply::Push(Box::new(plain_view("V4")))));
    assert!(matches!(drawn(&d).phase, Phase::Failed(_)));
    assert_eq!(drawn(&d).depth, 3);
}

#[test]
fn push_and_close_answers_move_through_the_stack() {
    let mut d = stack(1);
    assert!(d.input(&id("V1", "q"), text("below")));
    let s = send(&mut d);
    let next = || Box::new(plain_view("V2"));
    assert!(d.submitted(s.number, SubmitReply::Push(next())));
    // The event of the same dialog does not open it twice.
    assert_eq!(open(&mut d, Some("V1"), *next()), Change::Shown);
    assert_eq!(drawn(&d).depth, 2);

    let s = send(&mut d);
    assert_eq!(s.call.view_id, "V2");
    assert!(d.submitted(s.number, SubmitReply::Close));
    let v = drawn(&d);
    assert_eq!((v.depth, v.phase), (1, Phase::Ready));
    assert_eq!(value(&d, 0), "below");
    let s = send(&mut d);
    assert!(d.submitted(s.number, SubmitReply::Close));
    assert!(d.view(&Nobody, Tz::UTC).is_none());
}

#[test]
fn a_clear_answer_closes_every_depth_of_its_own_stack() {
    for depth in 1..=3 {
        let mut d = stack(depth);
        let s = send(&mut d);
        assert!(d.submitted(s.number, SubmitReply::Clear));
        assert!(d.view(&Nobody, Tz::UTC).is_none(), "{depth}");
    }
    // Another app's dialog below keeps what was typed.
    let mut d = with(plain_view("W1"));
    d.input(&id("W1", "q"), text("kept"));
    open(&mut d, None, plain_view("V1"));
    let s = send(&mut d);
    d.submitted(s.number, SubmitReply::Clear);
    assert_eq!(value(&d, 0), "kept");
}

#[test]
fn closing_tells_the_app_only_when_it_asked() {
    for depth in 1..=3 {
        let mut d = stack(depth);
        let call = d.close(false, token("c")).unwrap();
        assert_eq!(call.view_id, format!("V{depth}"));
        assert_eq!((call.root_id, call.client_token), (None, token("c")));
        assert_eq!(ids(&mut d).len(), depth - 1);

        let mut d = stack(depth);
        let call = d.close(true, token("c")).unwrap();
        assert_eq!(call.root_id.as_deref(), Some("V1"));
        assert!(d.view(&Nobody, Tz::UTC).is_none());
    }

    let mut d = with(view("V1", vec![]));
    assert_eq!(d.close(false, token("c")), None);
    assert!(d.view(&Nobody, Tz::UTC).is_none());

    // The dialog's own wish closes all; one below wants to know.
    let mut d = stack(1);
    let top = View {
        clear_on_close: true,
        ..view("V2", vec![])
    };
    open(&mut d, Some("V1"), top);
    let call = d.close(false, token("c")).unwrap();
    assert_eq!(call.root_id.as_deref(), Some("V1"));
    assert!(d.view(&Nobody, Tz::UTC).is_none());
}

#[test]
fn a_late_answer_is_ignored() {
    let replies = || {
        [
            SubmitReply::Close,
            SubmitReply::Clear,
            SubmitReply::Update(Box::new(plain_view("V9"))),
            SubmitReply::Push(Box::new(plain_view("V9"))),
            SubmitReply::Errors([("q".to_string(), "No".to_string())].into()),
        ]
    };
    for reply in replies() {
        // Closed during the submit, with another one below.
        let mut d = stack(2);
        let s = send(&mut d);
        d.close(false, token("c"));
        assert!(!d.submitted(s.number, reply));
        assert!(!d.failed(s.number, "Late"));
        let v = drawn(&d);
        assert_eq!((v.depth, v.phase), (1, Phase::Ready));
        assert_eq!(input(&d, 0).error, None);
    }
    for reply in replies() {
        // Replaced by the answer to the submit, then sent again.
        let mut d = stack(1);
        let first = send(&mut d);
        let new = SubmitReply::Update(Box::new(plain_view("V2")));
        assert!(d.submitted(first.number, new));
        let second = send(&mut d);
        assert!(!d.submitted(first.number, reply));
        assert_eq!(drawn(&d).phase, Phase::Submitting);
        assert!(d.submitted(second.number, SubmitReply::Close));
    }
}

fn titled(t: &str) -> View {
    View {
        title: Some(t.into()),
        ..plain_view("V1")
    }
}

/// An update of `V1` that comes without its view, and the number of its fetch.
fn fetch_started(d: &mut Dialogs) -> u64 {
    let bare = ViewUpdated {
        view: None,
        ..updated(plain_view("V1"))
    };
    match d.updated(&bare) {
        Change::Fetch(_, number) => number,
        _ => panic!("nothing to fetch"),
    }
}

fn answer() -> SubmitReply {
    SubmitReply::Update(Box::new(titled("Answer")))
}

/// The app can update the dialog itself before its answer to the submit arrives.
#[test]
fn an_update_during_a_submit_wins_over_the_answers_view() {
    let mut d = stack(1);
    let s = send(&mut d);
    assert_eq!(d.updated(&updated(titled("Done"))), Change::Shown);
    assert_eq!(drawn(&d).phase, Phase::Submitting);
    assert!(d.submitted(s.number, SubmitReply::Update(Box::new(titled("Working")))));
    let v = drawn(&d);
    assert_eq!((v.title.as_str(), v.phase), ("Done", Phase::Ready));
    assert_eq!(d.updated(&updated(plain_view("V7"))), Change::Ignored);
}

/// The update comes without its view, and that cannot be loaded: the answer is all there is.
#[test]
fn an_update_that_never_loads_leaves_the_answers_view() {
    let mut d = stack(1);
    let s = send(&mut d);
    let n = fetch_started(&mut d);
    assert!(d.load_failed(n, "No"));
    assert!(d.submitted(s.number, answer()));
    assert_eq!(drawn(&d).title, "Answer");

    // Loaded before the answer, or after it: the newer view stays.
    for early in [true, false] {
        let mut d = stack(1);
        let s = send(&mut d);
        let n = fetch_started(&mut d);
        if early {
            assert!(d.loaded(n, titled("Newer")));
        }
        assert!(d.submitted(s.number, answer()));
        if !early {
            assert!(d.loaded(n, titled("Newer")));
        }
        assert_eq!(drawn(&d).title, "Newer", "{early}");
    }
}

/// A fetch from before the submit has a view older than the answer.
#[test]
fn an_older_fetch_that_loads_first_leaves_the_answers_view() {
    let mut d = stack(1);
    let n = fetch_started(&mut d);
    let s = send(&mut d);
    assert!(d.loaded(n, titled("Older")));
    assert!(d.submitted(s.number, answer()));
    assert_eq!(drawn(&d).title, "Answer");
}

#[test]
fn an_older_fetch_that_loads_last_leaves_the_answers_view() {
    let mut d = stack(1);
    let n = fetch_started(&mut d);
    let s = send(&mut d);
    assert!(d.submitted(s.number, answer()));
    assert!(!d.loaded(n, titled("Older")));
    assert_eq!(drawn(&d).title, "Answer");
}

/// It may be the only copy of an app update, so it shows, with the errors of the answer.
#[test]
fn an_older_fetch_that_loads_last_leaves_the_errors() {
    let mut d = stack(1);
    let n = fetch_started(&mut d);
    let s = send(&mut d);
    let errors = SubmitReply::Errors([("q".to_string(), "Taken".to_string())].into());
    assert!(d.submitted(s.number, errors));
    assert!(d.loaded(n, titled("Older")));
    assert_eq!(drawn(&d).title, "Older");
    assert_eq!(input(&d, 0).error.as_deref(), Some("Taken"));
}

#[test]
fn an_older_fetch_that_loads_last_leaves_the_failure() {
    let mut d = stack(1);
    let n = fetch_started(&mut d);
    let s = send(&mut d);
    assert!(d.failed(s.number, "No"));
    assert!(d.loaded(n, titled("Older")));
    let v = drawn(&d);
    assert_eq!(v.title, "Older");
    assert_eq!(v.phase, Phase::Failed("No".into()));
}

#[test]
fn closing_a_dialog_that_never_loaded_tells_the_app() {
    let mut d = Dialogs::default();
    let mut tokens = Tokens::default();
    tokens.record(token("t"), 0);
    let e = ViewOpened {
        view: None,
        submit: Some("Order".into()),
        ..opened("t", None, view("V1", vec![]))
    };
    assert!(matches!(d.opened(&e, &mut tokens, 0), Change::Fetch(..)));
    assert_eq!(d.close(false, token("c")).unwrap().view_id, "V1");
}

#[test]
fn another_apps_dialogs_do_not_count_towards_the_depth() {
    let mut d = stack(2);
    assert_eq!(open(&mut d, None, plain_view("W1")), Change::Shown);
    assert_eq!(open(&mut d, Some("W1"), plain_view("W2")), Change::Shown);
    assert_eq!(open(&mut d, Some("W2"), plain_view("W3")), Change::Shown);
    let fourth = open(&mut d, Some("W3"), plain_view("W4"));
    assert_eq!(fourth, Change::Ignored);
}
