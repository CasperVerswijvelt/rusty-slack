//! [`FilesCommand::EditPending`] and [`FilesCommand::MovePending`]. Slack takes a description
//! only when an upload starts, so a changed one uploads its file again.
//!
//! [`FilesCommand::EditPending`]: super::FilesCommand::EditPending
//! [`FilesCommand::MovePending`]: super::FilesCommand::MovePending

use super::recording::NO_CONVERSATION;
use super::serve::Ctx;
use super::uploads::begin;
use crate::arrange::{Side, moved};
use crate::drafts::split_composer_key;
use crate::file_edit::{description_of, description_problem, title_of};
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
    let Some(key) = m.uploads.strip_of(local_id) else {
        // Removed or sent meanwhile.
        return Ok(());
    };
    let archived = m.refuses_sends(split_composer_key(&key).0);
    let fixed = m.uploads.fixed(&key);
    let Some(f) = m.uploads.file_mut(&key, local_id) else {
        return Ok(());
    };
    if !f.can_edit(fixed) {
        return Err("This file is already on its way and can't be changed");
    }
    let alt = description_of(description).filter(|_| f.describable());
    if alt != f.alt {
        if let Some(problem) = description_problem(description) {
            return Err(problem);
        }
        // No bytes go up.
        if archived {
            return Err(NO_CONVERSATION);
        }
        f.alt = alt;
        begin(ctx, f);
    }
    f.title = title_of(&f.name, title);
    drop(m);
    keep(ctx, &[&key], None);
    Ok(())
}

pub(super) fn shift<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    local_id: u64,
    anchor: u64,
    side: Side,
) {
    let key = {
        let mut m = ctx.model.lock().unwrap();
        let Some(key) = m.uploads.strip_of(local_id) else {
            return;
        };
        if m.uploads.fixed(&key) {
            return;
        }
        let Some(c) = m.uploads.composers.get_mut(&key) else {
            return;
        };
        let ids: Vec<u64> = c.files.iter().map(|f| f.local_id).collect();
        let order = moved(&ids, &local_id, &anchor, side);
        c.files
            .sort_by_key(|f| order.iter().position(|id| *id == f.local_id));
        key
    };
    keep(ctx, &[&key], None);
    ctx.publish();
}
