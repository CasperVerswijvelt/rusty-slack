//! Forward (D16, D17): `chat.shareMessage`, else a post of the note and the message's link;
//! a shared link; the forward modal's destination list; and the quick reactions read once per sync (D19).

use super::serve::Ctx;
use super::{Command, ShareCommand, jump_items_of};
use crate::autocomplete::parse_skin_tone;
use crate::compose::{Outgoing, encode_outgoing};
use crate::emoji_names::text_names;
use crate::jump::{JUMP_LIMIT, JumpKind, jump_results};
use crate::media::MediaKey;
use crate::permalink::permalink;
use crate::quick_reactions::{PREFS, from_prefs};

/// The pref the emoji lists apply.
const SKIN_TONE_PREF: &str = "preferred_skin_tone";
use crate::source::SlackSource;
use crate::view::SidebarSection;
use std::sync::Arc;

/// A conversation the forward modal can send to.
#[derive(Debug, Clone, PartialEq)]
pub struct ForwardTarget {
    pub id: String,
    /// The channel name without `#`, or the people's names.
    pub label: String,
    pub kind: JumpKind,
    pub avatar: Option<MediaKey>,
    /// The avatar tile's text when there is no picture.
    pub tile: String,
}

/// The switcher's matches of `query` over the sidebar's conversations, same order.
pub(crate) fn targets(
    query: &str,
    sections: &[SidebarSection],
    recents: &[String],
) -> Vec<ForwardTarget> {
    jump_results(query, &jump_items_of(sections), recents, JUMP_LIMIT)
        .into_iter()
        .map(|r| ForwardTarget {
            id: r.item.id,
            label: r.item.label,
            kind: r.item.kind,
            avatar: r.item.avatar,
            tile: r.item.tile,
        })
        .collect()
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: ShareCommand) {
    match cmd {
        ShareCommand::Query { text } => {
            ctx.model.lock().unwrap().forward_query = Some(text);
            ctx.publish();
        }
        ShareCommand::Open => {
            ctx.model.lock().unwrap().forward_query = Some(String::new());
            ctx.publish();
        }
        ShareCommand::Message { to, note, .. } | ShareCommand::Link { to, note, .. }
            if ctx.model.lock().unwrap().refuses_sends(&to) =>
        {
            let words = keep_note(ctx, &to, note, super::recording::NO_CONVERSATION);
            ctx.toast(words, None);
        }
        ShareCommand::Message {
            channel,
            ts,
            to,
            note,
        } => {
            tokio::spawn(forward(ctx.clone(), channel, ts, to, note));
        }
        ShareCommand::Link { to, url, note } => {
            let ctx = ctx.clone();
            tokio::spawn(async move {
                let Some(link) = encode_outgoing(&url) else {
                    return;
                };
                let wire = wire_note(&ctx, &note);
                match post_link(&ctx, &to, &wire, &link).await {
                    Ok(()) => {
                        super::used::sent(&ctx, &wire);
                        ctx.toast_action("Shared", "View", Some(Command::OpenChannel(to)))
                    }
                    Err(e) => {
                        let why = crate::refusal::failed(&e, "Couldn't share it. Try again.");
                        let words = keep_note(&ctx, &to, note, &why);
                        ctx.write_failed(e, Some(&words));
                    }
                }
            });
        }
    }
}

/// Nothing went to `to`: its box gets `note` back, after what it holds. `why`, and where the
/// note is now; an archived channel has no box, the Drafts list has it for both.
fn keep_note<S>(ctx: &Ctx<S>, to: &str, note: String, why: &str) -> String {
    if note.trim().is_empty() {
        return why.into();
    }
    let out = Outgoing::Text(note);
    ctx.model.lock().unwrap().uploads.restore(to, out);
    format!("{why} Your note is in Drafts.")
}

/// `note` as a message sends it.
fn wire_note<S>(ctx: &Ctx<S>, note: &str) -> String {
    let custom = ctx.model.lock().unwrap().emoji.clone();
    text_names(&encode_outgoing(note).unwrap_or_default(), &custom)
}

/// Posts `link` to `to`, under `note` when there is one.
async fn post_link<S: SlackSource + 'static>(
    ctx: &Ctx<S>,
    to: &str,
    note: &str,
    link: &str,
) -> slack_api::Result<()> {
    let text = match note.trim() {
        "" => link.to_string(),
        _ => format!("{note}\n{link}"),
    };
    ctx.source.post_message(to, &text, None, false).await?;
    Ok(())
}

/// Slack has no such call here: the web-only method is unknown or refused for this session.
fn no_forward(e: &slack_api::Error) -> bool {
    match e {
        slack_api::Error::Unsupported => true,
        slack_api::Error::Slack { code } => {
            code == "unknown_method" || code.starts_with("not_allowed")
        }
        _ => false,
    }
}

async fn forward<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    channel: String,
    ts: String,
    to: String,
    typed: String,
) {
    let note = wire_note(&ctx, &typed);
    let mut r = ctx
        .source
        .chat_share_message(&channel, &ts, &to, &note)
        .await
        .map(|_| ());
    if let Err(e) = &r
        && no_forward(e)
    {
        let (team, root) = {
            let m = ctx.model.lock().unwrap();
            let root = m.find(&channel, &ts).and_then(|r| r.thread_ts.clone());
            (m.workspace_url.clone(), root)
        };
        let link = permalink(&team, &channel, &ts, root.as_deref());
        r = post_link(&ctx, &to, &note, &link).await;
    }
    match r {
        Ok(()) => {
            super::used::sent(&ctx, &note);
            ctx.toast_action("Message forwarded", "View", Some(Command::OpenChannel(to)))
        }
        Err(e) => {
            let why = crate::refusal::failed(&e, "Couldn't forward the message. Try again.");
            let words = keep_note(&ctx, &to, typed, &why);
            ctx.write_failed(e, Some(&words));
        }
    }
}

/// Reads the quick reaction prefs, and the preferred skin tone and the notification prefs
/// (D9) with them; a failure gives the reaction defaults and keeps the rest. Once per sync.
pub(super) async fn refresh_quick_reactions<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let mut wanted = vec![PREFS[0], PREFS[1], SKIN_TONE_PREF];
    wanted.extend(slack_api::NOTIFY_PREFS);
    let since = ctx.model.lock().unwrap().changes.now();
    let read = ctx.source.users_prefs_get(&wanted).await;
    let (names, tone) = match &read {
        Ok(prefs) => (
            from_prefs(prefs),
            Some(prefs.get(SKIN_TONE_PREF).and_then(parse_skin_tone)),
        ),
        Err(_) => (from_prefs(&Default::default()), None),
    };
    let notified = read.is_ok_and(|prefs| super::notify::take(&ctx, &prefs, since));
    let changed = {
        let mut m = ctx.model.lock().unwrap();
        let mut changed = m.quick_reactions != names;
        m.quick_reactions = names;
        changed |= m.rank_buttons();
        if let Some(tone) = tone {
            changed |= m.skin_tone != tone;
            m.skin_tone = tone;
        }
        changed
    };
    if changed || notified {
        ctx.publish();
    }
}
