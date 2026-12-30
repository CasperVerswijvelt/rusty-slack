//! Running slash commands (T6): the built-ins with documented calls, the rest through
//! `chat.command`; their replies and errors as ephemeral rows (D6, D7).
//!
//! [`crate::Command::RunSlash`]: Runs the slash command `doc` starts with (see [`crate::is_slash_command`]) in a
//! conversation or its thread: built-ins locally, the rest through Slack. The reply or
//! error shows as [`crate::ConvView::ephemerals`]; the conversation's earlier command feedback
//! goes. A document that is no command is ignored. `/status` without text bumps
//! [`ViewState::open_status_seq`]; a command that only opens something sets
//! [`ViewState::slash_open`].

use super::interact::{ANSWER_WAIT, Call, report, send};
use super::outgoing::{give_back, send_outgoing, unknown};
use super::serve::Ctx;
use super::{Command, channels, details, dnd, mute, notes, presence, slash_write, status};
use crate::compose::{Outgoing, new_client_msg_id};
use crate::drafts::{self, composer_key};
use crate::gifs::GifOpen;
use crate::image_fold::FoldAll;
use crate::slash::{
    PlanCtx, PresenceChange, SLACKBOT, SlashAction, SlashOpen, command_error, parse, plan,
};
use crate::source::SlackSource;
use crate::status::ClearAfter;
use slack_api::{AppRef, Bot, Container, ElementValue};
use std::sync::Arc;
use tokio::task::JoinHandle;
use tokio::time::Duration;

/// Where a command ran, for its feedback.
pub(super) struct Place {
    /// Empty from the New message pane.
    pub(super) conversation: String,
    pub(super) thread: Option<String>,
    /// From the New message pane.
    pub(super) pane: bool,
    /// The channel of the window it was sent from; `None` for the main one.
    pub(super) window: Option<String>,
    /// What was on screen: a command that has to wait is cancelled by a switch.
    pub(super) seen: slash_write::Seen,
    /// The command as typed.
    disp: String,
    /// The composer's draft key and the draft's generation as the command was submitted.
    draft: (String, u64),
    /// The command with its formatting.
    doc: crate::Doc,
}

impl Place {
    /// The command worked: its draft goes, unless the composer was edited since. The app
    /// emptied the composer on submit, so until then the draft is all that is left of the text.
    pub(super) fn succeeded<S>(&self, ctx: &Arc<Ctx<S>>) {
        // The pane has no draft of its own.
        if self.pane {
            return ctx.publish();
        }
        let (key, generation) = &self.draft;
        match drafts::sent(ctx, key, *generation) {
            Ok(()) => ctx.publish(),
            Err(e) => ctx.fail(e.into()),
        }
    }

    /// The command did not work: its text goes back to its composer. The caller publishes.
    pub(super) fn failed<S>(&self, ctx: &Arc<Ctx<S>>) {
        let mut m = ctx.model.lock().unwrap();
        let out = Outgoing::Doc(self.doc.clone());
        m.draft_returned(&self.draft.0);
        m.uploads.restore(&self.draft.0, out);
    }
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::RunSlash {
            conversation,
            thread,
            doc,
        } => run(ctx, conversation, thread, &doc),
        Command::RunPaneSlash(doc) => run_pane(ctx, &doc),
        Command::SlashAnswer(seq, yes) => slash_write::answer(ctx, seq, yes),
        Command::DismissEphemeral(id) if ctx.model.lock().unwrap().slash.dismiss(id) => {
            ctx.publish();
        }
        Command::PressEphemeral { id, rev, button } => press(ctx, id, rev, button),
        _ => {}
    }
}

/// The bot `id`, asked for once.
pub(crate) async fn bot<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) -> Option<Bot> {
    let held = ctx.model.lock().unwrap().slash.bots.get(id).cloned();
    if held.is_some() {
        return held;
    }
    let info = ctx.source.bot_info(id).await.ok()?;
    let mut m = ctx.model.lock().unwrap();
    m.slash.bots.insert(id.into(), info.clone());
    Some(info)
}

