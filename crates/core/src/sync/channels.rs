//! Channel browser, join, leave and create (D14, D18), and new message (D13). Joins, creates
//! and opened DMs insert the conversation before opening it; the realtime `Joined` and `Left`
//! events that follow change nothing more.

use super::closed_dms;
use super::full::sync_fresh;
use super::new_message;
use super::outgoing::send_outgoing;
use super::serve::{open_recorded, user_message};
use super::slash_write;
use super::{Command, Ctx, SyncError, conv_record, fetch_users};
use crate::channels::{
    ADD_PEOPLE_LIMIT, BrowseChoices, BrowseKind, CreateChannelState, NameError, match_people,
    normalize_channel_name, validate_channel_name,
};
use crate::compose::Outgoing;
use crate::model::{Change, Model};
use crate::nav::{NavDir, NavTarget, next_row};
use crate::source::SlackSource;
use slack_api::{ChannelInfo, ChannelListing, Conversation, ConversationKind as Kind};
use slack_store::{ConversationKind, ConversationRecord, UserRecord};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use tokio::task::JoinHandle;

/// Channels per `conversations.list` page (D14).
const BROWSE_PAGE: u32 = 200;
/// Most `conversations.list` pages per run (D14): 2000 public channels, and room for the private
/// ones that come along.
const BROWSE_PAGES: usize = 15;
/// Most pages when the archived channels are asked for.
const ARCHIVED_PAGES: usize = 30;
/// Most other people in a group DM (`conversations.open`).
pub const MPIM_MAX: usize = 8;
const NAME_TAKEN: &str = "That name is already taken by a channel, username, or user group.";

/// The channel and new message commands; others are not sent here.
pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::BrowseChannels { query } => browse(ctx, query),
        Command::BrowseSortBy(sort) => choose(ctx, |c| c.sort = sort),
        Command::BrowseKindOf(kind) => choose(ctx, |c| c.kind = kind),
        Command::BrowseHideMine(hide) => choose(ctx, |c| c.hide_mine = hide),
        Command::CloseBrowser => {
            ctx.model.lock().unwrap().channels.query = None;
            ctx.publish();
        }
        Command::Join { channel } => join(ctx, channel),
        Command::JoinShown { channel } => join_shown(ctx, channel),
        Command::Leave { channel } => drop(leave(ctx, channel)),
        Command::CreateChannel { name, private } => create(ctx, name, private),
        Command::CloseCreateChannel => {
            ctx.model.lock().unwrap().channels.create = None;
            ctx.publish();
        }
        Command::PeopleSearch { query } => people(ctx, &query, false, |m, found| {
            m.channels.people = found;
            m.channels.people_for.clone_from(&query);
        }),
        Command::AddPeopleSearch {
            conversation,
            query,
            picked,
        } => people(ctx, &query, false, |m, found| {
            m.channels.add_people_for.clone_from(&query);
            let members = m
                .details
                .facts
                .get(&conversation)
                .and_then(|f| f.members.as_deref())
                .unwrap_or(&[]);
            m.channels.add_people = found
                .into_iter()
                .filter(|u| !picked.contains(&u.id))
                .take(ADD_PEOPLE_LIMIT)
                .map(|u| {
                    let member = members.contains(&u.id);
                    (u, member)
                })
                .collect();
        }),
        Command::OpenDm { users } => open_dm(ctx, users, Then::Open),
        Command::OpenDmAndSend { users, text } => {
            open_dm(ctx, users, Then::Send(Outgoing::Text(text)))
        }
        Command::OpenDmAndSendDoc { users, doc } if new_message::start_opening(ctx) => {
            crate::unsent::keep_new_message(ctx);
            open_dm(ctx, users, Then::Pane(Outgoing::Doc(doc)))
        }
        _ => {}
    }
}

/// Shows the browser for `query`; the list loads at the first open of the run (or again
/// after it failed outright).
fn browse<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, query: String) {
    ctx.model.lock().unwrap().channels.query = Some(query);
    load_shown(ctx);
}

/// Changes the browser's sort or filters.
fn choose<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, change: impl FnOnce(&mut BrowseChoices)) {
    change(&mut ctx.model.lock().unwrap().channels.choices);
    load_shown(ctx);
}

/// Publishes, then loads what the open browser lists and has not got.
fn load_shown<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let archived = {
        let m = ctx.model.lock().unwrap();
        m.channels.query.is_some() && m.channels.choices.kind == BrowseKind::Archived
    };
    if archived {
        start_load(ctx, true);
    }
    load_channel_list(ctx);
}

