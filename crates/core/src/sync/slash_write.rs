//! The slash commands that write or send: `/archive`, `/remove`, `/rename`, `/description` and
//! `/msg`. Rights are read first when not known, a switch of conversation meanwhile cancels,
//! and whatever is not done gives the command back.

use super::channel_admin::{self, keep_rights, read_rights};
use super::details::{self, PAGES, fetch_info, fetch_members, member_ids};
use super::outgoing::send_local;
use super::serve::{Ctx, SyncError, open_recorded};
use super::slash::{Place, refuse, when_taken};
use super::users::{fetch_users, user_record};
use super::{channels, recording};
use crate::channel_admin::PostingWho;
use crate::compose::Outgoing;
use crate::details::{Facts, normalize_rename_name, rights, validate_rename_name};
use crate::model::Model;
use crate::richtext::Doc;
use crate::send_check::{Audience, Sending, ask, words};
use crate::slash::{Matched, SlashOpen, SlashOpened, To, match_names, only_mention};
use crate::source::SlackSource;
use crate::views::ViewKind;
use slack_store::{ConversationKind, UserRecord};
use std::sync::Arc;

/// Most people asked of the server for one typed name. A full answer may not be all.
const FOUND: u32 = 100;

/// What is on screen.
pub(super) type Seen = (Option<String>, Option<ViewKind>);

pub(super) fn seen(m: &Model) -> Seen {
    (m.selected.clone(), m.views.shown)
}

fn switched<S>(ctx: &Ctx<S>, at: &Place) -> bool {
    seen(&ctx.model.lock().unwrap()) != at.seen
}

/// Cancelled: the text goes back and nothing is said.
fn give_up<S>(ctx: &Arc<Ctx<S>>, at: &Place) {
    at.failed(ctx);
    ctx.publish();
}

/// A command waiting for the app's yes or no.
pub(crate) struct Asked {
    at: Place,
    what: Confirmed,
}

enum Confirmed {
    Archive(String),
    Remove { channel: String, user: String },
    Send(To, Doc),
}

/// A `/msg` whose conversation is being opened.
pub(super) struct Message {
    at: Place,
    text: Doc,
}

impl Message {
    pub(super) fn failed<S>(&self, ctx: &Arc<Ctx<S>>) {
        give_up(ctx, &self.at);
    }
}

/// Has the app open `open` for the command `at`.
fn opening(m: &mut Model, at: &Place, open: SlashOpen) -> u64 {
    let seq = m.slash.opened.as_ref().map_or(0, |o| o.seq) + 1;
    m.slash.opened = Some(SlashOpened {
        seq,
        open,
        conversation: at.conversation.clone(),
        thread: at.thread.clone(),
    });
    seq
}

/// Puts the question `open` to the app; `what` runs on a yes.
fn question<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    at: Place,
    open: SlashOpen,
    what: Confirmed,
) {
    if switched(ctx, &at) {
        return give_up(ctx, &at);
    }
    let old = {
        let mut m = ctx.model.lock().unwrap();
        let seq = opening(&mut m, &at, open);
        m.slash.asked.replace((seq, Asked { at, what }))
    };
    // A question nobody answered is over.
    if let Some((_, old)) = old {
        old.at.failed(ctx);
    }
    ctx.publish();
}

/// [`super::Command::SlashAnswer`].
pub(super) fn answer<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, seq: u64, yes: bool) {
    let asked = {
        let mut m = ctx.model.lock().unwrap();
        m.slash.asked.take_if(|(at, _)| *at == seq)
    };
    let Some((_, Asked { at, what })) = asked else {
        return;
    };
    if !yes {
        return give_up(ctx, &at);
    }
    match what {
        Confirmed::Archive(channel) => {
            let call = channel_admin::archive(ctx, channel);
            when_taken(ctx.clone(), at, call);
        }
        Confirmed::Remove { channel, user } => {
            let call = details::remove(ctx, channel, user);
            when_taken(ctx.clone(), at, call);
        }
        Confirmed::Send(to, text) => deliver(ctx, to, Message { at, text }),
    }
}

