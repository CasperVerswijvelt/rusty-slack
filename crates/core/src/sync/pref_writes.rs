//! Writes of what [`LocalChanges`](crate::model::LocalChanges) guards. They go to Slack one
//! after another in the order made, so the last one wins there too.

use super::SORT_PREF;
use super::serve::Ctx;
use crate::model::Change;
use crate::source::SlackSource;
use crate::vip::VIP_PREF;
use std::sync::Arc;

/// Makes `call` once the writes before it are answered.
pub(super) async fn in_turn<S, T>(
    ctx: &Ctx<S>,
    call: impl Future<Output = slack_api::Result<T>>,
) -> slack_api::Result<T> {
    let _turn = ctx.pref_turn.lock().await;
    // Signed out while it waited: Slack is not called any more.
    let stopped = *ctx.stop.borrow();
    match stopped {
        true => Err(slack_api::Error::Unsupported),
        false => call.await,
    }
}

/// Sends the change shown as `id` with `call`, in turn. Every change shown needs it, or it
/// stays on its way.
pub(super) async fn send<S, T>(
    ctx: &Ctx<S>,
    id: u64,
    call: impl Future<Output = slack_api::Result<T>>,
) -> slack_api::Result<T> {
    let r = in_turn(ctx, call).await;
    ctx.model.lock().unwrap().settle_change(id, r.is_ok());
    r
}

/// Shows `change` at once. The future sends it with `call`; a refusal shows what Slack has
/// again, with the toast `refused`. It answers whether Slack took it, and must be run.
pub(super) fn write<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    change: Change,
    refused: &'static str,
    call: impl Future<Output = slack_api::Result<()>> + Send + 'static,
) -> impl Future<Output = bool> + Send + 'static {
    show(ctx, change, Some(refused), |ctx, id| async move {
        send(&ctx, id, call).await
    })
}

/// [`write`] with `answer` to send and settle the change, and no toast without `refused`.
pub(super) fn show<S: SlackSource + 'static, A>(
    ctx: &Arc<Ctx<S>>,
    change: Change,
    refused: Option<&'static str>,
    answer: impl FnOnce(Arc<Ctx<S>>, u64) -> A + Send + 'static,
) -> impl Future<Output = bool> + Send + 'static
where
    A: Future<Output = slack_api::Result<()>> + Send,
{
    let id = ctx.model.lock().unwrap().change(change);
    let _ = store_shown(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    async move {
        let Err(e) = answer(ctx.clone(), id).await else {
            return true;
        };
        let _ = store_shown(&ctx);
        ctx.write_failed(e, refused);
        false
    }
}

/// Keeps the shown mutes, sort and VIPs for the next start. A cache that cannot be written only
/// loses them until the next sync.
pub(crate) fn store_shown<S>(ctx: &Ctx<S>) -> slack_store::Result<()> {
    let m = ctx.model.lock().unwrap();
    let store = ctx.store.lock().unwrap();
    store.replace_muted(&m.muted_ids())?;
    store.set_pref(SORT_PREF, m.layout.sort.pref())?;
    store.set_pref(VIP_PREF, &m.vip.users.join(","))
}