/// Publishes, then loads the team's channels unless they are loaded or loading.
pub(crate) fn load_channel_list<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    start_load(ctx, false);
    ctx.publish();
}

/// Starts the load of one of the two lists, unless it is loaded or loading.
fn start_load<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, archived: bool) {
    {
        let mut m = ctx.model.lock().unwrap();
        let c = &mut m.channels;
        let list = if archived { &c.archived } else { &c.open };
        if list.list.is_some() || list.loading {
            return;
        }
        let list = c.load_mut(archived);
        list.loading = true;
        list.error = None;
    }
    tokio::spawn(load_list(ctx.clone(), archived));
}

/// Up to [`BROWSE_PAGES`] pages ([`ARCHIVED_PAGES`] with the archived ones, as the live
/// channels come along), until the cursor is empty or repeats; a channel listed twice keeps its
/// first place. A failed page keeps the pages before it.
async fn load_list<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, archived: bool) {
    let listing = ChannelListing {
        private: true,
        archived,
    };
    let pages = if archived {
        ARCHIVED_PAGES
    } else {
        BROWSE_PAGES
    };
    let since = ctx.model.lock().unwrap().changes.now();
    let mut all: Vec<ChannelInfo> = Vec::new();
    let mut ids = HashSet::new();
    let mut cursors = HashSet::new();
    let mut cursor: Option<String> = None;
    let mut failed = None;
    for _ in 0..pages {
        match ctx
            .source
            .conversations_list(cursor.as_deref(), BROWSE_PAGE, listing)
            .await
        {
            Ok(page) => {
                all.extend(
                    page.channels
                        .into_iter()
                        .filter(|c| ids.insert(c.id.clone())),
                );
                cursor = page.next_cursor.filter(|c| cursors.insert(c.clone()));
                if cursor.is_none() {
                    break;
                }
            }
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    {
        let mut m = ctx.model.lock().unwrap();
        let c = m.channels.load_mut(archived);
        c.loading = false;
        match failed {
            Some(e) if all.is_empty() => c.error = Some(user_message(&e.into())),
            failed => {
                // A page failed, or more remain after the cap.
                c.partial = failed.is_some() || cursor.is_some();
                for c in &all {
                    m.settle_read(&c.id, c.is_archived, c.is_private, since);
                }
                all.retain(|c| c.is_archived == archived);
                m.channels.load_mut(archived).list = Some(all);
                m.relist(since);
            }
        }
    }
    ctx.publish();
}

/// `#name` of a channel the browser or sidebar knows, else "the channel".
fn label<S>(ctx: &Ctx<S>, channel: &str) -> String {
    let m = ctx.model.lock().unwrap();
    let listed = m
        .channels
        .list()
        .into_iter()
        .flatten()
        .find(|c| c.id == channel);
    let name = listed
        .map(|c| c.name.as_str())
        .or_else(|| m.details_conv(channel).map(|c| c.name.as_str()));
    match name {
        Some(n) if !n.is_empty() => format!("#{n}"),
        _ => "the channel".into(),
    }
}

/// Joins `channel` and opens it, closing the browser. One already joined just opens. Joined
/// from the search results, the results stay and its row shows as joined.
fn join<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    if ctx
        .model
        .lock()
        .unwrap()
        .convs
        .iter()
        .any(|c| c.id == channel)
    {
        ctx.model.lock().unwrap().channels.query = None;
        open_recorded(ctx, channel);
        return;
    }
    let from_search = {
        let m = ctx.model.lock().unwrap();
        m.search.is_some() && m.channels.query.is_none()
    };
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match ctx.source.join(&channel).await {
            Ok(info) => {
                let id = insert_channel(&ctx, &info);
                if from_search {
                    return ctx.publish();
                }
                ctx.model.lock().unwrap().channels.query = None;
                open_recorded(&ctx, id);
            }
            Err(e) => join_failed(&ctx, &channel, e),
        }
    });
}

fn join_failed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str, e: slack_api::Error) {
    let text = format!("Couldn't join {}. Try again.", label(ctx, channel));
    ctx.write_failed(e, Some(&text));
}

