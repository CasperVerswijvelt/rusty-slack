//! #111: a command that fails hands its text back to the composer it came from.

use super::*;

/// Runs `doc` in `thread` and waits for its text to come back.
async fn restored(r: &Run, doc: Doc, thread: Option<&str>) {
    let seen = r.core.view().composer_restores.len();
    run_in(r, doc.clone(), thread);
    let v = r.until(|v| v.composer_restores.len() > seen).await;
    let c = v.composer_restores.last().unwrap().clone();
    assert_eq!(c.key, composer_key("C1", thread));
    assert_eq!(c.doc, Some(doc));
}

fn styled() -> Doc {
    para(vec![Inline::Text {
        text: "/giphy cats".into(),
        style: Style {
            bold: true,
            ..Style::default()
        },
    }])
}

#[tokio::test(start_paused = true)]
async fn a_command_that_fails_at_slack_comes_back() {
    let s = with_apps();
    *s.command_error.lock().unwrap() = Some("dispatch_failed");
    s.status_fail.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    restored(&r, styled(), None).await;
    restored(&r, typed("/status in a meeting"), None).await;
    let root = r.core.view().messages[0].ts.clone();
    restored(&r, typed("/poll lunch"), Some(&root)).await;
}

#[tokio::test(start_paused = true)]
async fn a_locally_refused_command_comes_back() {
    let r = start(with_apps()).await;
    r.open("C1").await;
    let root = r.core.view().messages[0].ts.clone();
    restored(&r, typed("/giphy long text"), Some(&root)).await;
}

#[tokio::test(start_paused = true)]
async fn a_successful_command_stays_gone() {
    let r = start(with_apps()).await;
    r.open("C1").await;
    for text in ["/giphy cats", "/status in a meeting", "/mute"] {
        run(&r, typed(text));
        r.settle().await;
        assert!(r.core.view().composer_restores.is_empty(), "{text}");
    }
}

/// Two failures before the app looks again: both are still there, in the order sent.
#[tokio::test(start_paused = true)]
async fn every_failed_command_is_listed() {
    let s = with_apps();
    *s.command_error.lock().unwrap() = Some("dispatch_failed");
    let r = start(s).await;
    r.open("C1").await;
    let root = r.core.view().messages[0].ts.clone();
    let root = Some(root.as_str());
    let sent = [
        ("/giphy one", None),
        ("/poll two", root),
        ("/giphy three", None),
    ];
    for (text, thread) in sent {
        run_in(&r, typed(text), thread);
    }
    let v = r.until(|v| v.composer_restores.len() == 3).await;
    let back = |i: usize| {
        (
            v.composer_restores[i].key.clone(),
            v.composer_restores[i].doc.clone(),
        )
    };
    for (i, (text, thread)) in sent.into_iter().enumerate() {
        assert_eq!(
            back(i),
            (composer_key("C1", thread), Some(typed(text))),
            "{text}"
        );
    }
    assert!(v.composer_restores.windows(2).all(|w| w[0].seq < w[1].seq));
}

#[tokio::test(start_paused = true)]
async fn away_before_self_is_known_comes_back() {
    let r = start_unknown_self(with_apps()).await;
    restored(&r, typed("/away"), None).await;
    assert!(calls(&r).is_empty());
}

/// The box is empty while a command is on its way: its text is no draft, so a saved draft
/// opened then does not put it aside, and it comes back when the command fails.
#[tokio::test(start_paused = true)]
async fn a_command_on_its_way_is_no_text_of_the_box() {
    let s = with_apps();
    s.me_hold.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.open("C1").await;
    let typed = |text: &str| Command::SaveDraft {
        key: "C1".into(),
        text: text.into(),
    };
    let swap = |text: &str, open: Option<i64>| {
        let (key, text) = ("C1".into(), text.into());
        let swap = SavedDraftCommand::Swap { key, text, open };
        Command::Drafts(DraftsCommand::Saved(swap))
    };
    r.send(typed("kept"));
    r.send(swap("kept", None));
    let v = r.until(|v| v.saved_drafts.contains_key("C1")).await;
    let id = v.saved_drafts["C1"].items[0].id;
    r.send(typed("/me waves"));
    let seen = v.composer_restores.len();
    run(&r, para(vec![text("/me waves")]));
    r.settle().await;
    assert_eq!(r.core.view().drafts.get("C1"), None);

    // What the app's empty box sends.
    r.send(swap("", Some(id)));
    let v = r.until(|v| !v.saved_drafts.contains_key("C1")).await;
    assert_eq!(v.drafts["C1"], "kept");
    r.s.me_release.notify_one();
    let v = r.until(|v| v.composer_restores.len() > seen).await;
    let back = v.composer_restores.last().unwrap();
    assert_eq!(back.doc, Some(para(vec![text("/me waves")])));
    assert_eq!(v.drafts["C1"], "kept");
}
