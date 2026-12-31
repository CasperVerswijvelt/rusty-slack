//! The filters of the DMs and Activity lists and of the Unreads view: kept in this workspace's cache, never sent to
//! Slack.

use super::serve::Ctx;
use super::views;
use crate::model::Model;
use crate::source::SlackSource;
use crate::views::{ActivityKinds, SideChoice, SideChoices, UnreadFilter, UnreadSort, ViewKind};
use slack_store::Store;
use std::sync::Arc;

const DMS_UNREADS_PREF: &str = "dms_unreads";
const ACTIVITY_UNREADS_PREF: &str = "activity_unreads";
const ACTIVITY_KINDS_PREF: &str = "activity_kinds";
const ACTIVITY_VIP_PREF: &str = "activity_vip_only";
const UNREAD_SORT_PREF: &str = "unreads_sort";
const UNREAD_FILTER_PREF: &str = "unreads_filter";
/// Section ids, comma separated: ids have none.
const UNREAD_SECTIONS_PREF: &str = "unreads_sections";

/// The cached choices. A value that cannot be read is the default.
pub(super) fn load(store: &Store, m: &mut Model) {
    let pref = |name| store.loaded(store.pref(name));
    let on = |name| pref(name).is_some_and(|v| v == "true");
    let sections = pref(UNREAD_SECTIONS_PREF).unwrap_or_default();
    let sections = sections.split(',').filter(|id| !id.is_empty());
    m.unread_sections = sections.map(String::from).collect();
    m.side_choices = SideChoices {
        dms_unreads: on(DMS_UNREADS_PREF),
        activity_unreads: on(ACTIVITY_UNREADS_PREF),
        kinds: pref(ACTIVITY_KINDS_PREF)
            .and_then(|v| ActivityKinds::from_pref(&v))
            .unwrap_or_default(),
        vip_only: on(ACTIVITY_VIP_PREF),
        unread_sort: pref(UNREAD_SORT_PREF)
            .map(|v| UnreadSort::from_pref(&v))
            .unwrap_or_default(),
        unread_filter: pref(UNREAD_FILTER_PREF)
            .map(|v| UnreadFilter::from_pref(&v))
            .unwrap_or_default(),
    };
}

/// [`super::Command::SetSideChoice`].
pub(super) fn set<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, choice: SideChoice) {
    let unreads = matches!(
        choice,
        SideChoice::UnreadSort(_) | SideChoice::UnreadFilter(_)
    );
    // The groups are chosen again under the same lock: no publish has the new choice with the
    // old groups.
    let (now, fetch) = {
        let mut m = ctx.model.lock().unwrap();
        m.side_choices.set(choice);
        let shown = unreads && m.views.shown == Some(ViewKind::Unreads);
        let fetch = shown.then(|| views::regroup(&mut m, true));
        (m.side_choices, fetch)
    };
    let (name, value) = match choice {
        SideChoice::DmsUnreads(_) => (DMS_UNREADS_PREF, now.dms_unreads.to_string()),
        SideChoice::ActivityUnreads(_) => (ACTIVITY_UNREADS_PREF, now.activity_unreads.to_string()),
        SideChoice::ActivityKind { .. } => (ACTIVITY_KINDS_PREF, now.kinds.pref()),
        SideChoice::ActivityVipOnly(_) => (ACTIVITY_VIP_PREF, now.vip_only.to_string()),
        SideChoice::UnreadSort(sort) => (UNREAD_SORT_PREF, sort.pref().to_string()),
        SideChoice::UnreadFilter(filter) => (UNREAD_FILTER_PREF, filter.pref().to_string()),
    };
    // A cache that cannot be written only loses the choice across a restart.
    let _ = ctx.store.lock().unwrap().set_pref(name, &value);
    if !unreads && !matches!(choice, SideChoice::DmsUnreads(_)) {
        super::activity::choice_changed(ctx);
    }
    ctx.publish();
    if let Some(fetch) = fetch {
        views::fetch_unreads(ctx, fetch);
    }
}

/// [`super::Command::ChooseUnreadSection`].
pub(super) fn choose_section<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: Option<String>) {
    let (value, fetch) = {
        let mut m = ctx.model.lock().unwrap();
        m.choose_unread_section(id);
        let shown = m.views.shown == Some(ViewKind::Unreads);
        let fetch = shown.then(|| views::regroup(&mut m, true));
        (m.unread_sections.join(","), fetch)
    };
    let _ = ctx
        .store
        .lock()
        .unwrap()
        .set_pref(UNREAD_SECTIONS_PREF, &value);
    ctx.publish();
    if let Some(fetch) = fetch {
        views::fetch_unreads(ctx, fetch);
    }
}
