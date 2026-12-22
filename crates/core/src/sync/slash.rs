//! Running slash commands (T6): the built-ins with documented calls, the rest through
//! `chat.command`; their replies and errors as ephemeral rows (D6, D7).

use super::serve::{Ctx, send_outgoing};
use super::{Command, channels, dnd, mute, status};
use crate::compose::{Outgoing, new_client_msg_id};
use crate::slash::{PlanCtx, PresenceChange, SLACKBOT, SlashAction, command_error, parse, plan};
use crate::source::SlackSource;
use crate::status::ClearAfter;
use slack_api::Presence;
use std::sync::Arc;

/// Where a command ran, for its feedback.
struct Place {
    conversation: String,
    thread: Option<String>,
    /// The command as typed.
    disp: String,
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::RunSlash {
            conversation,
            thread,
            doc,
        } => run(ctx, conversation, thread, &doc),
        Command::DismissEphemeral(id) if ctx.model.lock().unwrap().slash.dismiss(id) => {
            ctx.publish();
        }
        _ => {}
    }
}

/// Reads the command list at each sync; a failure keeps the list held.
pub(crate) async fn refresh_commands<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let Ok(list) = ctx.source.app_commands().await else {
        return;
    };
    let changed = {
        let mut m = ctx.model.lock().unwrap();
        let changed = m.slash.commands != list;
        if changed {
            m.slash.commands = list;
            m.slash.commands_gen += 1;
        }
        changed
    };
    if changed {
        ctx.publish();
    }
}

fn run<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: String,
    thread: Option<String>,
    doc: &crate::Doc,
) {
    if !ctx.has_conversation(&conversation) {
        return;
    }
    let Some(input) = parse(doc) else {
        return;
    };
    let action = {
        let mut m = ctx.model.lock().unwrap();
        m.slash.drop_feedback(&conversation);
        let me = m.self_id.clone();
        let pctx = PlanCtx {
            conversation: &conversation,
            thread: thread.as_deref(),
            commands: &m.slash.commands,
            self_away: me
                .as_deref()
                .is_some_and(|me| m.presence.get(me) == Some(&Presence::Away)),
            muted: &m.muted_ids(),
            recent_unknown: &m.slash.recent_unknown(&conversation),
        };
        plan(&input, &pctx)
    };
    // The earlier feedback is gone, whatever this command shows.
    ctx.publish();
    let place = Place {
        conversation,
        thread,
        disp: input.disp,
    };
    execute(ctx, place, action);
}

fn execute<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, at: Place, action: SlashAction) {
    let c = ctx.clone();
    match action {
        SlashAction::Error(text) => feedback(ctx, &at, text),
        SlashAction::Me(text) => {
            tokio::spawn(async move {
                let r = c.source.me_message(&at.conversation, &text).await;
                done(&c, &at, r.map(drop));
            });
        }
        SlashAction::PostDoc(doc) => {
            send_outgoing(ctx, at.conversation, at.thread, Outgoing::Doc(doc), false)
        }
        SlashAction::OpenStatus => {
            ctx.model.lock().unwrap().slash.open_status_seq += 1;
            ctx.publish();
        }
        SlashAction::ClearStatus => status::handle(ctx, Command::ClearStatus),
        SlashAction::SetStatus { emoji, text } => status::handle(
            ctx,
            Command::SetStatus {
                text,
                emoji,
                clear: ClearAfter::Never,
            },
        ),
        SlashAction::Presence(change) => presence(ctx, at, change),
        SlashAction::DndSnooze(minutes) => {
            let until = crate::saved::now_secs() + i64::from(minutes) * 60;
            let call = dnd::snooze(ctx, until);
            tokio::spawn(async move { done(&c, &at, call.await) });
        }
        SlashAction::DndOff => {
            let call = dnd::end_snooze(ctx);
            tokio::spawn(async move { done(&c, &at, call.await) });
        }
        SlashAction::Mute { channel, muted } => mute::set_muted(ctx, &channel, muted),
        SlashAction::Leave(channel) => channels::handle(ctx, Command::Leave { channel }),
        SlashAction::Invite { channel, users } => {
            tokio::spawn(async move {
                let r = c.source.conversation_invite(&channel, &users).await;
                done(&c, &at, r);
            });
        }
        SlashAction::Topic { channel, text } => {
            tokio::spawn(async move {
                let r = c.source.set_topic(&channel, &text).await;
                done(&c, &at, r);
            });
        }
        SlashAction::Remote {
            command,
            disp: _,
            args,
        } => {
            tokio::spawn(remote(c, at, command, args));
        }
    }
}

/// `/away`: shown at once, put back when Slack refuses.
fn presence<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, at: Place, change: PresenceChange) {
    let away = change == PresenceChange::Away;
    let (me, prev) = {
        let mut m = ctx.model.lock().unwrap();
        let Some(me) = m.self_id.clone() else {
            return;
        };
        let prev = m.presence.get(&me).copied();
        crate::presence::set_self(
            &mut m,
            if away {
                Presence::Away
            } else {
                Presence::Active
            },
        );
        (me, prev)
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let r = ctx.source.set_presence(away).await;
        if r.is_err() {
            let mut m = ctx.model.lock().unwrap();
            match prev {
                Some(p) => drop(crate::presence::set(&mut m, &[me], p)),
                None => {
                    m.presence.remove(&me);
                    m.presence_gen += 1;
                }
            }
        }
        done(&ctx, &at, r);
    });
}

/// `chat.command`: its response, or its error, as feedback.
async fn remote<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    at: Place,
    command: String,
    args: crate::Doc,
) {
    let blocks = {
        let m = ctx.model.lock().unwrap();
        (!args.is_empty()).then(|| args.to_blocks_verbatim(&m.emoji))
    };
    // A fresh UUID per run: a modal the app opens is matched to it.
    let token = new_client_msg_id();
    let reply = ctx
        .source
        .chat_command(
            &at.conversation,
            &command,
            &at.disp,
            blocks.as_deref(),
            at.thread.as_deref(),
            &token,
        )
        .await;
    match reply {
        Ok(reply) => match reply.response.filter(|r| !r.trim().is_empty()) {
            Some(text) => feedback(&ctx, &at, text),
            None => ctx.publish(),
        },
        Err(e) => {
            if matches!(&e, slack_api::Error::Slack { code } if code == "unknown_command") {
                let name = command.trim_start_matches('/').to_lowercase();
                ctx.model
                    .lock()
                    .unwrap()
                    .slash
                    .note_unknown(&at.conversation, &name);
            }
            done(&ctx, &at, Err(e));
        }
    }
}

/// A finished call: nothing on success, the error's words otherwise.
fn done<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, at: &Place, r: slack_api::Result<()>) {
    let Err(e) = r else {
        return;
    };
    if matches!(e, slack_api::Error::InvalidAuth) {
        return ctx.write_failed(e, None);
    }
    match command_error(&e, &at.disp) {
        Some(text) => feedback(ctx, at, text),
        None => ctx.publish(),
    }
}

fn feedback<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, at: &Place, text: String) {
    ctx.model.lock().unwrap().slash.add_row(
        &at.conversation,
        at.thread.clone(),
        text,
        SLACKBOT.into(),
        None,
        true,
    );
    ctx.publish();
}
