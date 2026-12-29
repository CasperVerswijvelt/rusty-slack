//! Your reactions: added and taken back at once, sent in turn.

use super::in_turn::{Change, change, or_already};
use super::serve::Ctx;
use super::users::records;
use crate::emoji_names::send_name;
use crate::in_turn::{InTurn, ReactionOf, is_mine, set_mine};
use crate::model::Model;
use crate::source::SlackSource;
use slack_api::Error;
use std::sync::Arc;

impl<S: SlackSource + 'static> Change<S> for ReactionOf {
    type Value = bool;

    fn turns(m: &mut Model) -> &mut InTurn<Self, bool> {
        &mut m.turns.reactions
    }

    /// A message no row holds counts as without it.
    fn now(&self, m: &Model) -> Option<bool> {
        let me = m.self_id.as_deref()?;
        let row = m.find(&self.channel, &self.ts);
        Some(row.is_some_and(|r| is_mine(&r.reactions, &self.name, me, &m.emoji)))
    }

    fn show(&self, _: &Ctx<S>, m: &mut Model, v: &bool) {
        let (Some(me), emoji) = (m.self_id.clone(), m.emoji.clone()) else {
            return;
        };
        m.update(&self.channel, &self.ts, |r| {
            set_mine(&mut r.reactions, &self.name, &me, &emoji, *v)
        });
    }

    async fn send(&self, ctx: &Arc<Ctx<S>>, _: &bool, to: &bool) -> slack_api::Result<()> {
        let ReactionOf { channel, ts, name } = self;
        let r = match to {
            true => ctx.source.add_reaction(channel, ts, name).await,
            false => ctx.source.remove_reaction(channel, ts, name).await,
        };
        if *to && r.is_ok() {
            super::used::reaction(ctx, name);
        }
        or_already(
            r,
            &[if *to {
                "already_reacted"
            } else {
                "no_reaction"
            }],
        )
    }

    async fn read(&self, ctx: &Arc<Ctx<S>>, _: &bool, _: &bool) -> Option<bool> {
        let msg = super::posted::read(ctx, &self.channel, &self.ts).await?;
        let rec = records(&self.channel, vec![msg]).pop()?;
        let m = ctx.model.lock().unwrap();
        let mine = is_mine(&rec.reactions, &self.name, m.self_id.as_deref()?, &m.emoji);
        // Slack may list fewer people than it counts.
        let named = |r: &slack_store::ReactionRecord| r.count as usize <= r.users.len();
        let whole = (rec.reactions.iter())
            .filter(|r| send_name(&r.name, &m.emoji) == self.name)
            .all(named);
        (mine || whole).then_some(mine)
    }

    fn words(&self, _: &Error, _: &bool, to: &bool) -> String {
        match to {
            true => "Couldn't add the reaction. Try again.",
            false => "Couldn't remove the reaction. Try again.",
        }
        .into()
    }

    fn settled(&self, ctx: &Arc<Ctx<S>>, sure: bool) {
        ctx.store_row(&self.channel, &self.ts, sure);
    }
}

/// Adds or removes your reaction. `only_add`: one you have stays, with no request, and a message
/// that is not loaded (`+:emoji:` in a jumped window) takes it too.
pub(super) fn toggle_reaction<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
    name: String,
    only_add: bool,
) {
    let name = {
        let m = ctx.model.lock().unwrap();
        if !only_add && m.find(&channel, &ts).is_none() {
            return;
        }
        send_name(&name, &m.emoji)
    };
    change(ctx, ReactionOf { channel, ts, name }, |mine| {
        (!only_add || !mine).then_some(!mine)
    });
    ctx.publish();
}
