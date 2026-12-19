//! Sidebar sections and the sort pref, loaded with each sync (D1, D3).

use super::{Ctx, SyncError};
use crate::source::SlackSource;
use crate::view_sidebar::Sort;
use slack_api::ChannelSection;
use slack_store::SectionRecord;
use std::collections::HashSet;

/// The most `users.channelSections.list` pages one sync reads.
const MAX_PAGES: usize = 50;

/// The pref [`Sort`] comes from.
pub(crate) const SORT_PREF: &str = "channel_sort";

/// Every section page, following the cursor until it is empty or repeats. Sections listed
/// twice keep their first place.
pub(super) async fn fetch_sections<S: SlackSource>(
    src: &S,
) -> slack_api::Result<Vec<SectionRecord>> {
    let mut out: Vec<SectionRecord> = Vec::new();
    let mut ids = HashSet::new();
    let mut cursors = HashSet::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let page = src.channel_sections(cursor.as_deref()).await?;
        for s in page.sections {
            if ids.insert(s.id.clone()) {
                out.push(record(s));
            }
        }
        match page.next_cursor.filter(|c| !c.is_empty()) {
            Some(c) if cursors.insert(c.clone()) => cursor = Some(c),
            _ => break,
        }
    }
    Ok(out)
}

fn record(s: ChannelSection) -> SectionRecord {
    SectionRecord {
        kind: s.kind.as_str().to_owned(),
        id: s.id,
        name: s.name,
        next_id: s.next_id,
        channel_ids: s.channel_ids,
    }
}

/// Stores a fetched section list and the boot's sort pref. A failed or empty list keeps the
/// cached sections (fallback mode when there are none); no sort pref keeps the cached one.
pub(super) fn apply<S: SlackSource>(
    ctx: &Ctx<S>,
    sections: slack_api::Result<Vec<SectionRecord>>,
    channel_sort: Option<&str>,
) -> Result<(), SyncError> {
    let sections = sections.ok().filter(|s| !s.is_empty());
    {
        let store = ctx.store.lock().unwrap();
        if let Some(list) = &sections {
            store.replace_sections(list)?;
        }
        if let Some(sort) = channel_sort {
            store.set_pref(SORT_PREF, sort)?;
        }
    }
    let mut m = ctx.model.lock().unwrap();
    if let Some(list) = sections {
        m.layout.sections = Some(list);
    }
    if let Some(sort) = channel_sort {
        m.layout.sort = Sort::from_pref(sort);
    }
    Ok(())
}
