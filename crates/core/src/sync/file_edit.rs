//! [`FilesCommand::EditPending`] and [`FilesCommand::MovePending`]. Slack takes a description
//! only when an upload starts, so a changed one uploads its file again.
//!
//! [`FilesCommand::EditPending`]: super::FilesCommand::EditPending
//! [`FilesCommand::MovePending`]: super::FilesCommand::MovePending

use super::recording::NO_CONVERSATION;
use super::serve::Ctx;
use super::uploads::begin;
use crate::arrange::Side;
use crate::drafts::split_composer_key;
use crate::source::SlackSource;
use crate::unsent::files::keep;
use std::sync::Arc;

pub(super) fn edit<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    local_id: u64,
    title: &str,
    description: &str,
) {
    match apply(ctx, local_id, title, description) {
        Ok(()) => ctx.publish(),
        Err(why) => ctx.toast(why, None),
    }
}

/// One lock for the check, the change and the new upload: a waiting send never posts the file
/// with its old description in between.
fn apply<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    local_id: u64,
    title: &str,
    description: &str,
) -> Result<(), &'static str> {
    let mut m = ctx.model.lock().unwrap();
    let archived = (m.uploads.strip_of(local_id))
        .is_some_and(|key| m.refuses_sends(split_composer_key(&key).0));
    // No bytes go up.
    let closed = archived.then_some(NO_CONVERSATION);
    let Some(edited) = m.uploads.edit(local_id, title, description, closed)? else {
        return Ok(());
    };
    if edited.upload
        && let Some(f) = m.uploads.file_mut(&edited.key, local_id)
    {
        begin(ctx, f);
    }
    drop(m);
    keep(ctx, &[&edited.key], None);
    Ok(())
}

pub(super) fn shift<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    local_id: u64,
    anchor: u64,
    side: Side,
) {
    let key = (ctx.model.lock().unwrap().uploads).shift(local_id, anchor, side);
    if let Some(key) = key {
        keep(ctx, &[&key], None);
        ctx.publish();
    }
}
