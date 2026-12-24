//! The People view's loads: the cached people, the user groups and, for a find text, Slack's
//! people search once typing rests.

use super::Command;
use super::ac::refresh_groups;
use super::channels::load_known;
use super::options::REST;
use super::serve::Ctx;
use super::users::user_record;
use crate::people_view::Server;
use crate::source::SlackSource;
use slack_store::UserRecord;
use std::sync::Arc;

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::SetPeopleQuery { query } => set_query(ctx, query),
        Command::SetPeopleTab(tab) => {
            {
                let mut m = ctx.model.lock().unwrap();
                m.views.people.tab = tab;
                m.views.touch();
            }
            ctx.publish();
        }
        _ => {}
    }
}

/// The view opened: what it lists is read again, and a search that failed is asked again.
pub(super) fn start<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    read_known(ctx);
    let failed = {
        let m = ctx.model.lock().unwrap();
        matches!(m.views.people.server, Server::Failed).then(|| m.views.people.query.clone())
    };
    if let Some(query) = failed {
        search(ctx, query);
    }
    {
        let mut m = ctx.model.lock().unwrap();
        m.views.people.groups_ok = None;
        m.views.touch();
    }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let ok = refresh_groups(ctx.clone()).await;
        {
            let mut m = ctx.model.lock().unwrap();
            m.views.people.groups_ok = Some(ok);
            m.views.touch();
        }
        ctx.publish();
    });
}

fn read_known<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    load_known(ctx);
    ctx.model.lock().unwrap().views.touch();
}

fn set_query<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, query: String) {
    let same = {
        let mut m = ctx.model.lock().unwrap();
        let p = &mut m.views.people;
        let same = p.query.trim() == query.trim();
        p.query.clone_from(&query);
        m.views.touch();
        same
    };
    if same {
        return ctx.publish();
    }
    read_known(ctx);
    search(ctx, query);
    ctx.publish();
}

/// Starts the server part for `query`; an earlier one's answer is dropped from now on.
fn search<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, query: String) {
    let query = query.trim().to_string();
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        let p = &mut m.views.people;
        p.seq += 1;
        p.server = match query.as_str() {
            "" => Server::Idle,
            _ => Server::Asking,
        };
        let seq = p.seq;
        m.views.touch();
        seq
    };
    if !query.is_empty() {
        tokio::spawn(answer(ctx.clone(), query, seq));
    }
}

async fn answer<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, query: String, seq: u64) {
    tokio::time::sleep(REST).await;
    let current = |ctx: &Ctx<S>| ctx.model.lock().unwrap().views.people.seq == seq;
    if !current(&ctx) || *ctx.stop.borrow() {
        return;
    }
    let scope = ctx.model.lock().unwrap().edge_scope.clone();
    let r = match scope {
        Some(scope) => ctx.source.search_people(&scope, &query, 1).await,
        None => Err(slack_api::Error::Unsupported),
    };
    let server = match r {
        Ok(page) => {
            let found: Vec<UserRecord> = page.people.into_iter().map(user_record).collect();
            let ids = found.iter().map(|u| u.id.clone()).collect();
            // Known from now on; a cache that cannot be written only loses them.
            let _ = ctx.update_listed_users(found);
            Server::Found(ids)
        }
        Err(e @ slack_api::Error::InvalidAuth) => return ctx.fail(e.into()),
        Err(_) => Server::Failed,
    };
    {
        let mut m = ctx.model.lock().unwrap();
        if m.views.people.seq != seq {
            return;
        }
        m.views.people.server = server;
        m.views.touch();
    }
    ctx.publish();
}
