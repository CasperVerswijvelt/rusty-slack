//! Expanding a text file and the large view against a fake source. No network.

use crate::media_support::*;
use slack_core::TextFilesCommand;

const URL: &str = "https://files.slack.com/files-pri/T1-F1/a.py";

fn file(id: &str, url: &str, filetype: &str) -> File {
    File {
        id: id.into(),
        name: Some(format!("{id}.{filetype}")),
        mimetype: Some("text/plain".into()),
        filetype: Some(filetype.into()),
        mode: Some("snippet".into()),
        preview: Some("one\ntwo".into()),
        lines: Some(3),
        url_private: Some(url.into()),
        ..File::default()
    }
}

fn fake(files: Vec<File>, content_type: &str, bytes: &[u8]) -> Fake {
    Fake {
        media: [(URL.to_string(), (bytes.to_vec(), Some(content_type.into())))].into(),
        files,
        ..Fake::default()
    }
}

async fn start(f: Fake) -> Run {
    let run = Run::start(f, MediaOptions::default()).await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
    run
}

impl Run {
    fn text(&self, cmd: TextFilesCommand) {
        self.core.send(Command::TextFiles(cmd));
    }

    fn expand(&self, id: &str) {
        self.text(TextFilesCommand::Expand {
            channel: "C1".into(),
            ts: TS.into(),
            file_id: id.into(),
        });
    }

    fn open_text(&self, id: &str) {
        self.text(TextFilesCommand::Open {
            file_id: id.into(),
            message: None,
        });
    }

    fn preview(&self) -> TextPreview {
        self.core.view().messages[0].files[0].text.clone().unwrap()
    }

    async fn loaded(&self) -> TextLoad {
        self.until(|_, v| {
            v.text_view
                .as_ref()
                .is_some_and(|t| t.load != TextLoad::Loading)
        })
        .await;
        self.core.view().text_view.clone().unwrap().load
    }
}

/// Commands run in order: once this one shows, the ones before it were handled.
async fn settle(run: &Run) {
    let text = "settled".to_string();
    run.core.send(Command::ShowToast { text });
    run.until(|_, v| v.toast.is_some()).await;
}

#[tokio::test]
async fn a_file_expands_and_folds_in_its_message() {
    let f = fake(
        vec![file("F1", URL, "python")],
        "text/plain",
        b"one\r\ntwo\r\nthree\r\n",
    );
    let calls = f.calls.clone();
    let run = start(f).await;
    assert_eq!(run.preview().lines, ["one", "two"]);
    assert_eq!(
        run.preview().more_label.as_deref(),
        Some("Show 1 more line")
    );
    assert!(
        calls.lock().unwrap().is_empty(),
        "nothing fetched by itself"
    );

    run.expand("F1");
    run.until(|_, v| v.messages[0].files[0].text.as_ref().unwrap().expanded)
        .await;
    let text = run.preview();
    assert_eq!(text.lines, ["one", "two", "three"]);
    assert_eq!(text.more_label.as_deref(), Some("Show less"));
    assert_eq!((text.footer, text.loading), (None, false));

    run.text(TextFilesCommand::Fold {
        file_id: "F1".into(),
    });
    run.until(|_, v| !v.messages[0].files[0].text.as_ref().unwrap().expanded)
        .await;
    assert_eq!(run.preview().lines, ["one", "two"]);
}

#[tokio::test]
async fn a_web_page_is_text_only_for_an_html_file() {
    let page = b"<html>Sign in</html>";
    let run = start(fake(vec![file("F1", URL, "python")], "text/html", page)).await;
    run.expand("F1");
    run.until(|_, v| {
        v.messages[0].files[0]
            .text
            .as_ref()
            .unwrap()
            .error
            .is_some()
    })
    .await;
    let text = run.preview();
    assert_eq!(text.error.as_deref(), Some("Couldn't load the file"));
    assert_eq!(text.lines, ["one", "two"], "the page is not shown");
    assert!(
        !text.expanded && text.more_label.is_some(),
        "it can be tried again"
    );
    run.open_text("F1");
    assert!(matches!(run.loaded().await, TextLoad::Failed(_)));

    let run = start(fake(vec![file("F1", URL, "html")], "text/html", page)).await;
    run.open_text("F1");
    let TextLoad::Ready(doc) = run.loaded().await else {
        panic!("an HTML file is shown as source");
    };
    assert_eq!(doc.row(0).text, "<html>Sign in</html>");
}

#[tokio::test]
async fn more_than_a_megabyte_is_not_shown() {
    let bytes = vec![b'x'; 1_048_577];
    let run = start(fake(vec![file("F1", URL, "python")], "text/plain", &bytes)).await;
    run.open_text("F1");
    let why = "The file is too large to show here".to_string();
    assert_eq!(run.loaded().await, TextLoad::Failed(why));
}

#[tokio::test]
async fn an_external_file_is_never_fetched() {
    let external = File {
        is_external: true,
        ..file("F1", URL, "python")
    };
    let f = fake(vec![external], "text/plain", b"x");
    let calls = f.calls.clone();
    let run = start(f).await;
    assert_eq!(run.core.view().messages[0].files[0].text, None);
    run.expand("F1");
    run.open_text("F1");
    settle(&run).await;
    assert_eq!(run.core.view().text_view, None);
    assert!(calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn signing_out_drops_the_texts_held() {
    let run = start(fake(
        vec![file("F1", URL, "python")],
        "text/plain",
        b"one\ntwo\nthree",
    ))
    .await;
    run.expand("F1");
    run.until(|_, v| v.messages[0].files[0].text.as_ref().unwrap().expanded)
        .await;
    run.open_text("F1");
    assert!(matches!(run.loaded().await, TextLoad::Ready(_)));
    run.core.send(Command::SignOut);
    run.until(|_, v| !v.status.signed_in()).await;
    assert_eq!(run.core.view().text_view, None);
    let lines = |m: &Arc<MessageRow>| m.files[0].text.as_ref().unwrap().lines.len();
    assert!(run.core.view().messages.iter().all(|m| lines(m) == 2));
}

#[tokio::test]
async fn an_answer_after_close_or_fold_is_dropped() {
    let gate = Arc::new(Semaphore::new(0));
    let other = "https://files.slack.com/files-pri/T1-F2/b.py";
    let mut f = fake(
        vec![file("F1", URL, "python"), file("F2", other, "python")],
        "text/plain",
        b"first",
    );
    f.media.insert(
        other.into(),
        (b"second".to_vec(), Some("text/plain".into())),
    );
    f.gate = Some(gate.clone());
    let calls = f.calls.clone();
    let run = start(f).await;

    run.expand("F1");
    run.open_text("F1");
    run.until(|_, _| calls.lock().unwrap().len() == 2).await;
    run.text(TextFilesCommand::Fold {
        file_id: "F1".into(),
    });
    run.text(TextFilesCommand::Close);
    run.open_text("F2");
    run.until(|_, v| v.text_view.as_ref().is_some_and(|t| t.file_id == "F2"))
        .await;
    gate.add_permits(3);
    let TextLoad::Ready(doc) = run.loaded().await else {
        panic!("the second file loads");
    };
    assert_eq!(doc.text(), "second");
    settle(&run).await;
    assert!(!run.preview().expanded && !run.preview().loading);
    assert_eq!(run.core.view().text_view.clone().unwrap().file_id, "F2");
}