/// The channel's name, once its facts and your rights in it are known. `None` after saying why
/// not.
async fn channel_facts<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    at: &Place,
    channel: &str,
) -> Option<(String, Facts, bool)> {
    let conv = ctx.model.lock().unwrap().details_conv(channel).cloned();
    let Some(conv) = conv.filter(|c| c.kind == ConversationKind::Channel) else {
        refuse(ctx, at, "That works in a channel only.".into());
        return None;
    };
    let (info, asked) = {
        let m = ctx.model.lock().unwrap();
        let f = m.details.facts.get(channel);
        (
            f.is_none_or(|f| f.member.is_none()),
            f.is_none_or(|f| f.slack.is_none()),
        )
    };
    if info && let Err(e) = fetch_info(ctx, channel).await {
        if matches!(e, SyncError::Api(slack_api::Error::InvalidAuth)) {
            at.failed(ctx);
            ctx.fail(e);
        } else {
            refuse(ctx, at, "Couldn't load the channel. Try again.".into());
        }
        return None;
    }
    if asked {
        match read_rights(ctx, channel).await {
            Ok(answer) => keep_rights(&mut ctx.model.lock().unwrap(), channel, answer),
            Err(e) => {
                at.failed(ctx);
                ctx.fail(e.into());
                return None;
            }
        }
    }
    let (facts, private) = {
        let m = ctx.model.lock().unwrap();
        let mut f = m.details.facts.get(channel).cloned().unwrap_or_default();
        f.archived |= m.refuses_sends(channel);
        let private = conv.is_private || f.private;
        (f, private)
    };
    if switched(ctx, at) {
        give_up(ctx, at);
        return None;
    }
    Some((conv.name, facts, private))
}

fn me<S>(ctx: &Ctx<S>) -> (String, bool, crate::ChannelSwitches) {
    let m = ctx.model.lock().unwrap();
    let id = m.self_id.clone().unwrap_or_default();
    (id, m.self_admin, m.switches)
}

pub(super) async fn archive<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    at: Place,
    channel: String,
) {
    let Some((name, f, _)) = channel_facts(&ctx, &at, &channel).await else {
        return;
    };
    let (id, admin, switches) = me(&ctx);
    if f.archived {
        return refuse(&ctx, &at, format!("#{name} is already archived."));
    }
    if !rights(&f, &id, admin, switches).archive {
        let why = if f.general {
            "You can't archive #general."
        } else if f.org_mandatory {
            "This channel is required by your organization and can't be archived."
        } else {
            "You don't have permission to archive this channel."
        };
        return refuse(&ctx, &at, why.into());
    }
    let open = SlashOpen::ConfirmArchive { name };
    question(&ctx, at, open, Confirmed::Archive(channel));
}

pub(super) async fn rename<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    at: Place,
    channel: String,
    raw: String,
) {
    let Some((current, f, _)) = channel_facts(&ctx, &at, &channel).await else {
        return;
    };
    let (id, admin, switches) = me(&ctx);
    if !rights(&f, &id, admin, switches).rename {
        let why = "You don't have permission to rename this channel.";
        return refuse(&ctx, &at, why.into());
    }
    if raw.is_empty() {
        opening(&mut ctx.model.lock().unwrap(), &at, SlashOpen::EditName);
        return at.succeeded(&ctx);
    }
    let name = normalize_rename_name(&raw);
    if name == current {
        return at.succeeded(&ctx);
    }
    if let Err(why) = validate_rename_name(&name) {
        return refuse(&ctx, &at, why.into());
    }
    let call = details::rename(&ctx, channel, name);
    when_taken(ctx, at, call);
}

pub(super) async fn description<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    at: Place,
    channel: String,
    text: String,
) {
    let Some((_, f, _)) = channel_facts(&ctx, &at, &channel).await else {
        return;
    };
    let (id, admin, switches) = me(&ctx);
    if !rights(&f, &id, admin, switches).edit_topic {
        let why = "You don't have permission to change this description.";
        return refuse(&ctx, &at, why.into());
    }
    if text.is_empty() {
        let open = SlashOpen::EditDescription;
        opening(&mut ctx.model.lock().unwrap(), &at, open);
        return at.succeeded(&ctx);
    }
    let call = details::set_note(&ctx, channel, text, true);
    when_taken(ctx, at, call);
}

/// The names a person goes by.
fn names_of(u: &UserRecord) -> impl Iterator<Item = (&str, &str)> {
    [&u.name, &u.display_name, &u.real_name]
        .into_iter()
        .map(move |n| (u.id.as_str(), n.as_str()))
}

