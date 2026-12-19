//! The Files view's fetch (D17) and its downloads. Nothing here is cached.

use super::serve::{Ctx, SyncError, user_message};
use super::users::{fetch_users, file_record};
use super::views::after;
use crate::files::{Entry, FILES_PAGE};
use crate::source::SlackSource;
use crate::views::ViewStatus;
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
        let page = ctx.source.files_list(1, FILES_PAGE).await?;
        let people: BTreeSet<String> = page.files.iter().filter_map(|f| f.user.clone()).collect();
        let missing = ctx.known_users(people)?;
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)?;
        Ok::<_, SyncError>(
            page.files
                .into_iter()
                .map(|f| Entry {
                    channel: f.channels.into_iter().chain(f.groups).chain(f.ims).next(),
                    file: file_record(f.file),
                    user: f.user,
                    created: f.created,
                })
                .collect::<Vec<_>>(),
        )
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

/// [`super::Command::DownloadViewFile`]: the file record comes from the loaded Files list
/// (its file is on no loaded message).
pub(super) fn download<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    let file = ctx.model.lock().unwrap().views.files.file(&id).cloned();
    crate::media::download_file(ctx, id, file);
}
