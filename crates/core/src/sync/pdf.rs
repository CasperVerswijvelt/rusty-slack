//! A PDF for the large view (D13): fetched to the pinned slot of the disk cache, then drawn a
//! page at a time by a child process, which a thread waits on. Both end when the view closes.

use super::serve::Ctx;
use super::text_files::lookup;
use crate::idle::{Busy, counted, counted_blocking};
use crate::media::{DiskCache, PartGuard, Pinned, next_seq};
use crate::pdf::{PAGE_PX, PDF_MAX, PdfDraw, PdfPicture, PdfView, offered};
use crate::source::SlackSource;
use sha2::{Digest, Sha256};
use slack_api::MediaError;
use slack_pdf::{PdfError, Rgba};
use slack_store::FileRecord;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use tokio::task::AbortHandle;

const FAILED: &str = "Can't show this PDF";
const NOT_LOADED: &str = "Couldn't load the file";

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
    /// The drawing thread works on a page the view waits for.
    drawing: Option<Busy>,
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
        self.drawing = None;
        self.seq = next_seq();
        self.view = view;
        self.seq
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
        match self.turn.as_ref().map(|turn| turn.send(page)) {
            Some(Ok(())) => self.drawing = Some(Busy::new()),
            // The drawing thread is gone: no page will come.
            Some(Err(_)) => _ = self.fail(self.seq, false),
            None => {}
        }
        true
    }

    /// `not_loaded`: the file did not arrive, which may go better another time.
    fn fail(&mut self, seq: u64, not_loaded: bool) -> bool {
        let view = self.view.as_mut().filter(|_| self.seq == seq);
        view.map(|v| {
            self.drawing = None;
            v.picture = None;
            v.loading = false;
            v.error = Some(if not_loaded { NOT_LOADED } else { FAILED }.into());
            v.can_retry = not_loaded;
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
                    text: rgba.text,
                });
                view.loading = false;
                view.error = None;
                self.drawing = None;
            }
            Drawn::Page(_, Err(_)) => return self.fail(seq, false),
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
            let got = match disk {
                Some(disk) => fetch(&ctx, &disk, seq, &file).await,
                None => Ok(None),
            };
            let not_loaded = got.is_err();
            if let Ok(Some(path)) = got {
                draw_pages(&ctx, seq, draw, path, pages).await;
            }
            // Still loading: the fetch or the thread failed.
            let mut m = ctx.model.lock().unwrap();
            let waiting = m.pdf.view.as_ref().is_some_and(|v| v.loading);
            if waiting && m.pdf.fail(seq, not_loaded) {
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
    {
        let mut m = ctx.model.lock().unwrap();
        if m.pdf.seq == seq {
            m.pdf.drawing = Some(Busy::new());
        }
    }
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

struct NotLoaded;

/// The file on disk, from the cache else from the source; `None` when it is no PDF (a login
/// page), too large or cannot be kept, `Err` when it did not arrive.
async fn fetch<S: SlackSource>(
    ctx: &Ctx<S>,
    disk: &Arc<DiskCache>,
    seq: u64,
    file: &FileRecord,
) -> Result<Option<PathBuf>, NotLoaded> {
    let name = format!("{}.pdf", hex::encode(Sha256::digest(file.id.as_bytes())));
    let (d, n) = (disk.clone(), name.clone());
    let cached = counted_blocking(move || d.cached(Pinned::Pdf, seq, &n)).await;
    if let Ok(Some(path)) = cached {
        return Ok(Some(path));
    }
    let url = file.url_private_download.as_ref();
    let Some(url) = url.or(file.url_private.as_ref()) else {
        return Ok(None);
    };
    // Removes the part however this ends; once renamed there is none.
    let Some(part) = disk.part(Pinned::Pdf, seq, &name) else {
        return Ok(None);
    };
    let guard = PartGuard::new(part);
    let max = (PDF_MAX as usize).min(usize::try_from(disk.cap()).unwrap_or(usize::MAX));
    let answer = ctx.source.download_media(url, max, false, guard.path());
    match answer.await {
        Ok(_) => {}
        Err(
            MediaError::Http(_)
            | MediaError::Proxy(_)
            | MediaError::Status(_)
            | MediaError::RateLimited { .. }
            | MediaError::TooManyRedirects,
        ) => {
            return Err(NotLoaded);
        }
        Err(_) => return Ok(None),
    }
    let d = disk.clone();
    let kept = tokio::task::spawn_blocking(move || {
        is_pdf(guard.path())
            .then(|| d.keep(Pinned::Pdf, seq, guard.path(), &name))
            .flatten()
    });
    Ok(counted(kept).await.ok().flatten())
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
    fn a_page_turn_without_the_drawing_thread_fails() {
        let mut view = PdfView::new("F1".into());
        view.pages = 2;
        let mut pdfs = Pdfs {
            view: Some(view),
            turn: Some(mpsc::channel().0),
            ..Default::default()
        };
        assert!(pdfs.turn(1));
        let view = pdfs.view().unwrap();
        assert!(!view.loading);
        assert_eq!(view.error.as_deref(), Some(FAILED));
    }
}
