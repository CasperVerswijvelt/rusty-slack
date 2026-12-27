//! Conversation details (T8): the facts and permissions read once per open, the people and
//! apps with their tabs, the edits (topic, description, rename, invite, remove, archive) and
//! the live events that change them. The state and rules are in `crate::details`.

use super::Command;
use super::channel_admin::{self, ask_rights, keep_rights, load_posting, read_rights, refusal};
use super::serve::{Ctx, SyncError};
use super::users::{fetch_users, user_record};
use crate::channels::person_row;
use crate::details::{
    DetailsTab, Loadable, app_row, normalize_rename_name, rename_error, validate_rename_name,
};
use crate::emoji_names::text_names;
use crate::model::Model;
use crate::refused_forms::{FormKey, FormText};
use crate::source::SlackSource;
use slack_api::ConversationInfo;
use slack_api::EdgeFilter;
use slack_store::ConversationKind;
use slack_store::ConversationRecord;
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::task::JoinHandle;

/// Most pages of people or apps read for one list.
pub(super) const PAGES: usize = 50;

const LOAD_FAILED: &str = "Couldn't load the details.";
const MEMBERS_FAILED: &str = "Couldn't load the members.";
const APPS_FAILED: &str = "Couldn't load the apps.";

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::OpenDetails { conversation, tab } => open(ctx, conversation, tab),
        Command::CloseDetails => {
            ctx.model.lock().unwrap().details.open = None;
            ctx.publish();
        }
        Command::SetDetailsTab(tab) => {
            if let Some(o) = ctx.model.lock().unwrap().details.open.as_mut() {
                o.tab = tab;
            }
            start_tab(ctx);
            ctx.publish();
        }
        Command::SetMemberQuery { query } => {
            if let Some(o) = ctx.model.lock().unwrap().details.open.as_mut() {
                o.query = query;
            }
            ctx.publish();
        }
        Command::SetTopic {
            conversation,
            topic,
        } => drop(set_note(ctx, conversation, topic, false)),
        Command::SetPurpose {
            conversation,
            purpose,
        } => drop(set_note(ctx, conversation, purpose, true)),
        Command::Rename { conversation, name } => drop(rename(ctx, conversation, name)),
        Command::Invite {
            conversation,
            users,
        } => invite(ctx, conversation, users),
        Command::Remove { conversation, user } => drop(remove(ctx, conversation, user)),
        Command::Archive { conversation } => drop(channel_admin::archive(ctx, conversation)),
        _ => {}
    }
}

fn is_dm<S>(ctx: &Ctx<S>, conversation: &str) -> Option<bool> {
    let m = ctx.model.lock().unwrap();
    let kind = m.details_conv(conversation)?.kind;
    Some(kind != ConversationKind::Channel)
}

fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, conversation: String, tab: DetailsTab) {
    let Some(dm) = is_dm(ctx, &conversation) else {
        return;
    };
    let seq = ctx
        .model
        .lock()
        .unwrap()
        .details
        .begin(&conversation, tab, dm);
    start_tab(ctx);
    ctx.publish();
    if !dm {
        if ctx.source.posting_editable() {
            tokio::spawn(load_posting(ctx.clone(), conversation.clone()));
        }
        tokio::spawn(load(ctx.clone(), conversation, seq));
    }
}

/// Starts what the shown tab needs and has not asked for.
fn start_tab<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let todo = ctx.model.lock().unwrap().details.open.as_mut().map(|o| {
        let (members, apps) = o.wants();
        (o.conversation.clone(), o.seq, members, apps)
    });
    let Some((conversation, seq, members, apps)) = todo else {
        return;
    };
    if members {
        tokio::spawn(load_members(ctx.clone(), conversation.clone(), seq));
    }
    if apps {
        tokio::spawn(load_apps(ctx.clone(), conversation, seq));
    }
}

