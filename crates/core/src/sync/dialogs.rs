//! The dialogs an app opens: their events, and what the user does in them. Every call goes out
//! once, but for `views.get`, a read.
//!
//! [`Command::SetDialogText`]: The text of field `id` ([`crate::dialogs::view_data::TextField`]) of the open dialog, at
//! each change. An optional field is emptied with an empty text.
//!
//! [`Command::SubmitDialog`]: Submits the dialog with this [`crate::dialogs::view_data::DialogView::key`]. Refused with
//! errors at the fields when they do not fit. Nothing happens when another one is on top.
//!
//! [`Command::CloseDialog`]: Closes the dialog with this `key` (Cancel, Esc), or with `all` every one below it that it
//! belongs to as well (the x). What is typed in it is lost. Nothing happens when another one
//! is on top.

use super::Command;
use super::interact::{ANSWER_WAIT, leave, no_answer, report};
use super::options::REST;
use super::serve::Ctx;
use super::slash::bot;
use crate::dialogs::stack::{Change, Dialogs, Submission};
use crate::interact::uses::now_ms;
use crate::interact::{Choice, ControlId, Stamp};
use crate::realtime_messages::fetch_authors;
use crate::source::SlackSource;
use slack_api::{BlockAction, ClientToken, Error, Result, ViewOpened, ViewUpdated};
use std::sync::Arc;

const NOT_LOADED: &str = "This form could not be loaded.";

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::SetDialogText { id, text, count } => typed(ctx, id, text.0, count),
        Command::EnterDialogText { id } => {
            act(ctx, |d, team, token| d.entered(&id, team, token));
        }
        Command::SubmitDialog { key } => submit(ctx, key),
        Command::CloseDialog { key, all } => close(ctx, key, all),
        _ => {}
    }
}

/// `view_opened`. Whether a dialog shows.
pub(crate) fn opened<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, e: &ViewOpened) -> bool {
    changed(ctx, |m| m.dialogs.opened(e, &mut m.uses.tokens, now_ms()))
}

/// `view_updated`. Whether an open dialog changed.
pub(crate) fn updated<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, e: &ViewUpdated) -> bool {
    changed(ctx, |m| m.dialogs.updated(e))
}

/// Runs an event, and fetches what it leaves out. Nothing while dialogs are off or once the
/// session ended.
fn changed<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    event: impl FnOnce(&mut crate::model::Model) -> Change,
) -> bool {
    let change = {
        let mut m = ctx.model.lock().unwrap();
        if !m.uses.on || *ctx.stop.borrow() {
            return false;
        }
        event(&mut m)
    };
    match change {
        Change::Ignored => return false,
        Change::Shown => {}
        Change::Fetch(id, number) => {
            tokio::spawn(fetch(ctx.clone(), id, number));
        }
    }
    look_up(ctx);
    true
}

async fn fetch<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, id: String, number: u64) {
    let r = ctx.source.view_get(&id).await;
    if let Err(e @ Error::InvalidAuth) = r {
        return ctx.write_failed(e, None);
    }
    let changed = {
        let d = &mut ctx.model.lock().unwrap().dialogs;
        match r {
            Ok(view) => d.loaded(number, view),
            Err(_) => d.load_failed(number, NOT_LOADED),
        }
    };
    if changed {
        ctx.publish();
        look_up(&ctx);
    }
}

/// Looks up the app behind the top dialog and the people preselected in it, when they are not
/// known yet.
fn look_up<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let (app, mut people) = {
        let d = &ctx.model.lock().unwrap().dialogs;
        (d.unknown_app().map(String::from), d.initial_users())
    };
    people.retain(|id| !ctx.model.lock().unwrap().users.contains_key(id));
    if !people.is_empty() {
        tokio::spawn(fetch_authors(ctx.clone(), people));
    }
    let Some(id) = app else { return };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        if let Some(bot) = bot(&ctx, &id).await {
            ctx.model.lock().unwrap().dialogs.app_known(&id, &bot);
            ctx.publish();
        }
    });
}

