//! Using a control of an app's message: one call per use, and what the control does until the
//! app answers.
//!
//! [`Command::UseControl`]: Uses a control. One of a dialog ([`ViewState::dialog`]) keeps its `choice` for the submit;
//! it goes to the app at once only when the app asked for that, and a failure then leaves the
//! choice and shows a toast.
//!
//! One of an app's message in the channel list or the thread pane: `choice` goes to
//! the app, once. `id` and `stamp` are of the [`crate::interact::control::Control`] it was
//! made on, and its `confirm` is asked before this is sent. Nothing happens while another use
//! of the message is on its way, when the control changed since, or when it has this choice
//! already. A failure puts the earlier choice back and shows a toast.

use super::serve::Ctx;
use crate::interact::action::{action_json, legacy_payload, message_state};
use crate::interact::uses::{drawn, same_choice};
use crate::interact::{Choice, ControlId, Field, Place, Stamp};
use crate::model::Model;
use crate::source::SlackSource;
use slack_api::{
    AppRef, AttachmentAction, BlockAction, ClientToken, Container, ElementValue, Error, Result,
};
use slack_store::ElementRecord;
use std::sync::Arc;
use tokio::time::Duration;

/// Off: the controls of app messages stay disabled, and nothing is sent. The live check of the
/// request shapes (`docs/live-testing.md`) comes first.
pub const APP_ACTIONS_AVAILABLE: bool = false;

/// How long a button waits for the app's answer after Slack took a press.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(5);

/// What a use sends, but for its client token.
pub(super) enum Call {
    Block {
        app: AppRef,
        container: Container,
        action: ElementValue,
        state: ElementValue,
    },
    Legacy {
        app: AppRef,
        bot_user_id: Option<String>,
        payload: ElementValue,
    },
}

/// The call with `token` leaves now: called right before it does. Fails when the session ended
/// meanwhile: nothing is sent then.
pub(super) fn leave<S>(ctx: &Ctx<S>, token: &ClientToken) -> Result<()> {
    if *ctx.stop.borrow() {
        return Err(Error::InvalidAuth);
    }
    ctx.model.lock().unwrap().uses.sent(token);
    Ok(())
}

/// Sends `call`, once. A session that ended meanwhile sends nothing.
pub(super) async fn send<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, call: Call) -> Result<()> {
    let client_token = ctx.model.lock().unwrap().uses.token();
    leave(ctx, &client_token)?;
    match call {
        Call::Block {
            app,
            container,
            action,
            state,
        } => {
            let action = BlockAction {
                app,
                container,
                action,
                state,
                client_token,
            };
            ctx.source.block_action(&action).await
        }
        Call::Legacy {
            app,
            bot_user_id,
            payload,
        } => {
            let action = AttachmentAction {
                bot_id: app.bot_id,
                bot_user_id,
                app_id: app.app_id,
                payload,
                client_token,
            };
            ctx.source.attachment_action(&action).await
        }
    }
}

/// Publishes how a use went: a failure says whether the app may have got it.
pub(super) fn report<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, r: Result<()>) {
    match r {
        Ok(()) => ctx.publish(),
        Err(e @ Error::InvalidAuth) => ctx.write_failed(e, None),
        Err(e) => ctx.toast(no_answer(&e), None),
    }
}

/// Why a call to an app did not work.
pub(super) fn no_answer(e: &Error) -> &'static str {
    if e.may_have_run() {
        "No answer yet. The app may still have run this"
    } else {
        "The app didn't respond"
    }
}

/// [`crate::Command::UseControl`].
pub(super) fn use_control<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: ControlId,
    stamp: Stamp,
    choice: Choice,
) {
    let Place::Message { conversation, ts } = id.place.clone() else {
        return super::dialogs::use_control(ctx, id, stamp, choice);
    };
    let started = {
        let mut m = ctx.model.lock().unwrap();
        if !m.uses.on {
            return;
        }
        let started = begin(&mut m, &id, stamp, choice);
        if let Some(menu) = m.uses.menu.as_mut().filter(|menu| menu.id == id) {
            menu.open = false;
        }
        // Also when refused: the row then shows what is there.
        m.redraw(&conversation, &ts);
        started
    };
    ctx.publish();
    let Some((seq, call, wait)) = started else {
        return;
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = send(&ctx, call).await;
        let waiting = {
            let mut m = ctx.model.lock().unwrap();
            let waiting = m.uses.answered(&conversation, &ts, seq, r.is_ok(), wait);
            m.redraw(&conversation, &ts);
            waiting
        };
        report(&ctx, r);
        if !waiting {
            return;
        }
        tokio::time::sleep(ANSWER_WAIT).await;
        let freed = {
            let mut m = ctx.model.lock().unwrap();
            let freed = m.uses.free(&conversation, &ts, seq);
            if freed {
                m.redraw(&conversation, &ts);
            }
            freed
        };
        if freed {
            ctx.publish();
        }
    });
}

/// Takes the choice over and makes its call, with the number of the use and whether the control
/// waits for the app's edit. `None` when nothing is to be sent: a use of this message is on its
/// way, the control changed since it was drawn, or it has this choice already.
fn begin(m: &mut Model, id: &ControlId, stamp: Stamp, choice: Choice) -> Option<(u64, Call, bool)> {
    let Place::Message { conversation, ts } = &id.place else {
        return None;
    };
    let rec = m
        .copies(conversation, ts)
        .find(|rec| drawn(rec, id, stamp).is_some())?
        .clone();
    if m.uses.busy(&rec) {
        return None;
    }
    let e = drawn(&rec, id, stamp)?;
    let mut held = m.uses.held(&rec).cloned().unwrap_or_default();
    let mut found = Default::default();
    let stateful = matches!(
        e,
        ElementRecord::Select(_) | ElementRecord::Choices(_) | ElementRecord::Picker(_)
    );
    if stateful {
        let h = held.entry(id.clone()).or_default();
        let now = h.choice.clone().or_else(|| Field::Element(e).initial());
        if same_choice(now.as_ref(), Some(&choice)) {
            return None;
        }
        h.choice = Some(choice.clone());
        if let Some(menu) = &m.uses.menu
            && (&menu.id, menu.stamp) == (id, stamp)
        {
            menu.hand_over(h);
        }
        h.tidy();
        found = h.found.clone();
    }
    let app = m.app_of(&rec, id.attachment)?;
    let call = if e.info()?.legacy.is_some() {
        let author = rec
            .user
            .clone()
            .filter(|_| rec.bot_id.as_ref() == Some(&app.bot_id));
        Call::Legacy {
            bot_user_id: author.filter(|u| m.users.get(u).is_some_and(|u| u.is_bot)),
            app,
            payload: legacy_payload(&rec, e, &choice, &found)?,
        }
    } else {
        Call::Block {
            app,
            container: id.container(),
            action: action_json(Field::Element(e), &choice, &found)?,
            state: message_state(&rec, id, &held)?,
        }
    };
    Some((m.uses.begin(&rec, id, held), call, !stateful))
}
