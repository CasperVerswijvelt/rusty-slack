//! The menu of an app's control: opening it, searching in it, and its picks. Searches only read.
//! A menu of one sends with [`Command::UseControl`], the picks of several when it closes.
//!
//! [`Command::SearchControlOptions`]: Opens the menu of control `id` ([`ViewState::control_menu`]) and lists what fits `query`,
//! empty at first; sent again at each change of its search field. One menu is open at a
//! time. Works for every [`crate::interact::control::Kind::Menu`], its own options included.
//! The same query again does nothing, but after a failure it asks again.
//!
//! [`Command::ToggleControlOption`]: Adds a row to the picks of the open multi menu `id`, or takes it away. Nothing is sent:
//! [`Command::CloseControlMenu`] sends the picks. A menu of one sends its row's `choice` at
//! once, with [`Command::UseControl`].
//!
//! [`Command::CloseControlMenu`]: Closes the open menu. With `send`, the picks of a multi menu go to the app as a
//! [`Command::UseControl`] would, when they differ from what the control has; else they are
//! dropped. A control with a confirm is only sent with `confirmed`: the user said yes to it.
//! A [`Command::UseControl`] of a menu of one may still follow.

use super::Command;
use super::channels::{load_channel_list, load_known};
use super::element_records::option_groups;
use super::interact::use_control;
use super::serve::Ctx;
use super::users::user_record;
use crate::interact::ControlId;
use crate::interact::action::legacy_suggestion;
use crate::interact::menu::MenuQuery;
use crate::interact::options::{Fetch, Menu};
use crate::model::{Model, takes_public};
use crate::source::SlackSource;
use slack_api::{AttachmentSuggestions, BlockSuggestions, ElementValue, Error};
use slack_store::SelectSourceRecord;
use std::sync::Arc;
use tokio::time::Duration;

/// How long typing rests before Slack or the app is asked.
pub(super) const REST: Duration = Duration::from_millis(200);
/// People asked for per search.
const PEOPLE: u32 = 25;

/// What a search asks for beyond what is known here.
enum Ask {
    Nothing,
    /// The cached people only.
    Known,
    People,
    Channels,
    Block(BlockSuggestions),
    Legacy(AttachmentSuggestions),
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::SearchControlOptions { id, query } => search(ctx, id, query),
        Command::ToggleControlOption { id, key } => {
            if let Some(menu) = open_menu(&mut ctx.model.lock().unwrap(), &id) {
                menu.toggle(key);
            }
            ctx.publish();
        }
        Command::CloseControlMenu { send, confirmed } => {
            let used = {
                let mut m = ctx.model.lock().unwrap();
                m.uses.menu.as_mut().and_then(|x| x.close(send, confirmed))
            };
            match used {
                Some((id, stamp, choice)) => use_control(ctx, id, stamp, choice),
                None => ctx.publish(),
            }
        }
        _ => {}
    }
}

fn open_menu<'a>(m: &'a mut Model, id: &ControlId) -> Option<&'a mut Menu> {
    m.uses
        .menu
        .as_mut()
        .filter(|menu| menu.open && menu.id == *id)
}

fn search<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: ControlId, query: MenuQuery) {
    let begun = begin(&mut ctx.model.lock().unwrap(), id, query);
    let Some((ask, seq)) = begun else {
        ctx.publish();
        return;
    };
    match ask {
        Ask::Nothing => ctx.publish(),
        // Publishes too, and loads the list once per run.
        Ask::Channels => load_channel_list(ctx),
        Ask::Known => {
            load_known(ctx);
            ctx.publish();
        }
        Ask::People => {
            load_known(ctx);
            ctx.publish();
            tokio::spawn(answer(ctx.clone(), Ask::People, seq));
        }
        ask => {
            ctx.publish();
            tokio::spawn(answer(ctx.clone(), ask, seq));
        }
    }
}

/// Whether the menu lists the team's public channels.
fn lists_channels(source: &SelectSourceRecord) -> bool {
    match source {
        SelectSourceRecord::Channels => true,
        SelectSourceRecord::Conversations { filter } => takes_public(filter.as_ref()),
        _ => false,
    }
}

