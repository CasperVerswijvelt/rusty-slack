//! Deleting your own file: hidden at once in messages and lists, back in place on a refusal.

use super::*;
use tokio::sync::mpsc::UnboundedSender;

/// You.
const ME: &str = "U0";
const TS: &str = "1700000500.000000";
const REFUSED: &str = "Couldn't delete the file. Slack returned an error (cant_delete_file).";

fn file(id: &str, user: Option<&str>) -> File {
    File {
        user: user.map(Into::into),
        ..pdf(id, 10).file
    }
}

fn with_files(ts: &str, text: &str, files: Vec<File>) -> Message {
    Message {
        ts: ts.into(),
        user: Some(ME.into()),
        text: text.into(),
        files: Some(files),
        ..Default::default()
    }
}

fn own(id: &str, created: i64) -> FileEntry {
    FileEntry {
        user: Some(ME.into()),
        ..pdf(id, created)
    }
}

/// C1 open on `messages`.
async fn on(messages: Vec<Message>) -> (Run, UnboundedSender<GatewayEvent>) {
    let (gw, rx) = unbounded_channel();
    let s = Shared::default();
    *s.gateway.lock().unwrap() = Some(rx);
    *s.history.lock().unwrap() = messages;
    let r = start_on(s, &[]).await;
    gw.send(GatewayEvent::Connected).unwrap();
    r.core.send(Command::OpenChannel("C1".into()));
    r.until(|v| !v.messages.is_empty()).await;
    (r, gw)
}

/// The files the open conversation shows, message by message.
fn in_rows(v: &ViewState) -> Vec<Vec<&str>> {
    v.messages
        .iter()
        .map(|m| m.files.iter().map(|f| f.id.as_str()).collect())
        .collect()
}

impl Run {
    fn delete(&self, id: &str) {
        self.files(FilesCommand::Delete { id: id.into() });
    }

    async fn rows(&self, want: &[&[&str]]) -> Arc<ViewState> {
        self.until(|v| in_rows(v) == want).await
    }
}

