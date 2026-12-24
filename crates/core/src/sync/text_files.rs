//! Fetching text files, to expand one in a message or to show it in the large view (D10 to
//! D12). Nothing is cached, and nothing is fetched by itself.

use super::serve::Ctx;
use crate::media::find_file;
use crate::model::Model;
use crate::source::SlackSource;
use crate::text_files::{Lines, TEXT_MAX, TextDoc, TextLoad, is_html_file, preview};
use slack_api::{MediaError, is_html};
use slack_store::FileRecord;
use std::sync::Arc;

const FAILED: &str = "Couldn't load the file";
const TOO_LARGE: &str = "The file is too large to show here";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextFilesCommand {
    /// Shows up to 100 lines of file `file_id` of loaded message `ts`, where its row offers
    /// it ([`crate::TextPreview::more_label`]). At most 20 files stay expanded.
    Expand {
        channel: String,
        ts: String,
        file_id: String,
    },
    /// Back to the preview, also while it loads.
    Fold { file_id: String },
    /// Fetches the file for the large view ([`crate::ViewState::text_view`]). `message` is
    /// the (channel, ts) it was clicked on; `None` from a list of files.
    Open {
        file_id: String,
        message: Option<(String, String)>,
    },
    /// The large view closed: the document is dropped.
    Close,
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: TextFilesCommand) {
    let changed = match cmd {
        TextFilesCommand::Expand {
            channel,
            ts,
            file_id,
        } => expand(ctx, &channel, &ts, file_id),
        TextFilesCommand::Fold { file_id } => {
            let mut m = ctx.model.lock().unwrap();
            let folded = m.texts.fold(&file_id);
            redraw(&mut m, &file_id);
            folded
        }
        TextFilesCommand::Open { file_id, message } => open(ctx, file_id, message),
        TextFilesCommand::Close => ctx.model.lock().unwrap().texts.close(),
    };
    if changed {
        ctx.publish();
    }
}

/// Builds the rows that show file `id` again.
fn redraw(m: &mut Model, id: &str) {
    let thread = m.thread.as_mut().map(|t| &mut t.messages);
    for msgs in std::iter::once(&mut m.messages).chain(thread) {
        let shows: Vec<String> = msgs
            .iter()
            .filter(|msg| msg.files.iter().any(|f| f.id == id))
            .map(|msg| msg.ts.clone())
            .collect();
        for ts in shows {
            msgs.redraw(&ts);
        }
    }
}

fn expand<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    ts: &str,
    id: String,
) -> bool {
    let offered = |f: &FileRecord| preview(f).is_some_and(|p| p.more_label.is_some());
    let Some(file) = find_file(ctx, channel, ts, &id).filter(offered) else {
        return false;
    };
    let mut m = ctx.model.lock().unwrap();
    let Some((seq, evicted)) = m.texts.expand(&id) else {
        return false;
    };
    for changed in evicted.iter().chain([&id]) {
        redraw(&mut m, changed);
    }
    drop(m);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let state = match fetch(&ctx, &file).await {
            Ok(doc) => Lines::Ready {
                lines: doc.shown_lines(),
                total: doc.line_count(),
            },
            Err(why) => Lines::Failed(why.into()),
        };
        let mut m = ctx.model.lock().unwrap();
        if !m.texts.expanded_as(seq, state) {
            return;
        }
        redraw(&mut m, &id);
        drop(m);
        ctx.publish();
    });
    true
}

/// The record of file `id`, from the message it was clicked on, else from a loaded list or
/// message.
fn lookup<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: &str,
    message: Option<(String, String)>,
) -> Option<FileRecord> {
    if let Some((channel, ts)) = message {
        return find_file(ctx, &channel, &ts, id);
    }
    let m = ctx.model.lock().unwrap();
    let listed = || m.search.as_ref()?.file(id);
    let in_thread = || m.thread.as_ref().map(|t| &*t.messages);
    let loaded = || {
        let msgs = m.messages.iter().chain(in_thread().into_iter().flatten());
        msgs.flat_map(|msg| &msg.files).find(|f| f.id == id)
    };
    let found = m.views.files.file(id).or_else(listed).or_else(loaded);
    found.cloned()
}

fn open<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: String,
    message: Option<(String, String)>,
) -> bool {
    let Some(file) = lookup(ctx, &id, message) else {
        return false;
    };
    if !preview(&file).is_some_and(|p| p.open) {
        return false;
    }
    let name = crate::view::file_row(&file).name;
    let seq = ctx.model.lock().unwrap().texts.open(id, name);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let load = match fetch(&ctx, &file).await {
            Ok(doc) => TextLoad::Ready(Arc::new(doc)),
            Err(why) => TextLoad::Failed(why.into()),
        };
        if ctx.model.lock().unwrap().texts.loaded(seq, load) {
            ctx.publish();
        }
    });
    true
}

/// The file, decoded and split. A web page for a file of another type is Slack's sign-in
/// page or an error: neither shown nor kept.
async fn fetch<S: SlackSource>(ctx: &Ctx<S>, file: &FileRecord) -> Result<TextDoc, &'static str> {
    let url = file.url_private_download.as_ref();
    let url = url.or(file.url_private.as_ref()).ok_or(FAILED)?;
    let media = match ctx.source.get_media(url, TEXT_MAX as usize).await {
        Ok(media) => media,
        Err(MediaError::TooLarge { .. }) => return Err(TOO_LARGE),
        Err(_) => return Err(FAILED),
    };
    if media.bytes.len() as u64 > TEXT_MAX {
        return Err(TOO_LARGE);
    }
    if is_html(media.content_type.as_deref()) && !is_html_file(file) {
        return Err(FAILED);
    }
    tokio::task::spawn_blocking(move || TextDoc::read(media.bytes))
        .await
        .map_err(|_| FAILED)
}