/// A channel opened: its facts load once, for the header topic. One you only visit, also until
/// your membership is known (the join bar) and while it is named by its id. Of an archived one
/// Slack is also asked whether you may unarchive it.
pub(crate) fn on_open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let wanted = {
        let m = ctx.model.lock().unwrap();
        let of = |c: &ConversationRecord| c.id == channel && c.kind == ConversationKind::Channel;
        let listed = m.convs.iter().any(of) && !m.details.facts.contains_key(channel);
        let unknown = (m.details.facts.get(channel)).is_none_or(|f| f.member.is_none());
        // A new jump to it starts from its id again, which may also stand for a DM.
        let visited = !m.convs.iter().any(of)
            && (m.window.visiting.as_ref())
                .is_some_and(|v| of(v) && (unknown || v.name == channel));
        listed || visited
    };
    if wanted {
        spawn_info(ctx, channel.to_string());
    } else {
        ask_archived(ctx, channel);
    }
}

/// Whether you may unarchive the open `channel`, unless Slack said.
fn ask_archived<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let ask = {
        let m = ctx.model.lock().unwrap();
        let facts = m.details.facts.get(channel);
        m.selected.as_deref() == Some(channel)
            && facts.is_some_and(|f| f.archived && f.slack.is_none())
    };
    if ask {
        ask_rights(ctx, channel);
    }
}

fn spawn_info<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    ctx.model
        .lock()
        .unwrap()
        .details
        .info_failed
        .remove(&channel);
    let task = ctx.clone();
    ctx.spawn_pending(async move {
        match fetch_info(&task, &channel).await {
            Err(e @ SyncError::Api(slack_api::Error::InvalidAuth)) => return task.fail(e),
            Err(_) => {
                let mut m = task.model.lock().unwrap();
                m.details.info_failed.insert(channel.clone());
                drop(m);
                task.publish();
            }
            Ok(()) => {}
        }
        ask_archived(&task, &channel);
    });
}

/// `conversations.info` into the facts, and the creator's name; publishes.
pub(super) async fn fetch_info<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
) -> Result<(), SyncError> {
    let since = ctx.model.lock().unwrap().changes.now();
    let info = ctx.source.conversation_info(channel).await?;
    {
        let mut m = ctx.model.lock().unwrap();
        apply_info(&mut m, channel, &info, since);
    }
    ctx.publish();
    let named: BTreeSet<String> = info.creator.into_iter().chain(info.user).collect();
    if !named.is_empty() {
        let missing = ctx.known_users(named)?;
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)?;
        ctx.publish();
    }
    Ok(())
}

/// What `conversations.info` says of `channel`, into the facts, and into the record of a
/// visited one: a jump knows neither its name nor whether it is a DM. Asked at `since`
/// ([`crate::model::LocalChanges::now`]): what changed here later stands.
pub(super) fn apply_info(m: &mut Model, channel: &str, info: &ConversationInfo, since: u64) {
    m.settle_read(channel, info.is_archived, info.is_private, since);
    let archived = m.archived_since(channel, since);
    let private = m.private_since(channel, since).unwrap_or(info.is_private);
    let f = m.details.facts.entry(channel.into()).or_default();
    f.topic = info.topic.value.clone();
    f.purpose = info.purpose.value.clone();
    f.creator = info.creator.clone();
    f.created = info.created;
    f.private = private;
    f.general = info.is_general;
    let now = archived.unwrap_or(info.is_archived);
    if std::mem::replace(&mut f.archived, now) != now {
        f.slack = None;
    }
    f.org_mandatory = info.is_org_mandatory;
    if archived.is_none() || f.member.is_none() {
        f.member = info.is_member.or(f.member);
    }
    match &f.members {
        Some(list) => f.count = list.len() as u32,
        None => f.count = info.num_members.unwrap_or(f.count),
    }
    if m.window.visiting.as_ref().is_some_and(|v| v.id == channel) {
        let mut record = super::link_open::record(channel, info.clone());
        record.is_private = private;
        m.window.visiting = Some(record);
    }
}

