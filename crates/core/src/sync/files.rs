//! The Files view's fetch (D17) and its downloads. Nothing here is cached.

use super::FilesCommand;
use super::serve::{Ctx, SyncError, user_message};
use super::users::fetch_users;
use super::views::after;
use crate::files::{Entry, FILES_PAGE};
use crate::source::SlackSource;
use crate::views::ViewStatus;
use slack_api::FilesQuery;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Loads the newest files; loaded ones stay shown meanwhile.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let f = &mut m.views.files;
        f.seq += 1;
        if f.entries.is_empty() {
            f.state = ViewStatus::Loading;
        }
        f.seq
    };
    tokio::spawn(load(ctx.clone(), seq));
}

async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, seq: u64) {
    let r = async {
        let query = FilesQuery {
            page: 1,
            count: FILES_PAGE,
            ..FilesQuery::default()
        };
        let page = ctx.source.files_list(&query).await?;
        let people: BTreeSet<String> = page.files.iter().filter_map(|f| f.user.clone()).collect();
        let missing = ctx.known_users(people)?;
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)?;
        Ok::<_, SyncError>(page.files.into_iter().map(Entry::from).collect::<Vec<_>>())
    }
    .await;
    let err = {
        let mut m = ctx.model.lock().unwrap();
        let f = &mut m.views.files;
        if f.seq != seq {
            return;
        }
        let err = match r {
            Ok(entries) => {
                f.entries = entries;
                f.state = ViewStatus::Ready;
                None
            }
            Err(e) => {
                f.state = ViewStatus::Error(user_message(&e));
                Some(e)
            }
        };
        m.views.touch();
        err
    };
    after(&ctx, err);
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: FilesCommand) {
    match cmd {
        FilesCommand::Download {
            channel,
            ts,
            file_id,
        } => crate::media::download(ctx, channel, ts, file_id),
        FilesCommand::OpenDownload { file_id, reveal } => {
            crate::media::open_download(ctx, file_id, reveal)
        }
        FilesCommand::DownloadViewFile { id } => download(ctx, id),
    }
}

/// [`FilesCommand::DownloadViewFile`]: the file record comes from the loaded Files list
/// or the open search (its file is on no loaded message).
fn download<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let file = {
        let m = ctx.model.lock().unwrap();
        let found = || m.search.as_ref()?.file(&id);
        m.views.files.file(&id).or_else(found).cloned()
    };
    crate::media::download_file(ctx, id, file);
}
