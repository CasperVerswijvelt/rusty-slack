//! A channel's settings: archive, unarchive, change to private and posting permissions, and the
//! live events that say a channel was archived, opened again or deleted. What the model does with
//! each is in `model/channel_admin.rs`.

use super::ChannelAdminCommand;
use super::channels::{add_channel, persist, put_conv};
use super::details::{apply_info, on_open};
use super::full::sync_fresh;
use super::serve::{Ctx, open_recorded};
use super::views;
use crate::channel_admin::Posting;
use crate::details::{PERMISSIONS, Slack};
use crate::model::Model;
use crate::nav::NavTarget;
use crate::source::SlackSource;
use crate::views::ViewKind;
use slack_api::{ChannelInfo, ConversationInfo, Error};
use slack_store::ConversationKind;
use std::sync::Arc;
use tokio::task::JoinHandle;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: ChannelAdminCommand) {
    match cmd {
        ChannelAdminCommand::Unarchive { channel } => unarchive(ctx, channel),
        ChannelAdminCommand::MakePrivate { channel } => make_private(ctx, channel),
        ChannelAdminCommand::SetPosting { channel, posting } => set_posting(ctx, channel, posting),
        ChannelAdminCommand::Close { channel } => close(ctx, &channel),
    }
}

fn code(e: &Error) -> &str {
    match e {
        Error::Slack { code } => code,
        _ => "",
    }
}

/// Why Slack refused to `what` ("archive this channel"); `else_` when it gave no reason we know.
pub(super) fn refusal(e: &Error, what: &str, else_: &str) -> String {
    match code(e) {
        "restricted_action" | "not_authorized" | "no_permission" => {
            format!("You don't have permission to {what}.")
        }
        "user_is_restricted" => format!("Guest accounts can't {what}."),
        "not_in_channel" => "You are not in this channel.".into(),
        "channel_frozen" => "This channel is frozen and can't be changed.".into(),
        "is_archived" => "This channel is archived.".into(),
        "cant_archive_general" => "You can't archive #general.".into(),
        "cant_archive_required" => {
            "This channel is required by your organization and can't be archived.".into()
        }
        _ => else_.into(),
    }
}

/// [`super::Command::Archive`]: archived once Slack accepts. Answers whether it did; `None`
/// when nothing was sent.
pub(super) fn archive<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
) -> Option<JoinHandle<bool>> {
    if !ctx.has_conversation(&channel) {
        return None;
    }
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        match ctx.source.archive(&channel).await {
            Err(e) if code(&e) != "already_archived" => {
                let other = "Couldn't archive the channel. Try again.";
                let words = refusal(&e, "archive this channel", other);
                ctx.write_failed(e, Some(&words));
                false
            }
            _ => {
                archived(&ctx, &channel);
                true
            }
        }
    }))
}

/// `channel` is archived now, by us or by someone else.
fn archived<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let open = {
        let mut m = ctx.model.lock().unwrap();
        m.archived(channel);
        m.selected.as_deref() == Some(channel)
    };
    persist(ctx);
    if open {
        on_open(ctx, channel);
    }
    ctx.publish();
}

/// A live archive or unarchive.
pub(crate) fn on_archived<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    archive: bool,
) {
    if archive {
        return archived(ctx, channel);
    }
    // Our own unarchive reads it itself. One that looks live is read too: a sync under way may
    // still say it is archived.
    let ours = |m: &Model| m.channels.unarchiving.contains(channel);
    if ours(&ctx.model.lock().unwrap()) {
        return;
    }
    let task = ctx.clone();
    let channel = channel.to_string();
    ctx.spawn_pending(async move { opened_again(&task, &channel, false).await });
}

/// A live `channel_deleted` or `group_deleted`.
pub(crate) fn on_deleted<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    {
        let mut m = ctx.model.lock().unwrap();
        m.left(channel);
        m.forget_channel(channel);
        m.details.facts.remove(channel);
        m.details.posting.remove(channel);
    }
    persist(ctx);
}