/// How long a press of a message without an app id waits for `bots.info` before it goes without the app id.
const BOT_WAIT: Duration = Duration::from_secs(3);

/// `blocks.actions` of one button, as the row was at `rev`. The row's buttons wait until the
/// app changes or removes the row, or [`ANSWER_WAIT`] passes: a second click sends nothing.
fn press<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: u64, rev: u64, button: usize) {
    let (mut app, container, action) = {
        let mut m = ctx.model.lock().unwrap();
        let team_id = m.team_key();
        let Some(row) = m
            .slash
            .rows
            .iter_mut()
            .find(|r| r.id == id && r.rev == rev && !r.busy)
        else {
            return;
        };
        let (Some((attachment_id, Some(action))), Some(bot_id)) =
            (row.presses.get(button), &row.rec.bot_id)
        else {
            return;
        };
        let app = AppRef {
            bot_id: bot_id.clone(),
            app_id: row.rec.app_id.clone(),
            team_id,
            function_execution_id: None,
        };
        let container = Container::Attachment {
            channel: row.rec.channel.clone(),
            ts: row.rec.ts.clone(),
            attachment_id: *attachment_id,
            ephemeral: true,
        };
        let action = action.clone();
        row.busy = true;
        row.sending = true;
        (app, container, action)
    };
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        if app.app_id.is_none() {
            let known = tokio::time::timeout(BOT_WAIT, bot(&ctx, &app.bot_id)).await;
            app.app_id = known.ok().flatten().and_then(|b| b.app_id);
        }
        let call = Call::Block {
            app,
            container,
            action,
            state: ElementValue(r#"{"values":{}}"#.into()),
        };
        let r = send(&ctx, call).await;
        // Still waiting for the app's answer: the row has not been edited since the press.
        let waiting = {
            let mut m = ctx.model.lock().unwrap();
            m.slash
                .rows
                .iter_mut()
                .find(|r| r.id == id)
                .is_some_and(|row| {
                    row.sending = false;
                    row.busy = r.is_ok() && row.rev == rev;
                    row.busy
                })
        };
        report(&ctx, r);
        if waiting {
            tokio::time::sleep(ANSWER_WAIT).await;
            let mut m = ctx.model.lock().unwrap();
            let freed = m
                .slash
                .rows
                .iter_mut()
                .find(|r| r.id == id && r.rev == rev)
                .is_some_and(|row| std::mem::take(&mut row.busy));
            drop(m);
            if freed {
                ctx.publish();
            }
        }
    });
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
    let window = ctx.model.window().map(String::from);
    // What it writes and opens is the main window's.
    let ctx = &ctx.main();
    let Some(mut input) = parse(doc) else {
        return;
    };
    if unknown(ctx, &conversation) {
        let key = composer_key(&conversation, thread.as_deref());
        return give_back(ctx, &key, Outgoing::Doc(doc.clone()));
    }
    let key = composer_key(&conversation, thread.as_deref());
    let action = {
        let mut m = ctx.model.lock().unwrap();
        m.slash.drop_feedback(&conversation);
        // These two go as text of yours. Other commands get the arguments as typed.
        if matches!(input.command.as_str(), "me" | "topic" | "description") {
            input.args_doc = input.args_doc.with_slack_names(&m.emoji);
        }
        let pctx = PlanCtx {
            conversation: &conversation,
            thread: thread.as_deref(),
            commands: &m.slash.commands,
            runs_gif: m.runs_gif(),
            self_away: crate::presence::is_away(&m),
            muted: &m.muted_ids(),
            recent_unknown: &m.slash.recent_unknown(&conversation),
        };
        match plan(&input, &pctx) {
            // The search takes names, not the ids a pill stands for.
            SlashAction::Open(SlashOpen::Search(_)) => {
                let terms = crate::slash::search_terms(&input.args_doc, &m.names());
                SlashAction::Open(SlashOpen::Search(terms))
            }
            action => action,
        }
    };
    // The earlier feedback is gone, whatever this command shows.
    ctx.publish();
    if action
        .writes_to(&conversation)
        .is_some_and(|c| ctx.refused_send(c))
    {
        return give_back(ctx, &key, Outgoing::Doc(doc.clone()));
    }
    let generation = drafts::submit(ctx, &key);
    // Now, not with the answer: the app fills an unbuilt box from the drafts it was last told.
    ctx.publish();
    let place = Place {
        pane: false,
        window,
        seen: slash_write::seen(&ctx.model.lock().unwrap()),
        draft: (key, generation),
        conversation,
        thread,
        disp: input.disp,
        doc: doc.clone(),
    };
    execute(ctx, place, action);
}

