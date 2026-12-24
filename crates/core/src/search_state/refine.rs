//! Changing the open search from its own page: the query a chip edited, or the order. None of
//! it is kept among the recent searches.

use super::{Load, SearchState, Tab, run, start};
use crate::model::Model;
use crate::search_tabs::{SearchStatus, SearchTab};
use crate::source::SlackSource;
use crate::sync::Ctx;
use slack_api::SearchSort;
use std::sync::Arc;

/// [`crate::Command::RefineSearch`].
pub(crate) fn refine<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, query: String, sort: SearchSort) {
    let load = begin(&mut ctx.model.lock().unwrap(), &query, sort);
    run(ctx, load);
}

/// Another query starts every tab over; another order only Messages and Files. The shown tab
/// loads when it starts over. A blank query leaves a blank search that asks nothing.
fn begin(m: &mut Model, query: &str, sort: SearchSort) -> Option<Load> {
    let query = if query.trim().is_empty() { "" } else { query };
    let s = m.search.as_mut()?;
    let tab = s.tab;
    if s.query != query {
        m.search = Some(SearchState {
            sort,
            ..SearchState::new(query, tab)
        });
        m.search_closed = None;
    } else if s.sort != sort {
        s.sort = sort;
        // Their requests are dropped: no later one has their number.
        s.messages = Tab::default();
        s.files = Tab::default();
    } else {
        return None;
    }
    let idle = m.search.as_ref()?.state(tab, &m.channels).status == SearchStatus::Idle;
    if idle {
        start(m, tab, 1)
    } else {
        Some(Load::Show)
    }
}

/// [`crate::Command::Search`] with a blank query: only shows `tab` of a blank search.
pub(super) fn blank_tab(m: &mut Model, tab: SearchTab, page: u32) -> Option<Load> {
    let s = m.search.as_mut().filter(|s| s.query.is_empty())?;
    (page == 1).then(|| {
        s.tab = tab;
        Load::Show
    })
}
