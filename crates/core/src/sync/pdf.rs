//! A PDF for the large view (D13): fetched to the pinned slot of the disk cache, then drawn a
//! page at a time by a child process, which a thread waits on. Both end when the view closes.

use super::serve::Ctx;
use super::text_files::lookup;
use crate::media::{DiskCache, PartGuard, Pinned, next_seq};
use crate::pdf::{PAGE_PX, PDF_MAX, PdfDraw, PdfPicture, PdfView, offered};
use crate::source::SlackSource;
use sha2::{Digest, Sha256};
use slack_pdf::{PdfError, Rgba};
use slack_store::FileRecord;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use tokio::task::AbortHandle;

const FAILED: &str = "Can't show this PDF";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfCommand {
    /// Fetches file `file_id` for the large view ([`crate::ViewState::pdf_view`]) and draws its
    /// first page. `message` is the (channel, ts) it was clicked on; `None` from a list.
    Open {
        file_id: String,
        message: Option<(String, String)>,
    },
    /// Turns `step` pages on (back when negative), stopping at the ends.
    Page { step: i32 },
    /// The large view closed: the pictures go and the file is unpinned.
    Close,
}

/// The model's PDF. Answers for another `seq` are dropped.
#[derive(Default)]
pub(crate) struct Pdfs {
    view: Option<PdfView>,
    seq: u64,
    /// The pages to draw; dropping it ends the drawing thread.
    turn: Option<mpsc::Sender<u32>>,
    task: Option<AbortHandle>,
}

/// What the drawing thread answers.
enum Drawn {
    Opened(usize),
    Page(u32, Result<Rgba, PdfError>),
}

impl Pdfs {
    pub(crate) fn view(&self) -> Option<PdfView> {
        self.view.clone()
    }

    /// Ends the running load and thread, if any.
    fn replace(&mut self, view: Option<PdfView>) -> u64 {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.turn = None;
        self.seq = next_seq();
        self.view = view;
        self.seq
    }

    /// File `id` was deleted: whether it is the one shown.
    pub(crate) fn gone(&mut self, id: &str) -> bool {
        let view = self.view.as_mut().filter(|v| v.file_id == id);
        view.map(|v| v.deleted = true).is_some()
    }

    /// Sign-out, and Close. False when nothing was open.
    pub(crate) fn close(&mut self) -> bool {
        let open = self.view.is_some();
        self.replace(None);
        open
    }

    fn turn(&mut self, step: i32) -> bool {
        let Some(view) = &mut self.view else {
            return false;
        };
        let last = i64::from(view.pages.saturating_sub(1));
        let page = (i64::from(view.page) + i64::from(step)).clamp(0, last) as u32;
        if view.pages == 0 || page == view.page {
            return false;
        }
        view.page = page;
        view.loading = true;
        view.error = None;
        if let Some(turn) = &self.turn {
            let _ = turn.send(page);
        }
        true
    }

    fn fail(&mut self, seq: u64) -> bool {
        let view = self.view.as_mut().filter(|_| self.seq == seq);
        view.map(|v| {
            v.picture = None;
            v.loading = false;
            v.error = Some(FAILED.into());
        })
        .is_some()
    }

    /// Takes the thread's answer. False when it is for a view closed since, or for a page
    /// turned away from.
    fn drawn(&mut self, seq: u64, drawn: Drawn) -> bool {
        let Some(view) = self.view.as_mut().filter(|_| self.seq == seq) else {
            return false;
        };
        match drawn {
            Drawn::Opened(pages) => view.pages = u32::try_from(pages).unwrap_or(u32::MAX),
            Drawn::Page(page, _) if page != view.page => return false,
            Drawn::Page(page, Ok(rgba)) => {
                view.picture = Some(PdfPicture {
                    page,
                    width: rgba.width,
                    height: rgba.height,
                    pixels: rgba.pixels.into(),
                });
                view.loading = false;
                view.error = None;
            }
            Drawn::Page(_, Err(_)) => return self.fail(seq),
        }
        true
    }
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: PdfCommand) {
    let changed = match cmd {
        PdfCommand::Open { file_id, message } => open(ctx, file_id, message),
        PdfCommand::Page { step } => ctx.model.lock().unwrap().pdf.turn(step),
        PdfCommand::Close => close(ctx),
    };
    if changed {
        ctx.publish();
    }
}

fn close<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> bool {
    let (open, seq) = {
        let mut m = ctx.model.lock().unwrap();
        (m.pdf.close(), m.pdf.seq)
    };
    if let Some(disk) = ctx.media().clips.clone() {
        disk.start(Pinned::Pdf, seq);
    }
    open
}