/// Every member of `channel`, loaded; `None` when not all of them could be read.
async fn members<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
) -> Result<Option<Vec<UserRecord>>, SyncError> {
    let (found, all) = fetch_members(ctx, channel, PAGES).await?;
    let ids = member_ids(ctx, found)?;
    let missing = ctx.known_users(ids.iter().cloned().collect())?;
    let fetched = fetch_users(&ctx.source, missing).await?;
    ctx.add_users(fetched)?;
    let m = ctx.model.lock().unwrap();
    let records: Vec<_> = ids
        .iter()
        .filter_map(|id| m.users.get(id).cloned())
        .collect();
    Ok((all && records.len() == ids.len()).then_some(records))
}

pub(super) async fn remove<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    at: Place,
    channel: String,
    who: Doc,
) {
    let Some((name, f, private)) = channel_facts(&ctx, &at, &channel).await else {
        return;
    };
    let (id, admin, _) = me(&ctx);
    if f.general {
        return refuse(&ctx, &at, "You can't remove people from #general.".into());
    }
    if f.archived {
        return refuse(&ctx, &at, recording::NO_CONVERSATION.into());
    }
    let list = match members(&ctx, &channel).await {
        Ok(list) => list,
        Err(e) => {
            if matches!(e, SyncError::Api(slack_api::Error::InvalidAuth)) {
                at.failed(&ctx);
                return ctx.fail(e);
            }
            let why = "Couldn't load the members. Try again.";
            return refuse(&ctx, &at, why.into());
        }
    };
    let typed = crate::slash::plain_name(&who);
    let user = match only_mention(&who) {
        Some(user) => {
            let there = list.as_ref().is_none_or(|l| l.iter().any(|u| u.id == user));
            if !there {
                return refuse(&ctx, &at, format!("They are not in #{name}."));
            }
            user.to_string()
        }
        None => {
            let Some(list) = &list else {
                let why = "Couldn't read every member. Pick the person from the @ list.";
                return refuse(&ctx, &at, why.into());
            };
            match match_names(&typed, list.iter().flat_map(names_of)) {
                Matched::One(user, len) if len == typed.len() => user,
                Matched::Several => {
                    let why = format!(
                        "More than one person here is called {typed}. Pick them from the @ list."
                    );
                    return refuse(&ctx, &at, why);
                }
                _ => {
                    let why = format!("No one in #{name} is called {typed}.");
                    return refuse(&ctx, &at, why);
                }
            }
        }
    };
    if user == id {
        return refuse(&ctx, &at, "To leave the channel, use /leave.".into());
    }
    if !crate::details::can_remove(&f, private, &id, admin, &user) {
        let why = "You don't have permission to remove people from this channel.";
        return refuse(&ctx, &at, why.into());
    }
    if switched(&ctx, &at) {
        return give_up(&ctx, &at);
    }
    let person = {
        let m = ctx.model.lock().unwrap();
        let known = m.users.get(&user);
        known.map_or_else(|| user.clone(), |u| m.display.names.of(u).to_string())
    };
    let open = SlashOpen::ConfirmRemove {
        user: user.clone(),
        person,
        name,
    };
    question(&ctx, at, open, Confirmed::Remove { channel, user });
}

/// The one person `text` starts with, among those cached, loaded and found by the server, and
/// the bytes their name takes. `Err` is why not.
async fn person<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    text: &str,
) -> Result<(String, usize), String> {
    let word = text.split_whitespace().next().unwrap_or_default();
    let scope = ctx.model.lock().unwrap().edge_scope.clone();
    let mut incomplete = false;
    let mut found = Vec::new();
    if let Some(scope) = scope {
        let search = ctx.source.edge_users_search(&scope, word, FOUND, None);
        match search.await {
            Ok(users) => {
                incomplete = users.len() >= FOUND as usize;
                found = users.into_iter().map(user_record).collect();
            }
            Err(slack_api::Error::Unsupported) => {}
            Err(_) => incomplete = true,
        }
    }
    channels::load_known(ctx);
    let m = ctx.model.lock().unwrap();
    let known = m.channels.known.as_ref().map_or(&[][..], |k| &k.1[..]);
    let all = known.iter().chain(m.users.values()).chain(&found);
    let people = all.filter(|u| !u.deleted).flat_map(names_of);
    match match_names(text, people) {
        Matched::One(id, len) if !incomplete => Ok((id, len)),
        Matched::One(..) => Err(format!(
            "Couldn't check that only one person is called {word}. Pick them from the @ list."
        )),
        Matched::Several => Err(format!(
            "More than one person is called {word}. Pick them from the @ list."
        )),
        Matched::No => Err(format!("No one is called {word}.")),
    }
}