fn unarchive<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    let mut m = ctx.model.lock().unwrap();
    if !m.channels.unarchiving.insert(channel.clone()) {
        return;
    }
    drop(m);
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let refused = match ctx.source.conversation_unarchive(&channel).await {
            Ok(()) => {
                opened_again(&ctx, &channel, true).await;
                None
            }
            Err(e) if code(&e) == "not_archived" => {
                opened_again(&ctx, &channel, false).await;
                None
            }
            Err(e) => Some(e),
        };
        let mut m = ctx.model.lock().unwrap();
        m.channels.unarchiving.remove(&channel);
        drop(m);
        if let Some(e) = refused {
            let other = "Couldn't unarchive the channel. Try again.";
            let words = refusal(&e, "unarchive this channel", other);
            ctx.write_failed(e, Some(&words));
        }
        ctx.publish();
    });
}

/// `channel` is live again. Slack is asked whether you are in it (`ours`: our unarchive made you
/// a member); then its row is back.
async fn opened_again<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str, ours: bool) {
    let since = {
        let mut m = ctx.model.lock().unwrap();
        m.settle_archived(channel, false);
        m.changes.now()
    };
    ctx.publish();
    let read = ctx.source.conversation_info(channel).await;
    let (row, unknown) = {
        let mut m = ctx.model.lock().unwrap();
        let left = m.changes.member_since(channel, since) == Some(false);
        // Archived again, or left, while Slack answered.
        if m.archived_since(channel, since) == Some(true) || left {
            return;
        }
        let failed = read.is_err();
        let row = match read {
            Ok(mut info) => {
                if ours {
                    info.is_archived = false;
                    info.is_member = Some(true);
                }
                apply_info(&mut m, channel, &info, since);
                (info.is_member == Some(true) && !info.is_archived).then(|| listed(info))
            }
            Err(Error::InvalidAuth) => {
                drop(m);
                return ctx.fail(Error::InvalidAuth.into());
            }
            Err(_) if ours => {
                if let Some(f) = m.details.facts.get_mut(channel) {
                    f.member = Some(true);
                }
                m.channel_info(channel)
            }
            Err(_) => None,
        };
        let unknown = failed && row.is_none();
        let there = m.convs.iter().any(|c| c.id == channel);
        if there && row.is_some() {
            m.changes.heard_member(channel, true);
        }
        let row = row.filter(|_| !there);
        (row.map(|row| add_channel(&mut m, &row)), unknown)
    };
    if let Some(row) = row {
        put_conv(ctx, row);
    }
    if unknown {
        // The whole list says what this one read did not.
        tokio::spawn(sync_fresh(ctx.clone()));
    }
    let open = ctx.model.lock().unwrap().selected.as_deref() == Some(channel);
    if open {
        ask_rights(ctx, channel);
    }
    ctx.publish();
}

fn listed(info: ConversationInfo) -> ChannelInfo {
    let text = |s: String| Some(s).filter(|s| !s.is_empty());
    ChannelInfo {
        id: info.id,
        name: info.name,
        is_private: info.is_private,
        is_archived: info.is_archived,
        is_member: true,
        num_members: info.num_members,
        topic: text(info.topic.value),
        purpose: text(info.purpose.value),
        created: info.created,
    }
}

/// Asks Slack what you may do in `channel`, whose answer is not known in its present state.
pub(super) fn ask_rights<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let task = ctx.clone();
    let channel = channel.to_string();
    ctx.spawn_pending(async move {
        match read_rights(&task, &channel).await {
            Ok(answer) => keep_rights(&mut task.model.lock().unwrap(), &channel, answer),
            Err(e) => return task.fail(e.into()),
        }
        task.publish();
    });
}

/// Slack's `permissions.info` answer and when it was asked.
pub(super) type RightsAnswer = (u64, Option<Slack>);

/// Fails only when the session ended.
pub(super) async fn read_rights<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    channel: &str,
) -> Result<RightsAnswer, Error> {
    let (me, since) = {
        let mut m = ctx.model.lock().unwrap();
        (m.self_id.clone().unwrap_or_default(), m.changes.now())
    };
    let ask = ctx
        .source
        .permissions_info(&me, Some(channel), &PERMISSIONS);
    match ask.await {
        Ok(allowed) => Ok((since, Some(Slack::from_allowed(&allowed)))),
        Err(e @ Error::InvalidAuth) => Err(e),
        Err(_) => Ok((since, None)),
    }
}

/// Into the facts, unless the channel was archived or opened again meanwhile: the answer is for
/// the state before.
pub(super) fn keep_rights(m: &mut Model, channel: &str, (since, slack): RightsAnswer) {
    if m.archived_since(channel, since).is_none()
        && let Some(f) = m.details.facts.get_mut(channel)
    {
        f.slack = slack;
    }
}

