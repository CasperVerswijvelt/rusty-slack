//! Hiding a link preview on your own message (D6): optimistic, then `chat.deleteAttachment`.

use super::serve::Ctx;
use crate::source::SlackSource;
use slack_store::AttachmentRecord;
use std::sync::Arc;

/// Removes the attachment with `id` and renumbers the later ones, as Slack does (ids are
/// 1-based positions). Returns the removed one.
pub(crate) fn remove_attachment(
    list: &mut Vec<AttachmentRecord>,
    id: i64,
) -> Option<AttachmentRecord> {
    let at = list.iter().position(|a| a.id == Some(id))?;
    let gone = list.remove(at);
    for a in list.iter_mut() {
        if let Some(n) = a.id.as_mut().filter(|n| **n > id) {
            *n -= 1;
        }
    }
    Some(gone)
}

/// [`crate::Command::HideUnfurl`]. Nothing happens for a message that is not loaded or yours, or
/// an attachment that is no unfurl. No retry; a refusal puts the preview back with a toast, unless
/// the message changed since.
pub(super) fn hide<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    attachment_id: i64,
) {
    let mut done = None;
    {
        let mut m = ctx.model.lock().unwrap();
        let own = m.self_id.is_some()
            && m.find(&channel, &ts)
                .is_some_and(|r| r.user.is_some() && r.user == m.self_id);
        let list = m
            .find(&channel, &ts)
            .filter(|_| own)
            .map(|r| &r.attachments);
        let Some(url) = list
            .and_then(|l| l.iter().find(|a| a.id == Some(attachment_id)))
            .and_then(|a| a.from_url.clone())
        else {
            return;
        };
        m.update(&channel, &ts, |r| {
            let before = r.attachments.clone();
            if remove_attachment(&mut r.attachments, attachment_id).is_some() {
                done = Some((url.clone(), before, r.attachments.clone()));
            }
        });
    }
    let Some((url, before, after)) = done else {
        return;
    };
    let rec = ctx.model.lock().unwrap().find_cached(&channel, &ts);
    ctx.store_message(rec);
    let ctx = ctx.clone();
    tokio::spawn(async move {
        // Ids renumber: a message that changed since must still hold this link under this id.
        let go = {
            let m = ctx.model.lock().unwrap();
            m.find(&channel, &ts).is_none_or(|r| {
                r.attachments == after
                    || r.attachments
                        .iter()
                        .any(|a| a.id == Some(attachment_id) && a.from_url.as_deref() == Some(&url))
            })
        };
        if !go {
            return;
        }
        let Err(e) = ctx
            .source
            .chat_delete_attachment(&channel, &ts, attachment_id)
            .await
        else {
            return;
        };
        let mut restored = None;
        let mut m = ctx.model.lock().unwrap();
        m.update(&channel, &ts, |r| {
            if r.attachments == after {
                r.attachments = before.clone();
                restored = Some(r.clone());
            }
        });
        let restored = restored.map(|r| m.pending_edits.cached(r));
        drop(m);
        ctx.store_message(restored);
        ctx.write_failed(e, Some("Couldn't remove the preview. Try again."));
    });
}
