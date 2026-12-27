//! Hiding a link preview on your own message (D6): optimistic, then `chat.deleteAttachment`.

use super::in_turn::{Change, change};
use super::serve::Ctx;
use super::users::records;
use crate::in_turn::{InTurn, Previews, PreviewsOf};
use crate::model::Model;
use crate::source::SlackSource;
use slack_api::Error;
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

impl<S: SlackSource + 'static> Change<S> for PreviewsOf {
    type Value = Previews;

    fn turns(m: &mut Model) -> &mut InTurn<Self, Previews> {
        &mut m.turns.previews
    }

    fn now(&self, m: &Model) -> Option<Previews> {
        let row = m.find(&self.channel, &self.ts)?;
        let own = row.user.is_some() && row.user == m.self_id;
        own.then(|| Previews(row.attachments.clone()))
    }

    fn show(&self, _: &Ctx<S>, m: &mut Model, v: &Previews) {
        m.update(&self.channel, &self.ts, |r| r.attachments = v.0.clone());
    }

    /// The id is the one the link has in Slack's list now: hiding another renumbered it.
    async fn send(
        &self,
        ctx: &Arc<Ctx<S>>,
        from: &Previews,
        to: &Previews,
    ) -> slack_api::Result<()> {
        let Some(id) = from.gone(to).first().and_then(|a| a.id) else {
            return Ok(());
        };
        let source = &ctx.source;
        source
            .chat_delete_attachment(&self.channel, &self.ts, id)
            .await
    }

    async fn read(&self, ctx: &Arc<Ctx<S>>, _: &Previews, _: &Previews) -> Option<Previews> {
        let msg = super::posted::read(ctx, &self.channel, &self.ts).await?;
        let rec = records(&self.channel, vec![msg]).pop()?;
        Some(Previews(rec.attachments))
    }

    fn words(&self, _: &Error, _: &Previews, _: &Previews) -> String {
        "Couldn't remove the preview. Try again.".into()
    }

    fn settled(&self, ctx: &Arc<Ctx<S>>, sure: bool) {
        ctx.store_row(&self.channel, &self.ts, sure);
    }
}

/// [`crate::Command::HideUnfurl`]. Nothing happens for a message that is not loaded or yours, or
/// an attachment that is no unfurl. A link that left the message meanwhile needs no call.
pub(super) fn hide<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    attachment_id: i64,
) {
    change(ctx, PreviewsOf { channel, ts }, |now| {
        let mut list = now.0.clone();
        remove_attachment(&mut list, attachment_id)?.from_url?;
        Some(Previews(list))
    });
    ctx.publish();
}
