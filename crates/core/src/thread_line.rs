//! The line of a reply also sent to the channel: what its thread's parent says.

use crate::model::{Model, OpenConv, insert_sorted};
use crate::mrkdwn::NameLookup;
use crate::stand_in::file_name;
use crate::view::ts_num;
use slack_store::{MessageRecord, RootRecord, Store};
use std::sync::Mutex;

/// The most characters of a preview: more than any window shows on one line.
const PREVIEW_MAX: usize = 200;

/// `root` on one line: its text, else its files. `None` when it has neither.
pub(crate) fn preview(root: &RootRecord, names: &impl NameLookup) -> Option<String> {
    let mut line = crate::notify::plain(&root.text, names);
    if line.is_empty() && !root.files.is_empty() {
        let named: Vec<String> = (root.files.iter()).filter_map(|f| file_name(f)).collect();
        line = if named.is_empty() {
            "a file".into()
        } else {
            named.join(", ")
        };
    }
    if let Some(id) = &root.me_by
        && !line.is_empty()
    {
        let who = names
            .user(id)
            .unwrap_or_else(|| crate::said::UNKNOWN_USER.into());
        line = crate::said::attributed(&who, &line, Some("me_message"));
    }
    line.truncate(crate::cut::cut(&line, PREVIEW_MAX).len());
    (!line.is_empty()).then_some(line)
}

/// Gives the open conversation's broadcasts their parent, before their rows are built. A loaded
/// parent wins, so an edit of it shows. Without one, a reply that names none asks the cache,
/// once: only while its row is still to be built, all of them in one query.
pub(crate) fn fill(m: &mut Model, store: &Mutex<Store>) {
    let Some(channel) = m.open.selected.clone() else {
        return;
    };
    let mut changed = Vec::new();
    let mut ask: Vec<(String, String)> = Vec::new();
    for (i, r) in m.open.messages.iter().enumerate() {
        let Some(parent_ts) = r.broadcast_of() else {
            continue;
        };
        if let Some(parent) = m.find(&channel, parent_ts) {
            let root = Some(RootRecord::of(parent));
            if r.root != root {
                changed.push((r.ts.clone(), root));
            }
        } else if r.root.is_none() && m.open.messages.unbuilt(i) {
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
/// list in every window and the cache's, once. Returns whether a list took it.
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
    let has = |c: &OpenConv| c.messages.iter().any(|r| r.ts == new.ts);
    // Older than what is loaded: a page brings it, and no gap opens before it.
    let joins = |c: &OpenConv| {
        let first = c.messages.first();
        c.shows_latest(channel)
            && first.is_some_and(|f| ts_num(&f.ts) <= ts_num(&new.ts))
            && !has(c)
    };
    let in_window = m.conversations().any(joins);
    let listed = |c: &OpenConv| c.selected.as_deref() == Some(channel) && has(c);
    if !in_window && m.conversations().any(listed) {
        return Ok(false);
    }
    let known = match m.open_copies(channel, &new.ts).next() {
        Some(r) => Some(r.clone()),
        None => ctx.store.lock().unwrap().message(channel, &new.ts)?,
    };
    if known.is_none() && !in_window {
        return Ok(false);
    }
    let mut rec = known.unwrap_or_else(|| new.clone());
    apply(&mut rec);
    ctx.store
        .lock()
        .unwrap()
        .put_messages(channel, std::slice::from_ref(&rec))?;
    for c in m.conversations_mut().filter(|c| joins(c)) {
        insert_sorted(&mut c.messages, rec.clone());
    }
    Ok(in_window)
}