/// Shown at once: the row, the header and the browser have the lock. Put back when Slack
/// refuses.
fn make_private<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    if !ctx.source.can_make_private() {
        return;
    }
    {
        let mut m = ctx.model.lock().unwrap();
        let conv = m.details_conv(&channel);
        let public = conv.is_some_and(|c| c.kind == ConversationKind::Channel && !c.is_private);
        if !public || m.general.as_deref() == Some(&channel) {
            return;
        }
        m.settle_private(&channel, true, u64::MAX);
    }
    persist(ctx);
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let answer = ctx.source.conversation_make_private(&channel).await;
        {
            let mut m = ctx.model.lock().unwrap();
            let at = m.changes.now();
            m.settle_private(&channel, answer.is_ok(), at);
        }
        if let Err(e) = answer {
            persist(&ctx);
            let what = "make this channel private";
            let words = refusal(&e, what, "Couldn't make the channel private. Try again.");
            ctx.write_failed(e, Some(&words));
        }
        ctx.publish();
    });
}

/// The posting permissions of `channel`, read when its details open.
pub(super) async fn load_posting<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String) {
    let writes = |m: &Model| m.details.posting.get(&channel).map_or(0, |p| p.writes);
    let before = writes(&ctx.model.lock().unwrap());
    let read = match ctx.source.posting_permissions(&channel).await {
        Ok(read) => read.normal(),
        Err(e @ Error::InvalidAuth) => return ctx.fail(e.into()),
        // Unknown: the row has no summary and cannot be edited.
        Err(_) => return,
    };
    {
        let mut m = ctx.model.lock().unwrap();
        let p = m.details.posting.entry(channel).or_default();
        if p.sending || p.writes != before {
            return;
        }
        (p.held, p.shown) = (Some(read), Some(read));
    }
    ctx.publish();
}

/// Shown at once. One change is sent at a time and the last one wins; a refused one that is
/// still shown goes back to what Slack has.
fn set_posting<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String, posting: Posting) {
    if !ctx.source.posting_editable() {
        return;
    }
    {
        let mut m = ctx.model.lock().unwrap();
        let known = m.details.posting.get_mut(&channel);
        let Some(p) = known.filter(|p| p.held.is_some()) else {
            return;
        };
        p.shown = Some(posting.normal());
        p.writes += 1;
        if std::mem::replace(&mut p.sending, true) {
            drop(m);
            return ctx.publish();
        }
    }
    ctx.publish();
    tokio::spawn(send_posting(ctx.clone(), channel));
}

async fn send_posting<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, channel: String) {
    loop {
        let want = {
            let mut m = ctx.model.lock().unwrap();
            let Some(p) = m.details.posting.get_mut(&channel) else {
                return;
            };
            match p.shown.filter(|_| p.shown != p.held) {
                Some(want) => want,
                None => {
                    p.sending = false;
                    return;
                }
            }
        };
        let answer = ctx.source.set_posting_permissions(&channel, &want).await;
        let shown = {
            let mut m = ctx.model.lock().unwrap();
            let Some(p) = m.details.posting.get_mut(&channel) else {
                return;
            };
            let shown = p.shown == Some(want);
            match &answer {
                Ok(()) => p.held = Some(want),
                Err(_) if shown => p.shown = p.held,
                Err(_) => {}
            }
            shown
        };
        if let Err(e) = answer
            && (shown || matches!(e, Error::InvalidAuth))
        {
            ctx.publish();
            let other = "Couldn't save the posting permissions. Try again.";
            let words = refusal(&e, "change who can post in this channel", other);
            ctx.write_failed(e, Some(&words));
        }
    }
}

fn close<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let back = {
        let mut m = ctx.model.lock().unwrap();
        if m.selected.as_deref() != Some(channel) {
            return;
        }
        let shown = |id: &str| {
            id != channel && m.convs.iter().any(|c| c.id == id) && !m.closed.contains(id)
        };
        let back = m.history.last_conversation(shown);
        if back.is_none() {
            m.deselect();
            m.record(NavTarget::View(ViewKind::Home));
        }
        back
    };
    match back {
        Some(id) => drop(open_recorded(ctx, id)),
        None => views::show(ctx, ViewKind::Home),
    }
}
