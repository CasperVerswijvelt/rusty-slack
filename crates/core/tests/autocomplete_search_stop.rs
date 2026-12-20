//! An unaccepted `@` trigger stops asking the edge (issue #52): at the first whitespace once
//! nothing matches, and past a hard cap. The list drives the fake source the way the app does,
//! one keystroke at a time; paused tokio time, no network.

mod pins_support;

use pins_support::*;
use slack_api::User;
use slack_core::Command;
use slack_core::autocomplete::*;

/// Types `text` into an empty field one char at a time, sending each search the list asks for
/// and feeding its answer back.
async fn type_text(r: &Run, ac: &mut Autocomplete, text: &str) {
    ac.update(None, &r.core.view().autocomplete);
    let chars: Vec<char> = text.chars().collect();
    for n in 1..=chars.len() {
        let typed: String = chars[..n].iter().collect();
        let field = FieldText {
            caret: n,
            text: typed,
            in_code: false,
        };
        ac.update(trigger(&field), &r.core.view().autocomplete);
        let Some(req) = ac.search_request() else {
            continue;
        };
        r.send(Command::AutocompleteSearch {
            composer: req.composer.clone(),
            seq: req.seq,
            query: req.query.clone(),
            channel: Some("C1".into()),
        });
        let v = r
            .until(|v| {
                v.autocomplete_search
                    .as_ref()
                    .is_some_and(|a| a.seq == req.seq)
            })
            .await;
        ac.apply_search(v.autocomplete_search.as_ref().unwrap(), &v.autocomplete);
    }
}

fn queries(r: &Run) -> Vec<String> {
    let calls = r.s.edge_calls.lock().unwrap();
    calls.iter().map(|c| c.1.clone()).collect()
}

#[tokio::test(start_paused = true)]
async fn unaccepted_at_trigger_stops_searching() {
    let s = Shared::plain();
    *s.edge_users.lock().unwrap() = Some(vec![]);
    let r = start(s).await;
    r.open("C1").await;
    let mut ac = Autocomplete::new("C1");

    // No match anywhere: the space after "zz" ends the trigger.
    type_text(&r, &mut ac, "@zz nobody by that name").await;
    assert_eq!(queries(&r), ["z", "zz"]);
    assert!(!ac.is_open());

    // No space: searches stop at the cap.
    r.s.edge_calls.lock().unwrap().clear();
    type_text(&r, &mut ac, &format!("@{}", "q".repeat(30))).await;
    assert_eq!(queries(&r).len(), 24);
    assert_eq!(queries(&r).last().unwrap(), &"q".repeat(24));

    // A name with a space that still matches stays live and keeps asking.
    r.s.edge_calls.lock().unwrap().clear();
    *r.s.edge_users.lock().unwrap() = Some(vec![User {
        id: "U9".into(),
        name: "dee".into(),
        real_name: Some("Dee Remote".into()),
        ..Default::default()
    }]);
    type_text(&r, &mut ac, "@dee re").await;
    assert_eq!(queries(&r).last().unwrap(), "dee re");
    assert!(ac.is_open());
    assert_eq!(ac.rows()[0].key, "user:U9");
}

fn field(text: &str) -> Option<Trigger> {
    trigger(&FieldText {
        caret: text.chars().count(),
        text: text.into(),
        in_code: false,
    })
}

/// Sends `req` and waits for its answer.
async fn ask(r: &Run, req: &SearchRequest) -> AcSearchResult {
    r.send(Command::AutocompleteSearch {
        composer: req.composer.clone(),
        seq: req.seq,
        query: req.query.clone(),
        channel: Some("C1".into()),
    });
    let v = r
        .until(|v| {
            v.autocomplete_search
                .as_ref()
                .is_some_and(|a| a.seq == req.seq)
        })
        .await;
    v.autocomplete_search.as_deref().unwrap().clone()
}

#[tokio::test(start_paused = true)]
async fn stale_answer_does_not_close_spaced_query() {
    let s = Shared::plain();
    *s.edge_users.lock().unwrap() = Some(vec![User {
        id: "U9".into(),
        name: "dee".into(),
        real_name: Some("Dee Remote".into()),
        ..Default::default()
    }]);
    let r = start(s).await;
    r.open("C1").await;
    let data = r.core.view().autocomplete.clone();
    let mut ac = Autocomplete::new("C1");

    ac.update(field("@dee"), &data);
    let first = ac.search_request().unwrap();
    // The `dee` search is out while ` r` is typed.
    ac.update(field("@dee "), &data);
    ac.update(field("@dee r"), &data);
    assert_eq!(ac.search_request(), None);
    let stale = ask(&r, &first).await;
    ac.apply_search(&stale, &data);
    assert!(ac.trigger().is_some());

    let next = ac.search_request().expect("a search for the current query");
    assert_eq!(next.query, "dee r");
    let answer = ask(&r, &next).await;
    ac.apply_search(&answer, &data);
    assert!(ac.is_open());
    assert_eq!(ac.rows()[0].key, "user:U9");
}

#[tokio::test(start_paused = true)]
async fn failed_answer_does_not_close_spaced_query() {
    let s = Shared::plain();
    let r = start(s).await;
    r.open("C1").await;
    let data = r.core.view().autocomplete.clone();
    let mut ac = Autocomplete::new("C1");

    ac.update(field("@dee r"), &data);
    let req = ac.search_request().unwrap();
    // `edge_users` is None: the search fails.
    let failed = ask(&r, &req).await;
    assert!(failed.failed);
    ac.apply_search(&failed, &data);
    assert!(ac.trigger().is_some());
}
