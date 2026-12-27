//! The line of a reply also sent to the channel: what its thread's parent says.

use crate::model::{Model, insert_sorted};
use crate::mrkdwn::NameLookup;
use crate::view::ts_num;
use slack_store::{MessageRecord, RootRecord, Store};
use std::sync::Mutex;

/// The most characters of a preview: more than any window shows on one line.
const PREVIEW_MAX: usize = 200;

/// `root` on one line: its text, else its files. `None` when it has neither.
pub(crate) fn preview(root: &RootRecord, names: &impl NameLookup) -> Option<String> {
    let mut line = crate::notify::plain(&root.text, names);
    if line.is_empty() && !root.files.is_empty() {
        let named: Vec<&str> = (root.files.iter())
            .map(String::as_str)
            .filter(|f| !f.is_empty())
            .collect();
        line = if named.is_empty() {
            "a file".into()
        } else {
            named.join(", ")
        };
    }
    if let Some((end, _)) = line.char_indices().nth(PREVIEW_MAX) {
        line.truncate(end);
    }
    (!line.is_empty()).then_some(line)
}

/// Gives the open conversation's broadcasts their parent, before their rows are built. A loaded
/// parent wins, so an edit of it shows. Without one, a reply that names none asks the cache,
/// once: only while its row is still to be built, all of them in one query.
pub(crate) fn fill(m: &mut Model, store: &Mutex<Store>) {
    let Some(channel) = m.selected.clone() else {
        return;
    };
    let mut changed = Vec::new();
    let mut ask: Vec<(String, String)> = Vec::new();
    for (i, r) in m.messages.iter().enumerate() {
        let Some(parent_ts) = r.broadcast_of() else {
            continue;
        };
        if let Some(parent) = m.find(&channel, parent_ts) {
            let root = Some(RootRecord::of(parent));
            if r.root != root {
                changed.push((r.ts.clone(), root));
            }
        } else if r.root.is_none() && m.messages.unbuilt(i) {
            ask.push((r.ts.clone(), parent_ts.to_string()));
        }
    }
    if !ask.is_empty() {
        let parents: Vec<&str> = ask.iter().map(|a| a.1.as_str()).collect();
        // A cache that cannot be read leaves the bare line.
        let found = store.lock().unwrap().messages_at(&channel, &parents);
        let found = found.unwrap_or_default();
        for (ts, parent_ts) in &ask {
            if let Some(parent) = found.iter().find(|p| p.ts == *parent_ts) {
                changed.push((ts.clone(), Some(RootRecord::of(parent))));
            }
        }
    }
    for (ts, root) in changed {
        m.update(&channel, &ts, |r| r.root = root.clone());
    }
}

/// A `message_changed` that sends a reply to the channel after its post: it joins the channel's
/// list and the cache's, once. Returns whether the list took it.
pub(crate) fn also_sent<S>(
    ctx: &crate::sync::Ctx<S>,
    m: &mut Model,
    new: &MessageRecord,
    apply: impl Fn(&mut MessageRecord),
) -> Result<bool, crate::sync::SyncError> {
    if new.broadcast_of().is_none() {
        return Ok(false);
    }
    let channel = new.channel.as_str();
    let open = m.selected.as_deref() == Some(channel);
    if open && m.messages.iter().any(|r| r.ts == new.ts) {
        return Ok(false);
    }
    let known = match m.find(channel, &new.ts) {
        Some(r) => Some(r.clone()),
        None => ctx.store.lock().unwrap().message(channel, &new.ts)?,
    };
    // Older than what is loaded: a page brings it, and no gap opens before it.
    let in_window = open
        && m.shows_latest(channel)
        && (m.messages.first()).is_some_and(|f| ts_num(&f.ts) <= ts_num(&new.ts));
    if known.is_none() && !in_window {
        return Ok(false);
    }
    let mut rec = known.unwrap_or_else(|| new.clone());
    apply(&mut rec);
    ctx.store
        .lock()
        .unwrap()
        .put_messages(channel, std::slice::from_ref(&rec))?;
    if in_window {
        insert_sorted(&mut m.messages, rec);
    }
    Ok(in_window)
}
