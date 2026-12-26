//! The commands that only open something: what the app is asked to open, and that nothing goes
//! to Slack.

use super::*;

fn asked(r: &Run) -> Option<SlashOpened> {
    r.core.view().slash_open.clone()
}

#[tokio::test(start_paused = true)]
async fn an_open_command_asks_the_app_and_sends_nothing() {
    use SlashOpen as O;
    let r = start(with_apps()).await;
    r.open("C1").await;
    let cases = [
        ("/browse", O::Channels),
        ("/browse channels", O::Channels),
        ("/BROWSE   Files ", O::Files),
        ("/people", O::People),
        ("/snippet", O::Snippet),
        ("/create", O::CreateChannel),
        ("/create channel", O::CreateChannel),
        ("/notifications", O::Notifications),
        ("/search", O::Search(String::new())),
        ("/search  ship it ", O::Search("ship it".into())),
        ("/send", O::NewMessage),
        ("/dm", O::Dms),
        ("/darkmode", O::Theme),
        ("/downloads", O::Downloads),
        ("/drafts", O::Drafts),
        ("/mentions", O::Mentions),
        ("/saved", O::Saved),
        ("/shortcuts", O::Shortcuts),
        ("/feedback", O::Feedback),
    ];
    for (i, (line, open)) in cases.into_iter().enumerate() {
        run(&r, typed(line));
        let v = r
            .until(|v| v.slash_open.as_ref().is_some_and(|o| o.seq == i as u64 + 1))
            .await;
        let got = v.slash_open.clone().unwrap();
        assert_eq!(got.open, open, "{line}");
        assert_eq!((got.conversation.as_str(), got.thread), ("C1", None));
    }
    run_in(&r, typed("/snippet"), Some("1.000000"));
    r.settle().await;
    assert_eq!(asked(&r).unwrap().thread.as_deref(), Some("1.000000"));
    assert!(r.s.command_calls.lock().unwrap().is_empty());
    assert!(calls(&r).is_empty());
    assert!(r.s.block_posts.lock().unwrap().is_empty());
    assert!(r.core.view().ephemerals.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_pill_in_a_search_is_its_name() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    run(
        &r,
        para(vec![
            text("/search ship in:"),
            Inline::Channel("C1".into(), Default::default()),
            text(" from:"),
            Inline::User("U2".into(), Default::default()),
        ]),
    );
    r.settle().await;
    assert_eq!(
        asked(&r).unwrap().open,
        SlashOpen::Search("ship in:#general from:@Bob".into())
    );
}

#[tokio::test(start_paused = true)]
async fn an_argument_that_cannot_be_used_gives_the_text_back() {
    let r = start(with_apps()).await;
    r.open("C1").await;
    for line in ["/browse cats", "/dm bob", "/darkmode on", "/create a team"] {
        run(&r, typed(line));
        let word = line.split_whitespace().next().unwrap();
        let v = r
            .until(|v| {
                v.ephemerals.iter().any(|e| said(e).contains(word))
                    && v.composer_restores
                        .iter()
                        .any(|c| c.doc == Some(typed(line)))
            })
            .await;
        assert!(v.slash_open.is_none(), "{line}");
    }
    assert!(r.s.command_calls.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn create_workflow_still_goes_to_slack() {
    let r = start(with_apps()).await;
    r.open("C1").await;
    run(&r, typed("/create workflow"));
    r.settle().await;
    let sent = r.s.command_calls.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert!(asked(&r).is_none());
}