/// The facts and Slack's permissions, once per open.
async fn load<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, conversation: String, seq: u64) {
    let (info, rights) = tokio::join!(
        fetch_info(&ctx, &conversation),
        read_rights(&ctx, &conversation)
    );
    let rights = match rights {
        Ok(answer) => answer,
        Err(e) => return ctx.fail(e.into()),
    };
    if let Err(e @ SyncError::Api(slack_api::Error::InvalidAuth)) = info {
        return ctx.fail(e);
    }
    {
        let mut m = ctx.model.lock().unwrap();
        keep_rights(&mut m, &conversation, rights);
        if let Some(o) = m.details.open_for(&conversation, seq) {
            o.perms_done = true;
            o.info_done = info.is_ok();
            o.error = info.is_err().then(|| LOAD_FAILED.to_string());
        }
    }
    ctx.publish();
}

pub(super) enum Found {
    Ids(Vec<String>),
    Users(Vec<slack_api::User>),
}

/// Up to `pages` pages of an edge `users/list` for `channel`, and whether that was all.
async fn edge_all<S: SlackSource>(
    ctx: &Ctx<S>,
    channel: &str,
    filter: EdgeFilter,
    pages: usize,
) -> slack_api::Result<(Vec<slack_api::User>, bool)> {
    let scope = ctx.model.lock().unwrap().edge_scope.clone();
    let scope = scope.ok_or(slack_api::Error::Unsupported)?;
    let mut out = Vec::new();
    let mut marker: Option<String> = None;
    for _ in 0..pages {
        let (page, next) = ctx
            .source
            .edge_channel_users(&scope, channel, filter, marker.as_deref())
            .await?;
        out.extend(page);
        marker = next.filter(|m| !m.is_empty());
        if marker.is_none() {
            return Ok((out, true));
        }
    }
    Ok((out, false))
}

/// The people ids, whether they are all of them, by `conversations.members`; when Slack refuses it for this session
/// (`enterprise_is_restricted`) the edge list gives the people whole (D4).
pub(super) async fn fetch_members<S: SlackSource>(
    ctx: &Ctx<S>,
    channel: &str,
    pages: usize,
) -> slack_api::Result<(Found, bool)> {
    let mut ids = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..pages {
        match ctx
            .source
            .conversation_members(channel, cursor.as_deref())
            .await
        {
            Ok((page, next)) => {
                ids.extend(page);
                cursor = next.filter(|c| !c.is_empty());
                if cursor.is_none() {
                    return Ok((Found::Ids(ids), true));
                }
            }
            Err(slack_api::Error::Slack { code })
                if code == "enterprise_is_restricted" && ids.is_empty() =>
            {
                let (users, all) = edge_all(ctx, channel, EdgeFilter::Everyone, pages).await?;
                return Ok((Found::Users(users), all));
            }
            Err(e) => return Err(e),
        }
    }
    Ok((Found::Ids(ids), false))
}

/// The people of a DM or group DM, from what the sidebar knows.
fn local_members<S>(ctx: &Ctx<S>, conversation: &str) -> Option<Vec<String>> {
    let m = ctx.model.lock().unwrap();
    let c = m.details_conv(conversation)?;
    let mut ids: Vec<String> = m.self_id.iter().cloned().collect();
    match c.kind {
        ConversationKind::Channel => return None,
        ConversationKind::Im => ids.extend(c.dm_peer.clone()),
        ConversationKind::Mpim => ids.extend(c.mpim_members.iter().cloned()),
    }
    ids.dedup();
    Some(ids)
}

