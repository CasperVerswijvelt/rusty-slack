//! Your own presence: `users.setPresence`, and `users.getPresence` at every connect. What is
//! shown meanwhile is [`crate::presence::Own`].

use super::serve::Ctx;
use crate::presence;
use crate::source::SlackSource;
use slack_api::Presence;
use std::future::Future;
use std::sync::Arc;

const REFUSED: &str = "Couldn't change your availability. Try again.";

/// Sets you as away or active: shown at once, put back when Slack refuses. The caller shows the
/// error; a change that a later one overtook has none. `None` while you are unknown.
pub(super) fn set<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    away: bool,
) -> Option<impl Future<Output = slack_api::Result<()>> + use<S>> {
    let (answer, start) = {
        let mut m = ctx.model.lock().unwrap();
        m.self_id.as_ref()?;
        presence::want(&mut m, away)
    };
    ctx.publish();
    if start {
        tokio::spawn(send(ctx.clone()));
    }
    Some(async move { answer.await.unwrap_or(Ok(())) })
}

/// [`set`] for the menu.
pub(super) fn set_or_toast<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, away: bool) {
    let Some(call) = set(ctx, away) else { return };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        if let Err(e) = call.await {
            ctx.write_failed(e, Some(REFUSED));
        }
    });
}

/// Sends what is wanted, one call at a time, until Slack answered the last of it.
async fn send<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    loop {
        let next = presence::next_write(&ctx.model.lock().unwrap());
        let Some(write) = next else { return };
        let r = ctx.source.set_presence(write.0).await;
        let asked = presence::write_done(&mut ctx.model.lock().unwrap(), write, r.is_ok());
        if let Some(asked) = asked {
            ctx.publish();
            let _ = asked.send(r);
            return;
        }
    }
}

/// `presence_change`; returns whether the view changed. You active while away by hand is read
/// again, since another client may have set you active.
pub(crate) fn reported<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    users: &[String],
    p: Presence,
) -> bool {
    let (changed, ask) = {
        let mut m = ctx.model.lock().unwrap();
        let changed = presence::set(&mut m, users, p);
        (changed, presence::asks_read(&m, users, p))
    };
    if ask {
        read(ctx);
    }
    changed
}

/// Reads whether you are away by hand, which another client may have changed. A failure keeps
/// what is held.
pub(crate) fn read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let ctx = ctx.clone();
    let mut began = presence::read_began(&mut ctx.model.lock().unwrap());
    tokio::spawn(async move {
        loop {
            let own = ctx.source.users_get_presence().await.ok();
            let (changed, again) = {
                let mut m = ctx.model.lock().unwrap();
                let (changed, again) = presence::read_done(&mut m, began, own);
                if again {
                    began = presence::read_began(&mut m);
                }
                (changed, again)
            };
            if changed {
                ctx.publish();
            }
            if !again {
                return;
            }
        }
    });
}
