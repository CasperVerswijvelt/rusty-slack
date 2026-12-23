//! The sidebar's filters and hide muted: kept in this workspace's cache, never sent to Slack.
//! Slack's `sidebar_behavior` is the start while the user chose no filter here (D9). Also
//! serves [`super::Core::bell`], which the row menu reads.

use super::{Command, Ctx};
use crate::model::Model;
use crate::source::SlackSource;
use crate::view_sidebar::Show;
use slack_store::Store;
use std::collections::BTreeMap;
use std::sync::Arc;

const SHOW_PREF: &str = "sidebar_show";
const SECTIONS_PREF: &str = "sidebar_section_show";
const HIDE_MUTED_PREF: &str = "sidebar_hide_muted";
const STARRED_PREF: &str = "sidebar_starred_chosen";
/// Boot's `sidebar_behavior`, cached so a start does not show every conversation first.
const SLACK_PREF: &str = "sidebar_behavior";

/// What the layout's filters are worked out from.
#[derive(Debug, Default)]
pub(crate) struct FilterChoices {
    /// The user's filter for the whole sidebar.
    show: Option<Show>,
    /// The user chose the Starred section's filter.
    starred_chosen: bool,
    /// Slack's `sidebar_behavior`; empty when it has none.
    slack: String,
}

/// Puts the filter in force into the layout.
fn resolve(m: &mut Model) {
    let f = &m.filters;
    let (slack, starred_all) = match f.slack.as_str() {
        "hide_read_channels" => (Show::Unreads, false),
        "show_mentions_only" => (Show::Mentions, false),
        "hide_read_channels_unless_starred" => (Show::Unreads, true),
        _ => (Show::All, false),
    };
    m.layout.show = f.show.unwrap_or(slack);
    m.layout.starred_all = starred_all && f.show.is_none() && !f.starred_chosen;
}

/// The cached choices.
pub(super) fn load(store: &Store, m: &mut Model) {
    let pref = |name| store.pref(name).ok().flatten();
    m.filters = FilterChoices {
        show: pref(SHOW_PREF).and_then(|v| Show::from_pref(&v)),
        starred_chosen: pref(STARRED_PREF).is_some(),
        slack: pref(SLACK_PREF).unwrap_or_default(),
    };
    let sections: BTreeMap<String, String> = pref(SECTIONS_PREF)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    m.layout.section_show = sections
        .into_iter()
        .filter_map(|(id, v)| Some((id, Show::from_pref(&v)?)))
        .collect();
    m.layout.hide_muted = pref(HIDE_MUTED_PREF).is_some_and(|v| v == "true");
    resolve(m);
}

/// A cache that cannot be written only loses the choice across a restart.
fn save<S>(ctx: &Ctx<S>, name: &str, value: &str) {
    let _ = ctx.store.lock().unwrap().set_pref(name, value);
}

pub(super) fn save_sections<S>(ctx: &Ctx<S>) {
    let sections: BTreeMap<String, &str> = {
        let m = ctx.model.lock().unwrap();
        let all = m.layout.section_show.iter();
        all.map(|(id, s)| (id.clone(), s.pref())).collect()
    };
    let json = serde_json::to_string(&sections).unwrap_or_default();
    save(ctx, SECTIONS_PREF, &json);
}

/// Section `from` is now known as `to`: its choice moves along. Returns whether it had one.
pub(super) fn follow(m: &mut Model, from: &str, to: &str) -> bool {
    let show = m.layout.section_show.remove(from);
    if let Some(show) = show {
        m.layout.section_show.insert(to.into(), show);
    }
    show.is_some()
}

/// Takes boot's `sidebar_behavior`.
pub(super) fn boot<S>(ctx: &Ctx<S>, behavior: Option<&str>) {
    let behavior = behavior.unwrap_or_default();
    {
        let mut m = ctx.model.lock().unwrap();
        m.filters.slack = behavior.into();
        resolve(&mut m);
    }
    save(ctx, SLACK_PREF, behavior);
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    match cmd {
        Command::SetSidebarShow { show } => {
            {
                let mut m = ctx.model.lock().unwrap();
                m.filters.show = Some(show);
                resolve(&mut m);
            }
            save(ctx, SHOW_PREF, show.pref());
        }
        Command::SetSectionShow { section, show } => {
            let starred = {
                let mut m = ctx.model.lock().unwrap();
                let list = m.layout.sections.iter().flatten();
                let starred = list.filter(|s| s.kind == "stars").any(|s| s.id == section);
                match show {
                    Some(show) => m.layout.section_show.insert(section, show),
                    None => m.layout.section_show.remove(&section),
                };
                if starred {
                    m.filters.starred_chosen = true;
                    resolve(&mut m);
                }
                starred
            };
            if starred {
                save(ctx, STARRED_PREF, "true");
            }
            save_sections(ctx);
        }
        Command::SetHideMuted { hide } => {
            ctx.model.lock().unwrap().layout.hide_muted = hide;
            save(ctx, HIDE_MUTED_PREF, &hide.to_string());
        }
        _ => return,
    }
    ctx.publish();
}

/// What [`super::Core::bell`] calls.
pub(super) type Bells = dyn Fn(&str) -> Option<crate::ChannelBell> + Send + Sync;

/// Lets [`super::Core::bell`] read this session's model.
pub(super) fn serve_bells<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    // Weak: the context holds what holds this.
    let weak = Arc::downgrade(ctx);
    let bell = move |channel: &str| {
        let ctx = weak.upgrade()?;
        let m = ctx.model.lock().unwrap();
        Some(m.bell(channel, crate::saved::now_secs(), ctx.tz()))
    };
    let _ = ctx.shared.bells.set(Box::new(bell));
}