async fn load_members<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, conversation: String, seq: u64) {
    let before = changes(&ctx, &conversation);
    let found = match local_members(&ctx, &conversation) {
        Some(ids) => Ok((Found::Ids(ids), true)),
        None => fetch_members(&ctx, &conversation, PAGES).await,
    };
    let r = match found {
        Err(slack_api::Error::InvalidAuth) => {
            return ctx.fail(slack_api::Error::InvalidAuth.into());
        }
        Err(_) => {
            let mut m = ctx.model.lock().unwrap();
            if let Some(o) = m.details.open_for(&conversation, seq) {
                o.members = Loadable::Failed(MEMBERS_FAILED.into());
            }
            drop(m);
            return ctx.publish();
        }
        Ok((found, all)) => {
            let complete = all && changes(&ctx, &conversation) == before;
            show_members(&ctx, &conversation, found, all, complete).await
        }
    };
    match r {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// [`crate::details::Facts::changes`] of `conversation`.
pub(super) fn changes<S>(ctx: &Ctx<S>, conversation: &str) -> u64 {
    let m = ctx.model.lock().unwrap();
    m.details.facts.get(conversation).map_or(0, |f| f.changes)
}

/// The ids of `found`; people the edge list gave whole are kept.
pub(super) fn member_ids<S>(ctx: &Ctx<S>, found: Found) -> Result<Vec<String>, SyncError> {
    Ok(match found {
        Found::Ids(ids) => ids,
        Found::Users(users) => {
            let records: Vec<_> = users.into_iter().map(user_record).collect();
            let ids = records.iter().map(|u| u.id.clone()).collect();
            ctx.add_listed_users(records)?;
            ids
        }
    })
}

/// The list shows with the people known so far; the rest are fetched and fill in.
async fn show_members<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: &str,
    found: Found,
    all: bool,
    complete: bool,
) -> Result<(), SyncError> {
    let ids = member_ids(ctx, found)?;
    let missing = ctx.known_users(ids.iter().cloned().collect())?;
    {
        let mut m = ctx.model.lock().unwrap();
        m.details.set_members(conversation, ids, complete);
        if let Some(f) = m.details.facts.get_mut(conversation) {
            f.cut = !all;
        }
    }
    ctx.publish();
    if !missing.is_empty() {
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)?;
    }
    ctx.model
        .lock()
        .unwrap()
        .details
        .members_named(conversation);
    Ok(())
}

async fn load_apps<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, conversation: String, seq: u64) {
    let apps = match edge_all(&ctx, &conversation, EdgeFilter::Apps, PAGES).await {
        Ok((users, _)) => Loadable::Ready(
            users
                .into_iter()
                .map(|u| app_row(&user_record(u)))
                .collect(),
        ),
        Err(slack_api::Error::InvalidAuth) => {
            return ctx.fail(slack_api::Error::InvalidAuth.into());
        }
        Err(_) => Loadable::Failed(APPS_FAILED.into()),
    };
    if let Some(o) = ctx
        .model
        .lock()
        .unwrap()
        .details
        .open_for(&conversation, seq)
    {
        o.apps = apps;
    }
    ctx.publish();
}

/// A refusal's words: in the modal when it shows `conversation`, else a toast.
fn show_error<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, conversation: &str, text: String) {
    let shown = {
        let mut m = ctx.model.lock().unwrap();
        match m.details.open_on(conversation) {
            Some(o) => {
                o.error = Some(text.clone());
                true
            }
            None => false,
        }
    };
    if shown {
        ctx.publish();
    } else {
        ctx.toast(text, None);
    }
}

/// [`Command::SetTopic`] and [`Command::SetPurpose`]: shown at once, put back with a toast
/// when Slack refuses.
pub(super) fn set_note<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: String,
    text: String,
    purpose: bool,
) -> Option<JoinHandle<bool>> {
    if !ctx.has_conversation(&conversation) {
        return None;
    }
    let key = match purpose {
        true => FormKey::Description(conversation.clone()),
        false => FormKey::Topic(conversation.clone()),
    };
    let typed = text.clone();
    let attempt = ctx.model.lock().unwrap().refused_forms.sending(&key);
    let text = text_names(&text, &ctx.model.lock().unwrap().emoji);
    let prev = {
        let mut m = ctx.model.lock().unwrap();
        let f = m.details.facts.entry(conversation.clone()).or_default();
        let slot = if purpose {
            &mut f.purpose
        } else {
            &mut f.topic
        };
        std::mem::replace(slot, text.clone())
    };
    ctx.publish();
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        let r = if purpose {
            ctx.source.set_purpose(&conversation, &text).await
        } else {
            ctx.source.set_topic(&conversation, &text).await
        };
        let Err(e) = r else { return true };
        {
            let mut m = ctx.model.lock().unwrap();
            (m.refused_forms).refused(&key, attempt, FormText::Text(typed));
            if let Some(f) = m.details.facts.get_mut(&conversation) {
                let slot = if purpose {
                    &mut f.purpose
                } else {
                    &mut f.topic
                };
                // A change since is left alone.
                if *slot == text {
                    *slot = prev;
                }
            }
        }
        let words = match &e {
            slack_api::Error::Slack { code } if code == "too_long" => {
                "That is too long. Topics and descriptions can have up to 250 characters.".into()
            }
            _ if purpose => {
                let other = "Couldn't save the description. Try again.";
                refusal(&e, "change this description", other)
            }
            _ => refusal(
                &e,
                "change this topic",
                "Couldn't save the topic. Try again.",
            ),
        };
        ctx.write_failed(e, Some(&words));
        false
    }))
}

