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