/// [`Command::RunPaneSlash`]: no conversation, so no draft, and what it says is a toast.
fn run_pane<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, doc: &crate::Doc) {
    let Some(input) = parse(doc) else {
        return;
    };
    let (action, seen) = {
        let m = ctx.model.lock().unwrap();
        let pctx = PlanCtx {
            conversation: "",
            thread: None,
            commands: &[],
            runs_gif: false,
            self_away: crate::presence::is_away(&m),
            muted: &[],
            recent_unknown: &[],
        };
        (plan(&input, &pctx), slash_write::seen(&m))
    };
    let at = Place {
        conversation: String::new(),
        thread: None,
        pane: true,
        window: None,
        seen,
        disp: input.disp,
        draft: (crate::uploads::NEW_MESSAGE_KEY.into(), 0),
        doc: doc.clone(),
    };
    execute(ctx, at, action);
}

fn execute<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, at: Place, action: SlashAction) {
    let c = ctx.clone();
    match action {
        SlashAction::Error(text) => {
            refuse(ctx, &at, text);
        }
        SlashAction::Archive(channel) => {
            tokio::spawn(slash_write::archive(c, at, channel));
        }
        SlashAction::Remove { channel, who } => {
            tokio::spawn(slash_write::remove(c, at, channel, who));
        }
        SlashAction::Rename { channel, name } => {
            tokio::spawn(slash_write::rename(c, at, channel, name));
        }
        SlashAction::Description { channel, text } => {
            tokio::spawn(slash_write::description(c, at, channel, text));
        }
        SlashAction::Msg { to, message } => {
            tokio::spawn(slash_write::message(c, at, to, message));
        }
        SlashAction::Me(text) => {
            tokio::spawn(async move {
                let r = c.source.me_message(&at.conversation, &text).await;
                if r.is_ok() {
                    super::used::sent(&c, &text);
                }
                done(&c, &at, r.map(drop));
            });
        }
        SlashAction::PostDoc(doc) => {
            send_outgoing(ctx, at.conversation, at.thread, Outgoing::Doc(doc), false);
        }
        SlashAction::Open(open) => {
            slash_write::opening(&mut ctx.model.lock().unwrap(), &at, open);
            at.succeeded(ctx);
        }
        SlashAction::OpenStatus => {
            ctx.model.lock().unwrap().slash.open_status_seq += 1;
            at.succeeded(ctx);
        }
        SlashAction::FoldAll(folded) => {
            {
                let mut m = ctx.model.lock().unwrap();
                let seq = m.slash.fold_all.as_ref().map_or(0, |f| f.seq) + 1;
                let channel = at.conversation.clone();
                m.slash.fold_all = Some(FoldAll {
                    seq,
                    channel,
                    folded,
                });
            }
            at.succeeded(ctx);
        }
        SlashAction::OpenGifs(query) => {
            {
                let mut m = ctx.model.lock().unwrap();
                let seq = m.slash.gif_open.as_ref().map_or(0, |o| o.seq) + 1;
                let key = composer_key(&at.conversation, at.thread.as_deref());
                m.slash.gif_open = Some(GifOpen {
                    seq,
                    key,
                    query,
                    window: at.window.clone(),
                });
            }
            at.succeeded(ctx);
        }
        SlashAction::ClearStatus => {
            let call = status::set(ctx, "", "", ClearAfter::Never, false);
            when_taken(c, at, call);
        }
        SlashAction::SetStatus { emoji, text } => {
            let call = status::set(ctx, &text, &emoji, ClearAfter::Never, false);
            when_taken(c, at, call);
        }
        SlashAction::Presence(change) => {
            let Some(call) = presence::set(ctx, change == PresenceChange::Away) else {
                at.failed(ctx);
                return ctx.publish();
            };
            tokio::spawn(async move { done(&c, &at, call.await) });
        }
        SlashAction::DndSnooze(minutes) => {
            let until = crate::saved::now_secs() + i64::from(minutes) * 60;
            let call = dnd::snooze(ctx, until);
            tokio::spawn(async move { done(&c, &at, call.await) });
        }
        SlashAction::DndOff => {
            let call = dnd::end_snooze(ctx);
            tokio::spawn(async move { done(&c, &at, call.await) });
        }
        SlashAction::Mute { channel, muted } => {
            let call = mute::set_muted(ctx, &channel, muted);
            when_taken(c, at, Some(call));
        }
        SlashAction::Leave(channel) => {
            let call = channels::leave(ctx, channel);
            when_taken(c, at, call);
        }
        SlashAction::Invite { channel, users } => {
            tokio::spawn(async move {
                match details::invite_people(&c, &channel, &users).await {
                    Ok(()) => {
                        at.succeeded(&c);
                        details::name_people(&c, users).await;
                    }
                    Err(e @ slack_api::Error::InvalidAuth) => done(&c, &at, Err(e)),
                    Err(e) => refuse(&c, &at, details::invite_words(&e)),
                }
            });
        }
        SlashAction::Topic { channel, text } => {
            let call = notes::set_note(ctx, channel, text, false);
            when_taken(c, at, call);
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

/// Nothing was done: the text goes back, and why is said.
pub(super) fn refuse<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, at: &Place, text: String) {
    at.failed(ctx);
    feedback(ctx, at, text);
}

/// A write that shows its own failure: `call` answers whether Slack took it. `None` when
/// nothing was sent.
pub(super) fn when_taken<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    at: Place,
    call: Option<JoinHandle<bool>>,
) {
    let Some(call) = call else {
        at.failed(&ctx);
        return ctx.publish();
    };
    tokio::spawn(async move {
        if call.await.unwrap_or(false) {
            at.succeeded(&ctx);
        } else {
            at.failed(&ctx);
            ctx.publish();
        }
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
    // A dialog the app opens is matched to it. A UUID while none can open.
    let token = {
        let uses = &mut ctx.model.lock().unwrap().uses;
        if uses.on {
            let token = uses.token();
            uses.sent(&token);
            token.0
        } else {
            new_client_msg_id()
        }
    };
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
        Ok(reply) => {
            at.succeeded(&ctx);
            if let Some(text) = reply.response.filter(|r| !r.trim().is_empty()) {
                feedback(&ctx, &at, text);
            }
        }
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

/// A finished call: the draft goes on success, the error's words show otherwise.
fn done<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, at: &Place, r: slack_api::Result<()>) {
    let Err(e) = r else {
        return at.succeeded(ctx);
    };
    at.failed(ctx);
    if matches!(e, slack_api::Error::InvalidAuth) {
        return ctx.write_failed(e, None);
    }
    match command_error(&e, &at.disp) {
        Some(text) => feedback(ctx, at, text),
        None => ctx.publish(),
    }
}

fn feedback<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, at: &Place, text: String) {
    if at.pane {
        return ctx.toast(text, None);
    }
    let mut m = ctx.model.lock().unwrap();
    let ts = m.slash.feedback_ts();
    let message = slack_api::Message {
        ts,
        text,
        thread_ts: at.thread.clone(),
        username: Some(SLACKBOT.into()),
        ..Default::default()
    };
    let said = m.add_ephemeral(&at.conversation, message, true, ctx.tz());
    drop(m);
    if let Some(said) = said {
        ctx.announce(said);
    }
    ctx.publish();
}