/// Puts `name` on the sidebar row of `conversation` and in the loaded channel list; whether
/// either changed.
fn apply_rename<S>(ctx: &Ctx<S>, conversation: &str, name: &str) -> Result<bool, SyncError> {
    let convs = {
        let mut m = ctx.model.lock().unwrap();
        let listed = m.channels.rename(conversation, name);
        let Some(c) = m.convs.iter_mut().find(|c| c.id == conversation) else {
            return Ok(listed);
        };
        if c.name == name {
            return Ok(listed);
        }
        c.name = name.into();
        m.convs.clone()
    };
    ctx.store.lock().unwrap().replace_conversations(&convs)?;
    Ok(true)
}

/// [`Command::Rename`]: checked here (D8), then written; the row changes once Slack accepts.
pub(super) fn rename<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: String,
    raw: String,
) -> Option<JoinHandle<bool>> {
    let name = normalize_rename_name(&raw);
    let current = {
        let m = ctx.model.lock().unwrap();
        m.convs
            .iter()
            .find(|c| c.id == conversation)
            .map(|c| c.name.clone())
    };
    let current = current?;
    if name == current {
        return None;
    }
    if let Err(words) = validate_rename_name(&name) {
        show_error(ctx, &conversation, words.into());
        return None;
    }
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        match ctx.source.conversation_rename(&conversation, &name).await {
            Ok(stored) => {
                if let Some(o) = ctx.model.lock().unwrap().details.open_on(&conversation) {
                    o.error = None;
                }
                match apply_rename(&ctx, &conversation, &stored) {
                    Ok(_) => ctx.publish(),
                    Err(e) => ctx.fail(e),
                }
                return true;
            }
            Err(e @ slack_api::Error::InvalidAuth) => ctx.fail(e.into()),
            Err(slack_api::Error::Slack { code }) => {
                show_error(&ctx, &conversation, rename_error(&code, &name))
            }
            Err(_) => show_error(&ctx, &conversation, rename_error("", &name)),
        }
        false
    }))
}

/// The people named are fetched when unknown, then the view publishes.
pub(super) async fn name_people<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, ids: Vec<String>) {
    let r = async {
        let missing = ctx.known_users(ids.into_iter().collect())?;
        let fetched = fetch_users(&ctx.source, missing).await?;
        ctx.add_users(fetched)
    }
    .await;
    match r {
        Ok(()) => ctx.publish(),
        Err(e) => ctx.fail(e),
    }
}

/// `conversations.invite`; on success the people are in the list and the view publishes.
pub(super) async fn invite_people<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: &str,
    users: &[String],
) -> slack_api::Result<()> {
    ctx.source.conversation_invite(conversation, users).await?;
    add_people(ctx, conversation, users);
    Ok(())
}

pub(super) fn add_people<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: &str,
    users: &[String],
) {
    (ctx.model.lock().unwrap().details).add_members(conversation, users);
    ctx.publish();
}