#[tokio::test(start_paused = true)]
async fn your_file_leaves_messages_and_lists_at_once() {
    let files = || vec![file("F1", Some(ME)), file("F2", Some(ME))];
    let (r, _gw) = on(vec![with_files(TS, "two files", files())]).await;
    let page = || vec![vec![own("F1", 30), own("F2", 20)]];
    *r.s.listed.lock().unwrap() = page();
    *r.s.found.lock().unwrap() = page();
    r.core.send(Command::SetChannelTab(ChannelTab::Files));
    r.core.send(Command::Search {
        query: "plan".into(),
        tab: SearchTab::Files,
        page: 1,
    });
    r.core.send(Command::RefineSearch {
        query: "plan".into(),
        sort: SearchSort::Newest,
    });
    let tab = |v: &ViewState| v.channel_files.as_ref().map_or(0, |t| t.rows.len());
    let found = |v: &ViewState| v.search.as_ref().map_or(0, |s| s.tabs.files.rows.len());
    let v = r.until(|v| tab(v) == 2 && found(v) == 2).await;
    assert!(v.search.as_ref().unwrap().tabs.files.rows[0].can_delete);
    assert!(v.messages[0].files[0].can_delete);

    let gate = r.s.gate("delete F1");
    r.delete("F1");
    let v = r.until(|v| tab(v) == 1 && found(v) == 1).await;
    assert_eq!(in_rows(&v), [["F2"]]);
    assert!(v.deleted_files.is_empty());
    // Asked once, also when pressed twice.
    r.delete("F1");
    gate.add_permits(2);
    let v = r.until(|v| v.deleted_files.contains("F1")).await;
    assert_eq!((in_rows(&v), tab(&v), found(&v)), (vec![vec!["F2"]], 1, 1));
    r.settle().await;
    let calls = r.s.take();
    assert_eq!(calls.iter().filter(|c| *c == "delete F1").count(), 1);
    assert!(r.core.view().toast.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_refused_delete_puts_the_file_back_in_its_place() {
    let files = ["F1", "F2", "F3"].map(|id| file(id, Some(ME)));
    let (r, _gw) = on(vec![with_files(TS, "", files.into())]).await;
    *r.s.listed.lock().unwrap() = vec![vec![own("F1", 30), own("F2", 20), own("F3", 10)]];
    r.core.send(Command::OpenView(ViewKind::Files));
    r.shows(&["F1", "F2", "F3"]).await;
    let gate = r.s.gate("delete F2");
    r.s.refuse("delete F2", "cant_delete_file");
    r.delete("F2");
    let v = r.shows(&["F1", "F3"]).await;
    assert_eq!(in_rows(&v), [["F1", "F3"]]);
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(v.toast.as_ref().unwrap().text, REFUSED);
    assert_eq!(shown(&v), ["F1", "F2", "F3"]);
    assert_eq!(in_rows(&v), [["F1", "F2", "F3"]]);
    // And it can be tried again.
    gate.add_permits(1);
    r.delete("F2");
    r.until(|v| v.deleted_files.contains("F2")).await;
}

#[tokio::test(start_paused = true)]
async fn a_file_that_is_gone_already_counts_as_deleted() {
    for code in ["file_not_found", "file_deleted"] {
        let files = vec![file("F1", Some(ME))];
        let (r, _gw) = on(vec![with_files(TS, "plan", files)]).await;
        r.s.refuse("delete F1", code);
        r.delete("F1");
        let v = r.until(|v| v.deleted_files.contains("F1")).await;
        assert_eq!(in_rows(&v), [[""; 0]]);
        assert!(v.toast.is_none(), "{code}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_delete_told_by_slack_first_stands_whatever_the_answer() {
    let (r, gw) = on(vec![with_files(TS, "x", vec![file("F1", Some(ME))])]).await;
    let gate = r.s.gate("delete F1");
    r.s.refuse("delete F1", "internal_error");
    r.delete("F1");
    r.rows(&[&[]]).await;
    let e = Event::FileDeleted {
        file_id: "F1".into(),
    };
    gw.send(GatewayEvent::Event(e)).unwrap();
    r.until(|v| v.deleted_files.contains("F1")).await;
    gate.add_permits(1);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(in_rows(&v), [[""; 0]]);
    assert!(v.toast.is_none());
}

#[tokio::test(start_paused = true)]
async fn only_your_own_files_can_be_deleted() {
    let files = vec![
        file("F1", Some("U1")),
        file("F2", None),
        file("F3", Some(ME)),
    ];
    let (r, _gw) = on(vec![with_files(TS, "x", files)]).await;
    let v = r.core.view();
    let offered: Vec<bool> = v.messages[0].files.iter().map(|f| f.can_delete).collect();
    assert_eq!(offered, [false, false, true]);
    r.delete("F1");
    r.delete("F2");
    r.settle().await;
    assert!(!r.s.take().iter().any(|c| c.starts_with("delete")));
    assert_eq!(in_rows(&r.core.view()), [["F1", "F2", "F3"]]);
}

/// The history was read before the delete, and arrives during it or after.
#[tokio::test(start_paused = true)]
async fn a_refetch_does_not_bring_the_file_back() {
    let files = || vec![file("F1", Some(ME)), file("F2", Some(ME))];
    let (r, _gw) = on(vec![with_files(TS, "x", files())]).await;
    r.core.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.settle().await;
    let history = r.s.gate("history");
    let gate = r.s.gate("delete F1");
    r.core.send(Command::OpenChannel("C1".into()));
    r.rows(&[&["F1", "F2"]]).await;
    r.delete("F1");
    r.rows(&[&["F2"]]).await;
    history.add_permits(1);
    r.settle().await;
    assert_eq!(in_rows(&r.core.view()), [["F2"]]);

    // The next one is on its way when the delete is confirmed.
    r.core.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    gate.add_permits(1);
    r.until(|v| v.deleted_files.contains("F1")).await;
    history.add_permits(1);
    r.settle().await;
    assert_eq!(in_rows(&r.core.view()), [["F2"]]);
}

#[tokio::test(start_paused = true)]
async fn two_deletes_at_once_end_each_on_their_own() {
    let files = ["F1", "F2", "F3"].map(|id| file(id, Some(ME)));
    let (r, _gw) = on(vec![with_files(TS, "x", files.into())]).await;
    let (one, two) = (r.s.gate("delete F1"), r.s.gate("delete F2"));
    r.s.refuse("delete F1", "cant_delete_file");
    r.delete("F1");
    r.delete("F2");
    r.rows(&[&["F3"]]).await;
    one.add_permits(1);
    r.rows(&[&["F1", "F3"]]).await;
    two.add_permits(1);
    let v = r.until(|v| v.deleted_files.contains("F2")).await;
    assert_eq!(in_rows(&v), [["F1", "F3"]]);
}

/// A message with one file that Slack only marks.
fn marked(ts: &str, mode: &str) -> Message {
    let files = [serde_json::json!({"id": "F9", "mode": mode})];
    serde_json::from_value(serde_json::json!({"ts": ts, "user": ME, "files": files})).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_message_says_what_became_of_its_files() {
    let note = |v: &ViewState, at: usize| v.messages[at].notes.join(" ");
    let said = "This file was deleted.";
    let limit = "This file is hidden by the workspace's storage limit.";
    let messages = vec![
        with_files("1700000400.000000", "", vec![file("F1", Some(ME))]),
        with_files(TS, "a caption", vec![file("F2", Some("U1"))]),
        // Slack marks a deleted file of an older message, and one past the plan's limit.
        marked("1700000600.000000", "tombstone"),
        marked("1700000700.000000", "hidden_by_limit"),
    ];
    let (r, gw) = on(messages).await;
    let v = r.core.view();
    assert_eq!([0, 1, 2, 3].map(|i| note(&v, i)), ["", "", said, limit]);
    let gate = r.s.gate("delete F1");
    r.delete("F1");
    r.until(|v| note(v, 0) == said).await;
    gate.add_permits(1);
    // Someone else's: told by Slack alone.
    let e = Event::FileDeleted {
        file_id: "F2".into(),
    };
    gw.send(GatewayEvent::Event(e)).unwrap();
    let v = r.until(|v| v.deleted_files.len() == 2).await;
    assert_eq!(in_rows(&v), [[""; 0]; 4]);
    assert_eq!([0, 1, 2, 3].map(|i| note(&v, i)), [said, said, said, limit]);
    assert!(
        v.messages[0]
            .a11y_label(Default::default())
            .ends_with("This file was deleted")
    );
}

#[tokio::test(start_paused = true)]
async fn the_demo_deletes_your_files_and_refuses_one() {
    let core = Core::start_demo_in_runtime(false, DemoWorkspace::Main, chrono_tz::UTC, || {});
    let settle = || tokio::time::sleep(Duration::from_secs(1));
    settle().await;
    core.send(Command::OpenView(ViewKind::Files));
    settle().await;
    let filter = |text: &str| {
        core.send(Command::Files(FilesCommand::FilterNow(filter(
            None,
            Some("UDEMO0"),
            text,
        ))))
    };
    filter("");
    settle().await;
    let yours = shown(&core.view()).join(" ");
    let id = yours.split(' ').next().unwrap().to_string();
    assert!(core.view().view.as_ref().unwrap().files().unwrap()[0].can_delete);
    let delete = |id: &str| core.send(Command::Files(FilesCommand::Delete { id: id.into() }));
    delete(&id);
    settle().await;
    // Asked again, the demo has it no more.
    filter("nothing");
    settle().await;
    filter("");
    settle().await;
    assert!(!shown(&core.view()).contains(&id.as_str()));
    assert!(core.view().toast.is_none());
    delete("FDEMO270F");
    settle().await;
    assert_eq!(core.view().toast.as_ref().unwrap().text, REFUSED);
}
