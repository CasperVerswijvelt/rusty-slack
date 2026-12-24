//! Composer list data from Slack: the user groups (at each sync and when a `subteam_*` event
//! arrives) and the people search beyond the users the core knows (D3).

use super::Command;
use super::serve::Ctx;
use super::users::user_record;
use crate::autocomplete::{AcPerson, AcSearchResult};
use crate::source::SlackSource;
use std::sync::Arc;

/// Reads the user groups with their members; a failure keeps the groups held.
/// Returns whether Slack answered.
pub(crate) async fn refresh_groups<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) -> bool {
    let Ok(groups) = ctx.source.usergroups_list(true).await else {
        return false;
    };
    let changed = {
        let mut m = ctx.model.lock().unwrap();
        let changed = m.groups != groups;
        if changed {
            m.groups = groups;
            m.groups_gen += 1;
        }
        changed
    };
    if changed {
        ctx.publish();
    }
    true
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    if let Command::AutocompleteSearch {
        composer,
        seq,
        query,
        channel,
    } = cmd
    {
        tokio::spawn(search(ctx.clone(), composer, seq, query, channel));
    }
}

/// Edge `users/search`: the people found join the users cache and answer the composer; any
/// failure answers `failed` and the composer keeps its local rows.
async fn search<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    composer: String,
    seq: u64,
    query: String,
    channel: Option<String>,
) {
    let scope = ctx.model.lock().unwrap().edge_scope.clone();
    let found = match scope {
        Some(scope) => ctx
            .source
            .edge_users_search(
                &scope,
                &query,
                crate::autocomplete::MAX_ROWS as u32,
                channel.as_deref(),
            )
            .await
            .ok(),
        None => None,
    };
    let mut result = AcSearchResult {
        composer,
        seq,
        query,
        people: Vec::new(),
        failed: found.is_none(),
    };
    if let Some(users) = found {
        let records: Vec<_> = users
            .into_iter()
            .map(user_record)
            .filter(|u| !u.deleted)
            .collect();
        let form = ctx.model.lock().unwrap().display.names;
        result.people = records
            .iter()
            .map(|u| AcPerson::from_record(u, false, form))
            .collect();
        // Known from now on; a cache that cannot be written only loses them.
        let _ = ctx.update_listed_users(records);
    }
    ctx.model.lock().unwrap().ac_search = Some(Arc::new(result));
    ctx.publish();
}
