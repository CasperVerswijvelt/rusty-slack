//! Whether the other person of the open DM paused their notifications: one `dnd.info` per
//! opening and reconnect, then `dnd_updated_user`. A failed read shows no pause, says nothing
//! and is tried again when the gateway connects. The notice itself is `crate::dm_notice`.

use super::serve::Ctx;
use crate::dm_notice::Ask;
use crate::source::SlackSource;
use slack_api::DndInfo;
use std::sync::Arc;

/// A conversation is on screen. Reads nothing when it was there already.
pub(crate) fn on_open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let ask = ctx.model.lock().unwrap().follow_dm();
    read(ctx, ask);
}

/// The gateway connected: a change may have been missed.
pub(crate) fn on_connect<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let ask = {
        let mut m = ctx.model.lock().unwrap();
        let m = &mut *m;
        let again = std::mem::replace(&mut m.linked, true);
        m.open.dm_pause.connected(again, &mut m.seqs)
    };
    read(ctx, ask);
}

/// `dnd_updated_user`. Whether the view changed.
pub(crate) fn on_event<S>(ctx: &Ctx<S>, user: &str, info: DndInfo) -> bool {
    let changed = {
        let mut m = ctx.model.lock().unwrap();
        let m = &mut *m;
        m.open.dm_pause.heard(user, info, &mut m.seqs)
    };
    if changed {
        ctx.status_wake.notify_one();
    }
    changed
}

fn read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, ask: Option<Ask>) {
    let Some(ask) = ask else { return };
    let task = ctx.clone();
    ctx.spawn_pending(async move {
        let info = task.source.dnd_info_of(&ask.user).await.ok();
        if (task.model.lock().unwrap().open.dm_pause).answered(&ask, info) {
            task.status_wake.notify_one();
            task.publish();
        }
    });
}
