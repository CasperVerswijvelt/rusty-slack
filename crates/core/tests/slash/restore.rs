//! #111: a command that fails hands its text back to the composer it came from.

use super::*;

/// Runs `doc` in `thread` and waits for its text to come back.
async fn restored(r: &Run, doc: Doc, thread: Option<&str>) {
    let seen = r.core.view().composer_restore.as_ref().map_or(0, |c| c.seq);
    run_in(r, doc.clone(), thread);
    let v = r
        .until(|v| v.composer_restore.as_ref().is_some_and(|c| c.seq > seen))
        .await;
    let c = v.composer_restore.clone().unwrap();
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
        assert_eq!(r.core.view().composer_restore, None, "{text}");
    }
}
