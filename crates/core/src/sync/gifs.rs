//! The GIF picker: its searches, and the GIFs a composer sends.

use super::Command;
use super::outgoing::send_local;
use super::serve::Ctx;
use crate::compose::Outgoing;
use crate::drafts::composer_key;
use crate::gifs::{GifResults, GifStatus, tiles};
use crate::richtext::Doc;
use crate::source::SlackSource;
use crate::uploads::{MIXED, PendingGif};
use std::sync::Arc;
use std::time::Duration;

/// How long typing must rest before a search goes out, as in the web client.
pub(super) const SEARCH_DELAY: Duration = Duration::from_millis(360);

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::SearchGifs { query } => search(ctx, query.trim().to_string()),
        Command::StopGifSearch => {
            {
                let mut m = ctx.model.lock().unwrap();
                let shown = m.gifs.as_ref();
                if shown.is_none_or(|r| r.status != GifStatus::Loading) {
                    return;
                }
                m.gif_seq += 1;
                m.gifs = None;
            }
            ctx.publish();
        }
        Command::AttachGif { key, tile } => {
            {
                let mut m = ctx.model.lock().unwrap();
                let c = m.uploads.composers.get(&key);
                if c.is_some_and(|c| !c.files.is_empty()) {
                    drop(m);
                    return ctx.toast(MIXED, None);
                }
                let local_id = m.uploads.next_id();
                let c = m.uploads.composers.entry(key).or_default();
                c.gifs.push(PendingGif { local_id, tile });
            }
            ctx.publish();
        }
        _ => {}
    }
}

/// Reads at each sync whether the workspace has the picker on; a failure keeps what is held.
pub(super) async fn refresh_allowed<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    team: String,
    grid: bool,
) {
    let Ok(allowed) = ctx.source.gif_picker_allowed(&team, grid).await else {
        return;
    };
    let was = std::mem::replace(&mut ctx.model.lock().unwrap().gifs_allowed, allowed);
    if was != allowed {
        ctx.publish();
    }
}

/// Shows `query` as loading, then its answer unless another search started since.
fn search<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, query: String) {
    let mut results = GifResults {
        query,
        status: GifStatus::Loading,
        tiles: Vec::new(),
    };
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        m.gif_seq += 1;
        m.gifs = Some(Arc::new(results.clone()));
        m.gif_seq
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        if !results.query.is_empty() {
            tokio::time::sleep(SEARCH_DELAY).await;
            if ctx.model.lock().unwrap().gif_seq != seq {
                return;
            }
        }
        match ctx.source.gifs(&results.query).await {
            Ok(gifs) => {
                results.status = GifStatus::Ready;
                results.tiles = tiles(gifs);
            }
            Err(_) => results.status = GifStatus::Failed,
        }
        {
            let mut m = ctx.model.lock().unwrap();
            if m.gif_seq != seq {
                return;
            }
            m.gifs = Some(Arc::new(results));
        }
        ctx.publish();
    });
}

/// A Send of a composer with GIFs: they leave it and go with `out`, which may be blank. False
/// when it has none.
pub(super) fn send<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    thread_ts: Option<String>,
    out: &Outgoing,
    broadcast: bool,
) -> bool {
    let key = composer_key(channel, thread_ts.as_deref());
    let gifs = {
        let mut m = ctx.model.lock().unwrap();
        let Some(c) = m.uploads.composers.get_mut(&key) else {
            return false;
        };
        let gifs = std::mem::take(&mut c.gifs);
        m.uploads.tidy(&key);
        gifs
    };
    if gifs.is_empty() {
        return false;
    }
    // GIFs go with blocks only, so typed text becomes a document.
    let doc = match out {
        Outgoing::Doc(doc) => doc.clone(),
        Outgoing::Text(_) => {
            let custom = ctx.model.lock().unwrap().emoji.clone();
            Doc::from_mrkdwn(&out.wire_text(&custom).unwrap_or_default())
        }
    };
    let draft = ctx.drafts.lock().unwrap().generation(&key);
    let gifs = gifs.into_iter().map(|g| g.tile.gif).collect();
    let out = Outgoing::Doc(doc);
    send_local(
        ctx,
        channel.to_string(),
        thread_ts,
        out,
        broadcast,
        Some(draft),
        gifs,
    );
    true
}