fn open<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: String,
    message: Option<(String, String)>,
) -> bool {
    let draw = ctx.media().pdf.clone();
    let file = lookup(ctx, &id, message).filter(|f| draw.available && offered(f));
    let Some(file) = file else {
        return false;
    };
    let (turn, pages) = mpsc::channel();
    let _ = turn.send(0);
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let seq = m.pdf.replace(Some(PdfView::new(id)));
        m.pdf.turn = Some(turn);
        seq
    };
    let disk = ctx.media().clips.clone();
    if let Some(disk) = &disk {
        disk.start(Pinned::Pdf, seq);
    }
    let task = tokio::spawn({
        let ctx = ctx.clone();
        async move {
            if let Some(disk) = disk
                && let Some(path) = fetch(&ctx, &disk, seq, &file).await
            {
                draw_pages(&ctx, seq, draw, path, pages).await;
            }
            // Still loading: the fetch or the thread failed.
            let mut m = ctx.model.lock().unwrap();
            let waiting = m.pdf.view.as_ref().is_some_and(|v| v.loading);
            if waiting && m.pdf.fail(seq) {
                drop(m);
                ctx.publish();
            }
        }
    });
    ctx.model.lock().unwrap().pdf.task = Some(task.abort_handle());
    true
}

/// Starts the drawing thread and publishes what it answers, until it ends.
async fn draw_pages<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    seq: u64,
    draw: PdfDraw,
    path: PathBuf,
    pages: mpsc::Receiver<u32>,
) {
    // One answer at a time: no pictures queue up.
    let (out, mut drawn) = tokio::sync::mpsc::channel(1);
    let spawned = std::thread::Builder::new()
        .name("pdf".into())
        .spawn(move || {
            // The view closed: nobody waits for `drawn` any more.
            let answers = out.clone();
            let closed = Box::new(move || answers.is_closed());
            let Ok(doc) = (draw.open)(&path, closed) else {
                return;
            };
            let count = doc.page_count();
            if count == 0 || out.blocking_send(Drawn::Opened(count)).is_err() {
                return;
            }
            while let Ok(first) = pages.recv() {
                // Only the page turned to last.
                let page = pages.try_iter().last().unwrap_or(first);
                let rgba = doc.render(page as usize, PAGE_PX);
                if out.blocking_send(Drawn::Page(page, rgba)).is_err() {
                    return;
                }
            }
        });
    if spawned.is_err() {
        return;
    }
    while let Some(answer) = drawn.recv().await {
        if ctx.model.lock().unwrap().pdf.drawn(seq, answer) {
            ctx.publish();
        }
    }
}

/// The file on disk, from the cache else from the source; `None` when it cannot be had or is no
/// PDF (a login page, an error).
async fn fetch<S: SlackSource>(
    ctx: &Ctx<S>,
    disk: &Arc<DiskCache>,
    seq: u64,
    file: &FileRecord,
) -> Option<PathBuf> {
    let name = format!("{}.pdf", hex::encode(Sha256::digest(file.id.as_bytes())));
    let (d, n) = (disk.clone(), name.clone());
    let cached = tokio::task::spawn_blocking(move || d.cached(Pinned::Pdf, seq, &n)).await;
    if let Ok(Some(path)) = cached {
        return Some(path);
    }
    let url = file.url_private_download.as_ref();
    let url = url.or(file.url_private.as_ref())?;
    // Removes the part however this ends; once renamed there is none.
    let guard = PartGuard::new(disk.part(Pinned::Pdf, seq, &name)?);
    let max = (PDF_MAX as usize).min(usize::try_from(disk.cap()).unwrap_or(usize::MAX));
    ctx.source
        .download_media(url, max, false, guard.path())
        .await
        .ok()?;
    let d = disk.clone();
    let kept = tokio::task::spawn_blocking(move || {
        is_pdf(guard.path())
            .then(|| d.keep(Pinned::Pdf, seq, guard.path(), &name))
            .flatten()
    });
    kept.await.ok().flatten()
}

/// `%PDF` within the first 1024 bytes, as readers ask.
fn is_pdf(path: &Path) -> bool {
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(1024).read_to_end(&mut head));
    read.is_ok() && head.windows(4).any(|w| w == b"%PDF")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_answer_is_dropped() {
        let page = |p: u32| {
            Drawn::Page(
                p,
                Ok(Rgba {
                    width: 1,
                    height: 1,
                    pixels: vec![0; 4],
                }),
            )
        };
        let mut pdfs = Pdfs::default();
        let seq = pdfs.replace(Some(PdfView::new("F1".into())));
        assert!(!pdfs.turn(1), "no pages yet");
        assert!(pdfs.drawn(seq, Drawn::Opened(3)));
        assert!(pdfs.drawn(seq, page(0)));
        assert!(pdfs.turn(2));
        assert!(!pdfs.drawn(seq, page(1)), "turned away from");
        let view = pdfs.view().unwrap();
        assert!(view.loading && view.picture.is_some_and(|p| p.page == 0));
        // Another file, or closed: nothing lands.
        let next = pdfs.replace(Some(PdfView::new("F2".into())));
        assert!(!pdfs.drawn(seq, page(0)) && !pdfs.fail(seq));
        assert!(pdfs.close());
        assert!(!pdfs.drawn(next, Drawn::Opened(1)));
        assert_eq!(pdfs.view(), None);
    }

    #[test]
    fn only_the_open_file_is_marked_deleted() {
        let mut pdfs = Pdfs::default();
        assert!(!pdfs.gone("F1"));
        pdfs.replace(Some(PdfView::new("F1".into())));
        assert!(!pdfs.gone("F2"));
        assert!(pdfs.gone("F1"));
        assert!(pdfs.view().unwrap().deleted);
    }
}