/// Opens the menu, or gives the open one its new query. `None` when there is nothing to search.
fn begin(m: &mut Model, id: ControlId, query: MenuQuery) -> Option<(Ask, u64)> {
    if !m.uses.on {
        return None;
    }
    let target = m.menu_target(&id);
    let no_channels = m.channels.open.error.is_some();
    let stamp = target.as_ref().map(|t| t.stamp);
    let same = open_menu(m, &id).filter(|menu| Some(menu.stamp) == stamp);
    if let Some(menu) = same
        && menu.query.0.trim() == query.0.trim()
        && menu.fetch != Fetch::Failed
        && !(no_channels && lists_channels(&menu.select().source))
    {
        menu.rev += u64::from(menu.query != query);
        menu.query = query;
        return None;
    }
    let target = target?;
    let (app, rec) = (target.app.clone(), target.rec.clone());
    let reopen = open_menu(m, &id).is_none_or(|menu| Some(menu.stamp) != stamp);
    if reopen {
        m.uses.menu = Some(Menu::new(id, target)?);
    }
    m.uses.searches += 1;
    let seq = m.uses.searches;
    let menu = m.uses.menu.as_mut()?;
    menu.query = query;
    menu.seq = seq;
    menu.rev += 1;
    menu.people.clear();
    let typed = menu.query.0.trim().to_string();
    let s = menu.select();
    let ask = match &s.source {
        SelectSourceRecord::External { .. } if menu.too_short().is_some() => Ask::Nothing,
        SelectSourceRecord::External { .. } if s.info.legacy.is_some() => {
            let legacy = s.info.legacy.as_ref()?;
            Ask::Legacy(AttachmentSuggestions {
                bot_id: app.bot_id,
                payload: legacy_suggestion(&rec?, legacy, &typed)?,
            })
        }
        SelectSourceRecord::External { .. } => Ask::Block(BlockSuggestions {
            app,
            container: menu.id.container(),
            block_id: s.info.block_id.clone()?,
            action_id: s.info.action_id.clone()?,
            query: ElementValue(typed),
        }),
        SelectSourceRecord::Users if typed.is_empty() => Ask::Known,
        SelectSourceRecord::Users => Ask::People,
        source if lists_channels(source) => Ask::Channels,
        _ => Ask::Nothing,
    };
    menu.fetch = match ask {
        Ask::Nothing | Ask::Known | Ask::Channels => Fetch::Done,
        _ => Fetch::Waiting,
    };
    Some((ask, seq))
}

/// Asks once typing rests, and takes the answer when the search is still the last one.
async fn answer<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, ask: Ask, seq: u64) {
    let typed = |m: &Model| {
        let menu = m.uses.menu.as_ref();
        menu.filter(|menu| menu.open && menu.seq == seq)
            .map(|menu| menu.query.0.trim().to_string())
    };
    let current = |ctx: &Ctx<S>| typed(&ctx.model.lock().unwrap());
    // The empty query opens the menu: nothing is being typed.
    if current(&ctx).is_some_and(|q| !q.is_empty()) {
        tokio::time::sleep(REST).await;
    }
    let Some(query) = current(&ctx).filter(|_| !*ctx.stop.borrow()) else {
        return;
    };
    let options = match ask {
        Ask::Block(s) => ctx.source.block_suggestions(&s).await,
        Ask::Legacy(s) => ctx.source.attachment_suggestions(&s).await,
        _ => return people(&ctx, &query, seq).await,
    };
    if let Err(e @ Error::InvalidAuth) = options {
        return ctx.write_failed(e, None);
    }
    if let Some(menu) = &mut ctx.model.lock().unwrap().uses.menu
        && menu.open
        && menu.seq == seq
    {
        menu.answered(options.ok().map(option_groups));
    } else {
        return;
    }
    ctx.publish();
}

async fn people<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, query: &str, seq: u64) {
    let scope = ctx.model.lock().unwrap().edge_scope.clone();
    let found = match scope {
        Some(scope) => {
            let search = ctx.source.edge_users_search(&scope, query, PEOPLE, None);
            match search.await {
                Err(e @ Error::InvalidAuth) => return ctx.write_failed(e, None),
                r => r.ok(),
            }
        }
        None => None,
    };
    let found: Option<Vec<_>> = found.map(|l| l.into_iter().map(user_record).collect());
    if let Some(found) = &found {
        // Known from now on, so a choice shows its name; a cache that cannot be written only
        // loses them.
        let _ = ctx.update_listed_users(found.clone());
    }
    if let Some(menu) = &mut ctx.model.lock().unwrap().uses.menu
        && menu.seq == seq
    {
        menu.fetch = match found {
            Some(_) => Fetch::Done,
            None => Fetch::Failed,
        };
        menu.people = found.unwrap_or_default();
        menu.rev += 1;
    }
    ctx.publish();
}
