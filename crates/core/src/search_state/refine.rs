//! Changing the open search from its own page: the query a chip edited, or the order. None of
//! it is kept among the recent searches.

use super::left_out::LeftOutCommand;
use super::{Load, SearchState, Tab, run, start, still_named};
use crate::model::Model;
use crate::search_tabs::{SearchStatus, SearchTab};
use crate::source::SlackSource;
use crate::sync::{Ctx, load_known};
use slack_api::SearchSort;
use std::sync::Arc;

/// [`crate::Command::RefineSearch`].
pub(crate) fn refine<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, query: String, sort: SearchSort) {
    load_known(ctx);
    let load = begin(&mut ctx.model.lock().unwrap(), &query, sort);
    run(ctx, load);
}

/// Another query starts every tab over; another order only Messages and Files. The shown tab
/// loads when it starts over. A blank query leaves a blank search that asks nothing.
pub(super) fn begin(m: &mut Model, query: &str, sort: SearchSort) -> Option<Load> {
    let query = if query.trim().is_empty() { "" } else { query };
    let named = still_named(m);
    let s = m.search.as_mut()?;
    let tab = s.tab;
    if s.query != query {
        let mut next = SearchState::after(Some(s), query, tab);
        next.sort = sort;
        next.pins = named;
        m.search = Some(next);
        m.search_closed = None;
    } else if s.sort != sort {
        s.sort = sort;
        s.pins = named;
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

/// [`crate::Command::SearchOnlyMine`]: filters the loaded channels, so nothing is asked.
pub(crate) fn only_mine<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, on: bool) {
    if let Some(s) = ctx.model.lock().unwrap().search.as_mut() {
        s.only_mine = on;
    }
    ctx.publish();
}

/// [`crate::Command::LeftOut`]: hides or shows what is loaded, so nothing is asked.
pub(crate) fn left_out_command<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, c: LeftOutCommand) {
    {
        let mut m = ctx.model.lock().unwrap();
        match c {
            LeftOutCommand::Channels(ids) => {
                m.search_excluded.set(ids);
            }
            LeftOutCommand::Show(on) => {
                if let Some(s) = m.search.as_mut() {
                    s.show_left_out = on;
                }
            }
        }
    }
    ctx.publish();
}

/// [`crate::Command::SearchPeopleOptions`]: answered from the cache before the next command is
/// read, so an older text never replaces a newer one.
pub(crate) fn people_options<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, text: String) {
    load_known(ctx);
    crate::search_filters::answer_people(&mut ctx.model.lock().unwrap(), text);
    ctx.publish();
}

/// [`crate::Command::Search`] with a blank query: only shows `tab` of a blank search.
pub(super) fn blank_tab(m: &mut Model, tab: SearchTab, page: u32) -> Option<Load> {
    let s = m.search.as_mut().filter(|s| s.query.is_empty())?;
    (page == 1).then(|| {
        s.tab = tab;
        Load::Show
    })
}