/// Why nothing can be posted to channel `id`.
fn closed(m: &Model, id: &str, name: &str) -> Option<String> {
    if m.refuses_sends(id) {
        return Some(format!("#{name} is archived."));
    }
    let admins = (m.details.posting.get(id))
        .and_then(|p| p.shown)
        .is_some_and(|p| p.post == PostingWho::Admins);
    (admins && !m.self_admin).then(|| format!("Only admins can post in #{name}."))
}

/// `/msg`: finds the target, asks before a mention of everyone there, delivers.
pub(super) async fn message<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    at: Place,
    to: To,
    text: Doc,
) {
    let (to, text) = match to {
        To::Person(typed) => match person(&ctx, &typed).await {
            Ok((id, len)) => (To::User(id), crate::slash::strip(&text, Some(len))),
            Err(why) => return refuse(&ctx, &at, why),
        },
        to => (to, text),
    };
    let channel = {
        let m = ctx.model.lock().unwrap();
        let channel = |id: &str, name: &str| {
            let found = m
                .convs
                .iter()
                .find(|c| c.kind == ConversationKind::Channel && (c.id == id || c.name == name));
            found.map(|c| (c.id.clone(), c.name.clone()))
        };
        match &to {
            To::Channel(id) => {
                Some(channel(id, "").ok_or_else(|| "You are not in that channel.".to_string()))
            }
            To::Named(name) => {
                Some(channel("", name).ok_or_else(|| format!("You are not in #{name}.")))
            }
            To::User(id) if m.users.get(id).is_some_and(|u| u.deleted) => {
                Some(Err("That account is deactivated.".to_string()))
            }
            _ => None,
        }
    };
    let (to, channel) = match channel {
        Some(Err(why)) => return refuse(&ctx, &at, why),
        Some(Ok((id, name))) => (To::Channel(id.clone()), Some((id, name))),
        None => (to, None),
    };
    if let Some((id, name)) = channel
        && !text.is_empty()
    {
        let (why, known) = {
            let m = ctx.model.lock().unwrap();
            let known = m.details.facts.get(&id).map_or(0, |f| f.count);
            (closed(&m, &id, &name), known)
        };
        if let Some(why) = why {
            return refuse(&ctx, &at, why);
        }
        let mut to_ask = Audience {
            name,
            members: known,
            ..Default::default()
        };
        if ask(&to_ask, &text, Sending::default()).is_some() {
            // The count, and whether it is archived.
            if known == 0 && fetch_info(&ctx, &id).await.is_ok() {
                let m = ctx.model.lock().unwrap();
                to_ask.members = m.details.facts.get(&id).map_or(0, |f| f.count);
                if let Some(why) = closed(&m, &id, &to_ask.name) {
                    drop(m);
                    return refuse(&ctx, &at, why);
                }
            }
            if let Some(mention) = ask(&to_ask, &text, Sending::default()) {
                let asked = words(&to_ask, mention);
                let open = SlashOpen::ConfirmSend {
                    title: asked.title,
                    body: asked.body,
                };
                return question(&ctx, at, open, Confirmed::Send(to, text));
            }
        }
    }
    deliver(&ctx, to, Message { at, text });
}

fn deliver<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, to: To, message: Message) {
    if switched(ctx, &message.at) {
        return give_up(ctx, &message.at);
    }
    match to {
        To::User(user) => channels::open_for_message(ctx, user, message),
        To::Channel(id) => arrived(ctx, id, message),
        // Both were resolved before.
        To::Person(_) | To::Named(_) => give_up(ctx, &message.at),
    }
}

/// Conversation `id` is there: shows it and sends the text the normal way, leaving the draft
/// of `id` alone.
pub(super) fn arrived<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    id: String,
    Message { at, text }: Message,
) {
    if switched(ctx, &at) {
        return give_up(ctx, &at);
    }
    if !text.is_empty() && ctx.model.lock().unwrap().refuses_sends(&id) {
        return refuse(ctx, &at, recording::NO_CONVERSATION.into());
    }
    open_recorded(ctx, id.clone());
    if !text.is_empty() {
        send_local(ctx, id, None, Outgoing::Doc(text), false, None, Vec::new());
    }
    if at.pane {
        opening(&mut ctx.model.lock().unwrap(), &at, SlashOpen::LeavePane);
    }
    at.succeeded(ctx);
    ctx.publish();
}
