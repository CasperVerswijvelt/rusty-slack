//! A PDF in the large view (D13) against a fake source and a fake drawer. No network, and no
//! system PDF support needed.

use crate::media_support::*;
use slack_core::{PdfCommand, PdfDraw, PdfError, PdfPages, PdfView, Rgba};
use std::sync::mpsc;

const URL: &str = "https://files.slack.com/files-pri/T1-F1/a.pdf";

/// What a fake drawer saw, and the page it waits on.
#[derive(Default)]
struct Seen {
    opened: AtomicUsize,
    dropped: AtomicUsize,
    rendered: Mutex<Vec<usize>>,
    /// Rendering this page waits for the sender to drop or send.
    hold: Mutex<Option<(usize, mpsc::Receiver<()>)>>,
}

struct Pages {
    seen: Arc<Seen>,
    count: usize,
}

impl PdfPages for Pages {
    fn page_count(&self) -> usize {
        self.count
    }

    fn render(&self, page: usize, longest_px: u32) -> Result<Rgba, PdfError> {
        assert_eq!(longest_px, 2400);
        self.seen.rendered.lock().unwrap().push(page);
        let held = {
            let mut hold = self.seen.hold.lock().unwrap();
            hold.take_if(|h| h.0 == page)
        };
        if let Some((_, release)) = held {
            let _ = release.recv();
        }
        Ok(Rgba {
            width: 1,
            height: 1,
            pixels: vec![page as u8; 4],
            text: None,
        })
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        self.seen.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

fn drawer(seen: &Arc<Seen>, count: usize) -> PdfDraw {
    let seen = seen.clone();
    PdfDraw::new(move |path| {
        assert!(std::fs::read(path).unwrap().starts_with(b"%PDF"));
        seen.opened.fetch_add(1, Ordering::SeqCst);
        let seen = seen.clone();
        Ok(Box::new(Pages { seen, count }) as Box<dyn PdfPages>)
    })
}

fn file(size: Option<u64>) -> File {
    File {
        id: "F1".into(),
        name: Some("a.pdf".into()),
        mimetype: Some("application/pdf".into()),
        filetype: Some("pdf".into()),
        size,
        url_private: Some(URL.into()),
        ..File::default()
    }
}

fn fake(file: File, content_type: &str, bytes: &[u8]) -> Fake {
    Fake {
        media: [(URL.to_string(), (bytes.to_vec(), Some(content_type.into())))].into(),
        files: vec![file],
        ..Fake::default()
    }
}

pub fn pdf() -> Fake {
    fake(file(Some(20)), "application/pdf", b"%PDF-1.7 invented")
}

pub async fn start(f: Fake, draw: PdfDraw) -> (tempfile::TempDir, Run) {
    let (tmp, at) = scratch();
    let run = Run::start(
        f,
        MediaOptions {
            cache_dir: Some(at),
            pdf: draw,
            ..MediaOptions::default()
        },
    )
    .await;
    run.core.send(Command::OpenChannel("C1".into()));
    run.until(|_, v| v.messages.len() == 1).await;
    (tmp, run)
}

impl Run {
    pub fn pdf(&self, cmd: PdfCommand) {
        self.core.send(Command::Pdf(cmd));
    }

    pub fn open_pdf(&self) {
        self.pdf(PdfCommand::Open {
            file_id: "F1".into(),
            message: Some(("C1".into(), TS.into())),
        });
    }

    fn step(&self, step: i32) {
        self.pdf(PdfCommand::Page { step });
    }

    fn shown(&self) -> PdfView {
        self.core.view().pdf_view.clone().expect("a PDF view")
    }

    /// Waits for page `page` (from 0) to be drawn and shown.
    async fn drawn(&self, page: u32) -> PdfView {
        self.until(|_, v| {
            v.pdf_view
                .as_ref()
                .is_some_and(|p| !p.loading && p.picture.as_ref().is_some_and(|i| i.page == page))
        })
        .await;
        self.shown()
    }

    async fn failed(&self) -> PdfView {
        self.until(|_, v| v.pdf_view.as_ref().is_some_and(|p| p.error.is_some()))
            .await;
        self.shown()
    }

    /// Every command sent so far was handled.
    async fn handled(&self) {
        let text = "handled".to_string();
        self.core.send(Command::ShowToast { text });
        self.until(|_, v| v.toast.is_some()).await;
    }
}

#[tokio::test]
async fn pages_change_and_stop_at_the_ends() {
    let seen = Arc::new(Seen::default());
    let (_tmp, run) = start(pdf(), drawer(&seen, 3)).await;
    assert!(run.core.view().can_view_pdf);
    assert!(run.core.view().messages[0].files[0].pdf);
    run.open_pdf();
    let first = run.drawn(0).await;
    assert_eq!((first.file_id.as_str(), first.pages), ("F1", 3));
    assert_eq!(first.label().as_deref(), Some("1 of 3"));
    assert!(!first.has_previous() && first.has_next());
    run.step(-1);
    run.step(1);
    run.drawn(1).await;
    run.step(1);
    let last = run.drawn(2).await;
    assert!(last.has_previous() && !last.has_next());
    run.step(1);
    run.handled().await;
    assert_eq!(run.shown().page, 2);
    assert_eq!(*seen.rendered.lock().unwrap(), [0, 1, 2]);
}

#[tokio::test]
async fn a_page_left_before_it_was_drawn_is_dropped() {
    let seen = Arc::new(Seen::default());
    let (_tmp, run) = start(pdf(), drawer(&seen, 5)).await;
    run.open_pdf();
    run.drawn(0).await;
    let (release, held) = mpsc::channel();
    *seen.hold.lock().unwrap() = Some((1, held));
    run.step(1);
    // The drawer is inside page 2 before the next steps, so they cannot overtake it.
    run.until(|_, _| {
        run.core.send(Command::ShowToast { text: "x".into() });
        seen.rendered.lock().unwrap().contains(&1)
    })
    .await;
    run.step(1);
    run.step(1);
    run.until(|_, v| v.pdf_view.as_ref().is_some_and(|p| p.page == 3))
        .await;
    let waiting = run.shown();
    assert!(waiting.loading);
    assert_eq!(waiting.picture.unwrap().page, 0, "the old page stays");
    release.send(()).unwrap();
    run.drawn(3).await;
    let rendered = seen.rendered.lock().unwrap();
    assert!(!rendered.contains(&2), "passed over: {rendered:?}");
}

#[tokio::test]
async fn only_the_shown_page_is_held_and_closing_frees_it() {
    let seen = Arc::new(Seen::default());
    let (_tmp, run) = start(pdf(), drawer(&seen, 4)).await;
    run.open_pdf();
    let mut pictures = Vec::new();
    for page in 0..4 {
        let view = run.drawn(page).await;
        pictures.push(Arc::downgrade(&view.picture.unwrap().pixels));
        let held = pictures.iter().filter(|p| p.upgrade().is_some()).count();
        assert!(held <= 2, "{held} at page {page}");
        run.step(1);
    }
    run.pdf(PdfCommand::Close);
    run.until(|_, v| v.pdf_view.is_none()).await;
    run.handled().await;
    assert!(pictures.iter().all(|p| p.upgrade().is_none()));
    // The drawing thread ends, and takes the document with it.
    run.until(|_, _| {
        run.core.send(Command::ShowToast { text: "x".into() });
        seen.dropped.load(Ordering::SeqCst) == 1
    })
    .await;

    // Kept on disk: opening it again fetches nothing.
    run.open_pdf();
    run.drawn(0).await;
    assert_eq!(seen.opened.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_pdf_is_fetched_once() {
    let seen = Arc::new(Seen::default());
    let f = pdf();
    let calls = f.calls.clone();
    let (_tmp, run) = start(f, drawer(&seen, 2)).await;
    for _ in 0..2 {
        run.open_pdf();
        run.drawn(0).await;
        run.pdf(PdfCommand::Close);
        run.until(|_, v| v.pdf_view.is_none()).await;
    }
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn what_is_no_pdf_never_reaches_the_drawer() {
    let cases = [
        ("login", "text/html", &b"<html>%PDF Sign in</html>"[..]),
        ("other", "application/pdf", &b"not a document"[..]),
        ("empty", "application/pdf", &b""[..]),
    ];
    for (name, content_type, bytes) in cases {
        let seen = Arc::new(Seen::default());
        let f = fake(file(Some(20)), content_type, bytes);
        let (_tmp, run) = start(f, drawer(&seen, 1)).await;
        run.open_pdf();
        let view = run.failed().await;
        assert_eq!(view.error.as_deref(), Some("Can't show this PDF"), "{name}");
        assert!(!view.loading && view.picture.is_none(), "{name}");
        assert!(!view.can_retry, "{name}");
        assert_eq!(seen.opened.load(Ordering::SeqCst), 0, "{name}");
    }
}

#[tokio::test]
async fn a_file_that_did_not_arrive_can_be_asked_for_again() {
    let seen = Arc::new(Seen::default());
    let f = pdf();
    f.fail_once.lock().unwrap().push(URL.into());
    let (_tmp, run) = start(f, drawer(&seen, 2)).await;
    run.open_pdf();
    let view = run.failed().await;
    assert_eq!(view.error.as_deref(), Some("Couldn't load the file"));
    assert!(view.can_retry);
    run.open_pdf();
    let view = run.drawn(0).await;
    assert!(view.error.is_none() && !view.can_retry);
}

#[tokio::test]
async fn a_file_over_50_mb_is_only_downloaded() {
    const MAX: u64 = 50 * 1024 * 1024;
    let seen = Arc::new(Seen::default());
    let f = fake(file(Some(MAX + 1)), "application/pdf", b"%PDF");
    let calls = f.calls.clone();
    let (_tmp, run) = start(f, drawer(&seen, 1)).await;
    assert!(!run.core.view().messages[0].files[0].pdf);
    run.open_pdf();
    run.handled().await;
    assert!(run.core.view().pdf_view.is_none());
    assert!(calls.lock().unwrap().is_empty());

    // A size Slack did not give: the fetch stops at the limit.
    let mut bytes = b"%PDF".to_vec();
    bytes.resize(MAX as usize + 1, b' ');
    let f = fake(file(None), "application/pdf", &bytes);
    let (_tmp, run) = start(f, drawer(&seen, 1)).await;
    run.open_pdf();
    run.failed().await;
    assert_eq!(seen.opened.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_protected_file_says_so() {
    let draw = PdfDraw::new(|_| Err(PdfError::Protected));
    let (_tmp, run) = start(pdf(), draw).await;
    run.open_pdf();
    let view = run.failed().await;
    assert_eq!(view.error.as_deref(), Some("Can't show this PDF"));
    assert!(!view.can_retry);
}

#[tokio::test]
async fn external_files_and_systems_without_pdf_open_nothing() {
    let seen = Arc::new(Seen::default());
    let mut outside = file(Some(20));
    outside.is_external = true;
    let f = fake(outside, "application/pdf", b"%PDF");
    let calls = f.calls.clone();
    let (_tmp, run) = start(f, drawer(&seen, 1)).await;
    assert!(!run.core.view().messages[0].files[0].pdf);
    run.open_pdf();
    run.handled().await;
    assert!(run.core.view().pdf_view.is_none() && calls.lock().unwrap().is_empty());

    let f = pdf();
    let calls = f.calls.clone();
    let (_tmp, run) = start(f, PdfDraw::none()).await;
    assert!(!run.core.view().can_view_pdf);
    run.open_pdf();
    run.handled().await;
    assert!(run.core.view().pdf_view.is_none() && calls.lock().unwrap().is_empty());
}

/// A jumped page is not cached: only the window that shows it knows the file.
#[tokio::test]
async fn a_pdf_on_a_jumped_page_opens_from_its_window() {
    let seen = Arc::new(Seen::default());
    let mut f = pdf();
    f.old_files = std::mem::take(&mut f.files);
    let (_tmp, run) = start(f, drawer(&seen, 1)).await;
    let window = Win::Conv("C1".into());
    run.core
        .send(Command::Window(WindowCommand::Open("C1".into())));
    run.until(|_, v| v.extra.contains_key("C1")).await;
    let jump = Command::JumpToMessage {
        channel: "C1".into(),
        ts: OLD.into(),
        thread_ts: None,
    };
    run.core.send_in(&window, jump);
    run.until(|_, v| v.extra["C1"].messages.iter().any(|m| m.ts == OLD))
        .await;
    let open = PdfCommand::Open {
        file_id: "F1".into(),
        message: Some(("C1".into(), OLD.into())),
    };
    run.core.send_in(&window, Command::Pdf(open));
    run.handled().await;
    assert!(run.core.view().pdf_view.is_some());
    run.drawn(0).await;
}
