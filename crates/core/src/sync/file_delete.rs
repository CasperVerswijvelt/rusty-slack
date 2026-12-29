//! Deleting your own file, and files that were deleted.

use super::serve::{Ctx, SyncError};
use crate::source::SlackSource;
use std::sync::Arc;

/// [`super::FilesCommand::Delete`]: hides the file at once, and shows it again when Slack
/// refuses.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    if !ctx.model.lock().unwrap().deleting_file(&id) {
        return;
    }
    // Now, as the file hides now.
    crate::media::lose_clip(ctx, |k| k.file_id == id);
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match ctx.source.delete_file(&id).await {
            Err(e) if !already_gone(&e) => {
                let kept = ctx.model.lock().unwrap().file_kept(&id);
                ctx.write_failed(e, kept.then_some("Couldn't delete the file. Try again."));
            }
            _ => match gone(&ctx, &id) {
                Ok(_) => ctx.publish(),
                Err(e) => ctx.fail(e),
            },
        }
    });
}

/// Slack no longer has the file.
pub(super) fn already_gone(e: &slack_api::Error) -> bool {
    matches!(e, slack_api::Error::Slack { code }
        if matches!(code.as_str(), "file_not_found" | "file_deleted"))
}

/// File `id` was deleted: it leaves the model and the cache. False when that was known.
pub(crate) fn gone<S>(ctx: &Ctx<S>, id: &str) -> Result<bool, SyncError> {
    let clip = crate::media::lose_clip(ctx, |k| k.file_id == id);
    let new = ctx.model.lock().unwrap().file_gone(id);
    if new {
        ctx.store.lock().unwrap().drop_file(id)?;
    }
    Ok(new || clip)
}