/// [`Command::JoinShown`]: the channel stays as it is on screen and enters the sidebar.
fn join_shown<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: String) {
    if !ctx
        .model
        .lock()
        .unwrap()
        .channels
        .joining
        .insert(channel.clone())
    {
        return;
    }
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let joined = ctx.source.join(&channel).await;
        ctx.model.lock().unwrap().channels.joining.remove(&channel);
        match joined {
            Ok(info) => {
                insert_channel(&ctx, &info);
                ctx.publish();
            }
            Err(e) => {
                join_failed(&ctx, &channel, e);
                ctx.publish();
            }
        }
    });
}

/// Adds a joined or created channel to the sidebar, the cache and the browser list; its id.
fn insert_channel<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, info: &ChannelInfo) -> String {
    let rec = add_channel(&mut ctx.model.lock().unwrap(), info);
    put_conv(ctx, rec)
}

/// Adds a channel you are in to the sidebar and the browser list. The row goes to the cache with
/// [`put_conv`].
pub(super) fn add_channel(m: &mut Model, info: &ChannelInfo) -> ConversationRecord {
    let conv = Conversation {
        id: info.id.clone(),
        name: info.name.clone(),
        kind: Kind::Channel,
        is_private: info.is_private,
        is_archived: false,
        is_member: true,
        is_open: None,
        is_general: None,
        user: None,
        members: Vec::new(),
        latest: None,
        last_read: None,
    };
    let rec = conv_record(&conv, None, m.self_id.as_deref().unwrap_or_default());
    let listed = m.channels.list().map(|l| l.iter().any(|c| c.id == info.id));
    if listed == Some(false) {
        m.channels.place(ChannelInfo {
            is_archived: false,
            ..info.clone()
        });
    }
    m.joined(rec.clone());
    rec
}

/// Stores `rec`; its id.
pub(super) fn put_conv<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    rec: ConversationRecord,
) -> String {
    let stored = ctx
        .store
        .lock()
        .unwrap()
        .put_conversations(std::slice::from_ref(&rec));
    if let Err(e) = stored {
        ctx.fail(e.into());
    }
    rec.id
}

/// Writes the sidebar's conversations to the cache.
pub(super) fn persist<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let convs = ctx.model.lock().unwrap().convs.clone();
    let stored = ctx.store.lock().unwrap().replace_conversations(&convs);
    if let Err(e) = stored {
        ctx.fail(e.into());
    }
}

/// The sidebar row after `channel` in the shown sidebar, else the one before; `None` when
/// `channel` is not shown or alone.
pub(super) fn neighbour(order: &[NavTarget], channel: &str) -> Option<String> {
    let rows: Vec<NavTarget> = order
        .iter()
        .filter(|t| matches!(t, NavTarget::Conversation(_)))
        .cloned()
        .collect();
    let at = NavTarget::Conversation(channel.into());
    if !rows.contains(&at) {
        return None;
    }
    [NavDir::Down, NavDir::Up]
        .into_iter()
        .find_map(|dir| match next_row(&rows, Some(&at), dir) {
            Some(NavTarget::Conversation(id)) => Some(id),
            _ => None,
        })
}

/// Leaves `channel` at once: its row goes and, when it was open, the next row opens. Slack is
/// told after; a refusal puts the row back with a toast. The handle answers whether Slack took
/// it; `None` when nothing was sent.
pub(super) fn leave<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
) -> Option<JoinHandle<bool>> {
    let order = ctx.shared.view.lock().unwrap().sidebar_order();
    let (rec, at, next, id) = {
        let mut m = ctx.model.lock().unwrap();
        let at = m.convs.iter().position(|c| c.id == channel)?;
        if m.convs[at].kind != ConversationKind::Channel {
            return None;
        }
        let rec = m.convs[at].clone();
        let open = m.selected.as_deref() == Some(&channel) && m.views.shown.is_none();
        let next = open.then(|| neighbour(&order, &channel)).flatten();
        if open {
            super::back::abandon(&mut m);
        }
        m.left(&channel);
        let id = m.changes.begin(Change::Member(channel.clone(), false));
        (rec, at, next, id)
    };
    persist(ctx);
    ctx.publish();
    if let Some(next) = next {
        open_recorded(ctx, next);
    }
    let ctx = ctx.clone();
    Some(tokio::spawn(async move {
        let Err(e) = ctx.source.leave(&channel).await else {
            let mut m = ctx.model.lock().unwrap();
            m.changes.settle(id, true);
            // Nobody can find it from outside.
            if rec.is_private {
                m.forget_channel(&channel);
            }
            drop(m);
            ctx.publish();
            return true;
        };
        {
            let mut m = ctx.model.lock().unwrap();
            m.changes.settle(id, false);
            if !m.convs.iter().any(|c| c.id == channel) {
                let at = at.min(m.convs.len());
                m.convs.insert(at, rec.clone());
            }
        }
        persist(&ctx);
        let name = format!("#{}", rec.name);
        let text = match &e {
            slack_api::Error::Slack { code } if code == "cant_leave_general" => {
                format!("You can't leave {name}.")
            }
            _ => format!("Couldn't leave {name}. Try again."),
        };
        ctx.write_failed(e, Some(&text));
        // A sync during the call dropped the row it read: the one put back is the old one.
        tokio::spawn(sync_fresh(ctx));
        false
    }))
}

