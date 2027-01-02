//! [`super::Command::ChangeTabs`]: the header tabs of each conversation that differs from the
//! default, kept in this workspace's cache and never sent to Slack.

use super::serve::Ctx;
use crate::channel_files::ChannelTab;
use crate::header_tabs::{HeaderTab, TabChange, TabLayout};
use crate::model::Model;
use crate::source::SlackSource;
use slack_store::Store;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A JSON object: conversation id to [`TabLayout::pref`].
const PREF: &str = "header_tabs";

/// A value that cannot be read is the default.
pub(super) fn load(store: &Store, m: &mut Model) {
    let kept = store.loaded(store.pref(PREF)).unwrap_or_default();
    let kept: BTreeMap<String, String> = serde_json::from_str(&kept).unwrap_or_default();
    let layouts = kept.into_iter();
    let layouts = layouts.map(|(c, v)| (c, TabLayout::from_pref(&v)));
    m.tab_layouts = layouts
        .filter(|(_, l)| *l != TabLayout::default())
        .collect();
}

pub(super) fn change<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: String,
    change: TabChange,
) {
    let value = {
        let mut m = ctx.model.lock().unwrap();
        let layout = m.tab_layouts.get(&conversation).copied();
        let mut layout = layout.unwrap_or_default();
        if !layout.apply(change) {
            return;
        }
        // The hidden tab that shows gives way to the messages.
        if change == TabChange::Show(HeaderTab::Files, false) {
            let same = |c: &&mut crate::model::OpenConv| c.selected.as_ref() == Some(&conversation);
            for conv in m.conversations_mut().filter(same) {
                conv.channel_files.tab = ChannelTab::Messages;
            }
        }
        if layout == TabLayout::default() {
            m.tab_layouts.remove(&conversation);
        } else {
            m.tab_layouts.insert(conversation, layout);
        }
        let kept = m.tab_layouts.iter();
        let kept: BTreeMap<&String, String> = kept.map(|(c, l)| (c, l.pref())).collect();
        serde_json::to_string(&kept).unwrap_or_default()
    };
    // A cache that cannot be written only loses the choice across a restart.
    let _ = ctx.store.lock().unwrap().set_pref(PREF, &value);
    ctx.publish();
}