/// [`Command::UseControl`] of a dialog.
pub(super) fn use_control<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: ControlId,
    stamp: Stamp,
    choice: Choice,
) {
    let used = {
        let m = &mut *ctx.model.lock().unwrap();
        let (team, token) = (m.team_key(), m.uses.token());
        let menu = m.uses.menu.as_ref();
        let used = m
            .dialogs
            .use_control(&id, stamp, &choice, menu, &team, token);
        if let Some(menu) = m.uses.menu.as_mut().filter(|menu| menu.id == id) {
            menu.open = false;
        }
        used
    };
    ctx.publish();
    let Some(used) = used else { return };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = send(&ctx, &used.call).await;
        let free = |number| ctx.model.lock().unwrap().dialogs.free(number);
        let ok = r.is_ok();
        if !ok {
            ctx.model.lock().unwrap().dialogs.not_sent(&id, &choice);
            used.press.map(free);
        }
        report(&ctx, r);
        if let Some(number) = used.press.filter(|_| ok) {
            tokio::time::sleep(ANSWER_WAIT).await;
            if free(number) {
                ctx.publish();
            }
        }
    });
}

/// Sends `call`, once. A session that ended meanwhile sends nothing.
pub(crate) async fn send<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    call: &BlockAction,
) -> Result<()> {
    leave(ctx, &call.client_token)?;
    ctx.source.block_action(call).await
}

/// Sends the call `call` gives, if any.
fn act<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    call: impl FnOnce(&mut Dialogs, &str, ClientToken) -> Option<BlockAction>,
) {
    let call = {
        let m = &mut *ctx.model.lock().unwrap();
        let (team, token) = (m.team_key(), m.uses.token());
        call(&mut m.dialogs, &team, token)
    };
    let Some(call) = call else { return };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = send(&ctx, &call).await;
        if r.is_err() {
            report(&ctx, r);
        }
    });
}

fn typed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: ControlId, text: String, count: u64) {
    let resting = ctx.model.lock().unwrap().dialogs.typed(&id, text, count);
    ctx.publish();
    let Some(number) = resting else { return };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(REST).await;
        act(&ctx, |d, team, token| d.rested(&id, number, team, token));
    });
}

pub(crate) fn submit<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: u64) {
    let submission = {
        let m = &mut *ctx.model.lock().unwrap();
        if m.dialogs.top() != Some(key) {
            return;
        }
        let token = m.uses.token();
        m.dialogs.submit(token)
    };
    ctx.publish();
    // Refused: the view says why.
    let Ok(Submission { number, call }) = submission else {
        return;
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = match leave(&ctx, &call.client_token) {
            Ok(()) => ctx.source.view_submit(&call).await,
            Err(e) => Err(e),
        };
        if let Err(e @ Error::InvalidAuth) = r {
            return ctx.write_failed(e, None);
        }
        let changed = {
            let d = &mut ctx.model.lock().unwrap().dialogs;
            match r {
                Ok(reply) => d.submitted(number, reply),
                Err(e) => d.failed(number, no_answer(&e)),
            }
        };
        if changed {
            ctx.publish();
            look_up(&ctx);
        }
    });
}

fn close<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: u64, all: bool) {
    let call = {
        let m = &mut *ctx.model.lock().unwrap();
        if m.dialogs.top() != Some(key) {
            return;
        }
        let token = m.uses.token();
        m.dialogs.close(all, token)
    };
    ctx.publish();
    look_up(ctx);
    let Some(call) = call else { return };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = match leave(&ctx, &call.client_token) {
            Ok(()) => ctx.source.view_close(&call).await,
            Err(e) => Err(e),
        };
        // The dialog is gone here: only an ended session shows.
        if let Err(e @ Error::InvalidAuth) = r {
            ctx.write_failed(e, None);
        }
    });
}