/// The create modal's error for a refused `conversations.create`.
fn create_error(e: slack_api::Error) -> String {
    match &e {
        slack_api::Error::Slack { code } => match code.as_str() {
            "name_taken" => NAME_TAKEN.into(),
            "invalid_name_maxlength" => NameError::TooLong.message().into(),
            "invalid_name_required" => NameError::Empty.message().into(),
            c if c.starts_with("invalid_name") => NameError::Invalid.message().into(),
            "restricted_action" => "You don't have permission to create channels.".into(),
            _ => user_message(&SyncError::Api(e)),
        },
        _ => user_message(&SyncError::Api(e)),
    }
}

/// Creates channel `name` (normalised first). A refusal shows in the modal's state; success
/// clears that state and opens the channel.
fn create<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, name: String, private: bool) {
    let name = normalize_channel_name(&name);
    {
        let mut m = ctx.model.lock().unwrap();
        if m.channels.create.as_ref().is_some_and(|c| c.busy) {
            return;
        }
        let error = validate_channel_name(&name)
            .err()
            .map(|e| e.message().to_string());
        let busy = error.is_none();
        m.channels.create = Some(CreateChannelState { error, busy });
        if !busy {
            drop(m);
            return ctx.publish();
        }
    }
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        match ctx.source.create_channel(&name, private).await {
            Ok(info) => {
                let id = insert_channel(&ctx, &info);
                ctx.model.lock().unwrap().channels.create = None;
                open_recorded(&ctx, id);
            }
            Err(e @ slack_api::Error::InvalidAuth) => ctx.write_failed(e, None),
            Err(e) => {
                ctx.model.lock().unwrap().channels.create = Some(CreateChannelState {
                    error: Some(create_error(e)),
                    busy: false,
                });
                ctx.publish();
            }
        }
    });
}

/// Reads the cached users for a people search: once per picker, and again when users change.
pub(crate) fn load_known<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let users_gen = {
        let m = ctx.model.lock().unwrap();
        let users_gen = m.users.generation;
        if m.channels.known.as_ref().is_some_and(|k| k.0 == users_gen) {
            return;
        }
        users_gen
    };
    let users = ctx.store.lock().unwrap().known_users().unwrap_or_default();
    ctx.model.lock().unwrap().set_known(users_gen, users);
}

/// The people matching `query` among the cached and loaded users (D13).
pub(super) fn people<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    query: &str,
    without_vips: bool,
    keep: impl FnOnce(&mut crate::model::Model, Vec<UserRecord>),
) {
    if !query.trim().is_empty() {
        load_known(ctx);
    }
    {
        let mut m = ctx.model.lock().unwrap();
        let known = m.channels.known.as_ref().map_or(&[][..], |k| &k.1[..]);
        let mut all: HashMap<&str, &UserRecord> =
            known.iter().map(|u| (u.id.as_str(), u)).collect();
        // Loaded users are the newest.
        all.extend(m.users.values().map(|u| (u.id.as_str(), u)));
        if without_vips {
            all.retain(|id, _| !m.vip.has(id));
        }
        let found = match_people(
            all.into_values(),
            query,
            m.self_id.as_deref(),
            m.display.names,
        );
        keep(&mut m, found);
    }
    ctx.publish();
}

/// What follows the open.
enum Then {
    Open,
    Send(Outgoing),
    /// The New message pane's Send, with its files.
    Pane(Outgoing),
    /// `/msg`.
    Slash(Box<slash_write::Message>),
}

/// `/msg` to `user`: opens the DM, then delivers.
pub(super) fn open_for_message<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    user: String,
    message: slash_write::Message,
) {
    open_dm(ctx, vec![user], Then::Slash(Box::new(message)));
}