/// Why an invite was refused.
pub(super) fn invite_words(e: &slack_api::Error) -> String {
    let over = [
        ("already_in_channel", "They are already in this channel."),
        ("cant_invite", "They can't be added to this channel."),
        (
            "org_user_not_in_team",
            "They can't be added to this channel.",
        ),
        ("user_is_restricted", "Guest accounts can't do this."),
        (
            "ura_max_channels",
            "A guest in this list can't join more channels.",
        ),
    ];
    let other = "Couldn't add people. Try again.";
    crate::refusal::why(e, "add people to this channel", &over, other)
}

/// Keeps the people "Add people" held, as its pills draw them.
fn keep_people(m: &mut Model, key: &FormKey, attempt: u64, users: &[String]) {
    let names = m.display.names;
    let people = users.iter().filter_map(|id| m.users.get(id));
    let people = people.map(|u| person_row(u, None, names, None)).collect();
    (m.refused_forms).refused(key, attempt, FormText::People(people));
}

/// [`Command::Invite`]: the people join the list once Slack accepts.
fn invite<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, conversation: String, users: Vec<String>) {
    if users.is_empty() || !ctx.has_conversation(&conversation) {
        return;
    }
    let key = FormKey::People(conversation.clone());
    let attempt = ctx.model.lock().unwrap().refused_forms.sending(&key);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match invite_people(&ctx, &conversation, &users).await {
            Ok(()) => name_people(&ctx, users).await,
            Err(e) => {
                keep_people(&mut ctx.model.lock().unwrap(), &key, attempt, &users);
                let words = invite_words(&e);
                ctx.write_failed(e, Some(&words));
            }
        }
    });
}

/// [`Command::Remove`]: gone from the list at once, back with a toast when Slack refuses.
pub(super) fn remove<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: String,
    user: String,
) -> Option<JoinHandle<bool>> {
    let removed = {
        let mut m = ctx.model.lock().unwrap();
        if m.self_id.as_deref() == Some(user.as_str()) || m.details_conv(&conversation).is_none() {
            return None;
        }
        m.details.remove_member(&conversation, &user)
    };
    ctx.publish();
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        let Err(e) = ctx.source.conversation_kick(&conversation, &user).await else {
            return true;
        };
        if removed {
            ctx.model
                .lock()
                .unwrap()
                .details
                .add_members(&conversation, std::slice::from_ref(&user));
        }
        let over = [
            (
                "cant_kick_from_general",
                "You can't remove people from #general.",
            ),
            ("not_in_channel", "They are not in this channel."),
        ];
        let what = "remove people from this channel";
        let words = crate::refusal::why(&e, what, &over, "Couldn't remove them. Try again.");
        ctx.write_failed(e, Some(&words));
        false
    }))
}

/// A live `channel_rename`: the row and the open details take the name.
pub(crate) fn on_renamed<S>(ctx: &Ctx<S>, channel: &str, name: &str) -> Result<bool, SyncError> {
    apply_rename(ctx, channel, name)
}

/// A live `member_joined_channel` or `member_left_channel`.
pub(crate) fn on_member<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    user: String,
    joined: bool,
) -> bool {
    let (changed, unknown) = {
        let mut m = ctx.model.lock().unwrap();
        let mut changed = m.details.member_event(channel, &user, joined);
        // Leaving yourself ends the actions only a member has (Leave, Edit topic, Add people).
        if !joined
            && m.self_id.as_deref() == Some(user.as_str())
            && let Some(f) = m.details.facts.get_mut(channel)
            && f.member == Some(true)
        {
            f.member = Some(false);
            changed = true;
        }
        (changed, joined && !m.users.contains_key(&user))
    };
    if changed && unknown {
        tokio::spawn(crate::realtime_messages::fetch_authors(
            ctx.clone(),
            vec![user],
        ));
    }
    changed
}

/// A `channel_topic` or `channel_purpose` system message: the facts of a conversation read
/// before are read again, so the header and the open details show the new text.
pub(crate) fn on_note_message<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let known = ctx
        .model
        .lock()
        .unwrap()
        .details
        .facts
        .contains_key(channel);
    if known {
        spawn_info(ctx, channel.to_string());
    }
}
