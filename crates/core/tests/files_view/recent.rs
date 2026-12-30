//! "Recently viewed": the files looked at here, newest first.

use super::*;

fn looked(r: &Run, id: &str) {
    r.files(FilesCommand::Looked { id: id.into() });
}

/// Leaves the Files view and opens it again.
fn reopen(r: &Run) {
    r.core.send(Command::OpenView(ViewKind::Home));
    r.core.send(Command::OpenView(ViewKind::Files));
}

fn answering(files: &[&str]) -> Shared {
    let s = Shared::default();
    let info = files.iter().map(|id| (id.to_string(), pdf(id, 10)));
    s.info.lock().unwrap().extend(info);
    s
}

#[tokio::test(start_paused = true)]
async fn the_view_opens_on_what_was_looked_at_last_without_listing_files() {
    let r = start_on(answering(&["F1", "F2"]), &[]).await;
    for id in ["F1", "F2", "F1"] {
        looked(&r, id);
    }
    r.s.take();
    r.core.send(Command::OpenView(ViewKind::Files));
    let v = r.shows(&["F1", "F2"]).await;
    assert_eq!(v.files_bar.tab, FilesTab::Recent);
    let mut calls = r.s.take();
    calls.sort();
    assert_eq!(calls, ["info F1", "info F2"]);

    // Looking again moves a file up, from the next opening on.
    looked(&r, "F2");
    r.settle().await;
    assert_eq!(shown(&r.core.view()), ["F1", "F2"]);
    reopen(&r);
    r.shows(&["F2", "F1"]).await;
    assert!(r.s.take().is_empty());

    r.files(FilesCommand::Tab(FilesTab::All));
    r.called(FIRST).await;
}

#[tokio::test(start_paused = true)]
async fn a_gone_or_refused_file_drops_out_and_a_failed_one_stays() {
    let r = start_on(answering(&["F1"]), &[]).await;
    for id in ["F1", "F2", "F3"] {
        looked(&r, id);
    }
    r.s.refuse("info F3", "access_denied");
    r.core.send(Command::OpenView(ViewKind::Files));
    let v = r.shows(&["F1"]).await;
    assert_eq!(v.toast, None);

    // Gone is forgotten; refused and failed are asked again.
    r.s.info.lock().unwrap().insert("F3".into(), pdf("F3", 10));
    r.s.fail("info F3");
    r.s.take();
    reopen(&r);
    let failed = |v: &ViewState| {
        let state = v.view.as_ref().map(|d| &d.state);
        matches!(state, Some(ViewStatus::Error(_)))
    };
    let v = r.until(failed).await;
    assert_eq!(r.s.take(), ["info F3"]);
    assert_eq!(v.toast, None);
    // "Try again" opens the shown view once more.
    r.core.send(Command::OpenView(ViewKind::Files));
    r.shows(&["F3", "F1"]).await;
}

#[tokio::test(start_paused = true)]
async fn only_the_first_rows_are_fetched_until_more_is_asked() {
    let ids: Vec<String> = (0..20).map(|i| format!("F{i}")).collect();
    let all: Vec<&str> = ids.iter().map(String::as_str).collect();
    let r = start_on(answering(&all), &[]).await;
    for id in &all {
        looked(&r, id);
    }
    r.core.send(Command::OpenView(ViewKind::Files));
    let v = r
        .until(|v| !v.files_bar.loading && shown(v).len() == 15)
        .await;
    assert!(v.files_bar.has_more);
    assert_eq!(
        r.s.calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with("info "))
            .count(),
        15
    );
    r.files(FilesCommand::LoadMore);
    r.until(|v| shown(v).len() == 20 && !v.files_bar.has_more)
        .await;
}