/// Opens the conversation, then does `then` with it.
fn opened<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String, then: Then) {
    match then {
        Then::Open => {
            open_recorded(ctx, id);
        }
        Then::Send(out) => {
            open_recorded(ctx, id.clone());
            send_outgoing(ctx, id, None, out, false);
        }
        Then::Pane(out) => new_message::deliver(ctx, id, out),
        Then::Slash(message) => slash_write::arrived(ctx, id, *message),
    }
}

/// Opens the DM with one person, or the group DM with 2 to [`MPIM_MAX`]: a DM the sidebar
/// shows opens at once; others go through `conversations.open` and are added when new.
fn open_dm<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, users: Vec<String>, then: Then) {
    let mut seen = BTreeSet::new();
    let users: Vec<String> = users
        .into_iter()
        .filter(|u| seen.insert(u.clone()))
        .collect();
    let pane = matches!(then, Then::Pane(_));
    if users.is_empty() || users.len() > MPIM_MAX {
        if pane {
            new_message::open_failed(ctx, false);
        }
        if users.is_empty() {
            return;
        }
        return ctx.toast(
            format!("A group DM can have up to {MPIM_MAX} other people."),
            None,
        );
    }
    let shown = {
        let mut m = ctx.model.lock().unwrap();
        m.channels.people.clear();
        m.channels.people_for.clear();
        m.channels.known = None;
        // Message in a profile popover: it closes with the open.
        m.profile = None;
        m.full_profile.open = None;
        let me = m.self_id.as_deref();
        let others: BTreeSet<&str> = users
            .iter()
            .map(String::as_str)
            .filter(|u| Some(*u) != me)
            .collect();
        let same = |c: &ConversationRecord| match c.kind {
            ConversationKind::Im => users.len() == 1 && c.dm_peer.as_deref() == Some(&users[0]),
            ConversationKind::Mpim => {
                users.len() > 1
                    && c.mpim_members
                        .iter()
                        .map(String::as_str)
                        .collect::<BTreeSet<_>>()
                        == others
            }
            ConversationKind::Channel => false,
        };
        m.convs
            .iter()
            .find(|c| same(c) && !m.closed.contains(&c.id))
            .map(|c| c.id.clone())
    };
    if let Some(id) = shown {
        return opened(ctx, id, then);
    }
    ctx.publish();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let id = match ctx.source.open_conversation(&users).await {
            Ok(id) => id,
            Err(e) => {
                if pane {
                    // Signed out, the pane is gone: the next start brings it back.
                    new_message::open_failed(&ctx, matches!(e, slack_api::Error::InvalidAuth));
                }
                if let Then::Slash(message) = &then {
                    message.failed(&ctx);
                }
                return ctx.write_failed(e, Some("Couldn't open the conversation. Try again."));
            }
        };
        closed_dms::opened(&ctx, &id);
        let known = {
            let m = ctx.model.lock().unwrap();
            m.convs.iter().any(|c| c.id == id)
        };
        // The reply has the id only: a group DM's members and name come with the next sync.
        if !known && users.len() > 1 {
            sync_fresh(ctx.clone()).await;
        }
        let added = !ctx.has_conversation(&id);
        if added {
            insert_dm(&ctx, &id, &users);
        }
        opened(&ctx, id, then);
        if added {
            load_users(&ctx, users).await;
        }
    });
}

/// Adds a DM (one user) or group DM Slack just opened to the sidebar and the cache.
fn insert_dm<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str, users: &[String]) {
    let single = users.len() == 1;
    let conv = Conversation {
        id: id.into(),
        name: String::new(),
        kind: if single { Kind::Im } else { Kind::Mpim },
        is_private: true,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        is_general: None,
        user: single.then(|| users[0].clone()),
        members: if single { Vec::new() } else { users.to_vec() },
        latest: None,
        last_read: None,
    };
    let rec = {
        let mut m = ctx.model.lock().unwrap();
        let rec = conv_record(&conv, None, m.self_id.as_deref().unwrap_or_default());
        m.joined(rec.clone());
        rec
    };
    put_conv(ctx, rec);
}

/// Loads the named users from the cache, else from Slack, so the new row has their names.
async fn load_users<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, users: Vec<String>) {
    let Ok(missing) = ctx.known_users(users.into_iter().collect()) else {
        return;
    };
    if !missing.is_empty()
        && let Ok(fetched) = fetch_users(&ctx.source, missing).await
    {
        let _ = ctx.add_users(fetched);
    }
    ctx.publish();
}
