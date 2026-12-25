//! The team's custom emoji: reading `emoji.list`, the `emoji_changed` event and adding one. A
//! read overlapped by an event or an add is dropped and repeated ([`super::reread`]).

use super::reread::{self, List, Outcome};
use super::serve::{Ctx, SyncError};
use super::{Command, ctx::user_message, drop_token};
use crate::custom_emoji::CustomEmoji;
use crate::emoji_add::{AddPhase, NewEmoji, PickedFile, PictureProblem, check_name, check_picture};
use crate::source::SlackSource;
use slack_api::{EmojiChange, EmojiValue};
use std::sync::Arc;

const REFUSED: &str = "Couldn't add the emoji.";
const NO_TARGET: &str = "Choose an emoji that exists.";

/// What the "Add emoji" dialog does. Its data is [`crate::ViewState::emoji_add`]. Ignored where
/// emoji cannot be added ([`crate::emoji_addable`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmojiAddCommand {
    /// The dialog opened.
    Open,
    /// A file was picked: read and checked, then shown or refused.
    Choose(PickedFile),
    /// Save: adds `name`. Ignored while an add is on its way.
    Add { name: String, what: NewEmoji },
    /// The dialog closed, or its workspace was left. An add on its way goes on; its refusal
    /// comes as a toast.
    Close,
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Command) {
    let Command::EmojiAdd(cmd) = cmd else { return };
    if !ctx.model.lock().unwrap().emoji_add.view.available {
        return;
    }
    match cmd {
        EmojiAddCommand::Open => ctx.model.lock().unwrap().emoji_add.reset(true),
        EmojiAddCommand::Close => ctx.model.lock().unwrap().emoji_add.reset(false),
        EmojiAddCommand::Choose(file) => return choose(ctx, file),
        EmojiAddCommand::Add { name, what } => return add(ctx, &name, what),
    }
    ctx.publish();
}

fn choose<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, PickedFile(path): PickedFile) {
    let pick = {
        let mut m = ctx.model.lock().unwrap();
        if m.emoji_add.view.phase == AddPhase::Busy {
            return;
        }
        m.emoji_add.open = true;
        m.emoji_add.view.phase = AddPhase::Idle;
        m.emoji_add.picks += 1;
        m.emoji_add.picks
    };
    let ctx = ctx.clone();
    ctx.clone().spawn_pending(async move {
        let read = tokio::task::spawn_blocking(move || {
            let meta = std::fs::metadata(&path).map_err(|_| PictureProblem::Unreadable)?;
            // A pipe would never end.
            if !meta.is_file() {
                return Err(PictureProblem::Unreadable);
            }
            if meta.len() > crate::emoji_add::EMOJI_PICTURE_MAX as u64 {
                return Err(PictureProblem::TooLarge);
            }
            let bytes = std::fs::read(&path).map_err(|_| PictureProblem::Unreadable)?;
            check_picture(&bytes)
        })
        .await
        .unwrap_or(Err(PictureProblem::Unreadable));
        {
            let mut m = ctx.model.lock().unwrap();
            if m.emoji_add.picks != pick {
                return;
            }
            m.emoji_add.chosen(read);
        }
        ctx.publish();
    });
}

/// Checked again here, then sent. The set changes once Slack has taken it.
fn add<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, typed: &str, what: NewEmoji) {
    let checked = {
        let mut m = ctx.model.lock().unwrap();
        if m.emoji_add.view.phase == AddPhase::Busy {
            return;
        }
        m.emoji_add.open = true;
        let checked =
            check_name(typed, &m.emoji)
                .map_err(|p| p.text())
                .and_then(|name| match what {
                    NewEmoji::Alias(target) => {
                        let target = m.emoji.alias_target(&target).ok_or(NO_TARGET)?;
                        Ok((name, NewEmoji::Alias(target)))
                    }
                    picture => Ok((name, picture)),
                });
        m.emoji_add.view.phase = match &checked {
            Ok(_) => AddPhase::Busy,
            Err(why) => AddPhase::Refused((*why).to_string()),
        };
        checked.ok()
    };
    ctx.publish();
    let Some((name, what)) = checked else { return };
    let closings = ctx.model.lock().unwrap().emoji_add.closings;
    let writing = ctx.rereads.emoji.write();
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let answer = ctx.source.emoji_add(&name, &what).await;
        match answer {
            Ok(value) => {
                let value = stored(value);
                apply(&ctx, |e| Some(e.with(&name, value)));
                {
                    let mut m = ctx.model.lock().unwrap();
                    // A dialog opened since keeps what was chosen in it.
                    let here = m.emoji_add.open && m.emoji_add.closings == closings;
                    if here {
                        m.emoji_add.view.picture = None;
                    }
                    m.emoji_add.view.phase = match here {
                        true => AddPhase::Done(name.clone()),
                        false => AddPhase::Idle,
                    };
                }
                ctx.toast(format!("Added :{name}:"), None);
            }
            Err(e) => refused(&ctx, e, closings),
        }
        drop(writing);
    });
}

fn refused<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, e: slack_api::Error, closings: u64) {
    let auth = matches!(e, slack_api::Error::InvalidAuth);
    let e = SyncError::Api(e);
    let why = format!("{REFUSED} {}", user_message(&e));
    let open = {
        let mut m = ctx.model.lock().unwrap();
        let open = m.emoji_add.open && m.emoji_add.closings == closings;
        m.emoji_add.view.phase = match open {
            true => AddPhase::Refused(why.clone()),
            false => AddPhase::Idle,
        };
        open
    };
    if auth {
        ctx.fail(e);
    } else if open {
        ctx.publish();
    } else {
        ctx.toast(why, None);
    }
}

/// An `emoji.list` value as the cache and the model keep it: no file token in a URL.
fn stored(value: EmojiValue) -> String {
    match value {
        EmojiValue::Url(url) => drop_token(url),
        EmojiValue::Alias(target) => format!("alias:{target}"),
    }
}

/// Puts `change` of the set into the model and the cache; `None` from it means it cannot be
/// applied to what we have. A read in flight is stale either way.
fn apply<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    change: impl FnOnce(&CustomEmoji) -> Option<CustomEmoji>,
) -> bool {
    let next = {
        let mut m = ctx.model.lock().unwrap();
        ctx.rereads.emoji.changed();
        let Some(next) = change(&m.emoji) else {
            return false;
        };
        m.set_emoji(next);
        m.emoji.clone()
    };
    // A cache that cannot be written still gives this launch its emoji.
    let _ = ctx
        .store
        .lock()
        .unwrap()
        .replace_custom_emoji(&next.pairs());
    true
}

/// The `emoji_changed` event, on every account; returns whether the view changed. One it cannot
/// apply reads the list again.
pub(crate) fn changed<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, change: EmojiChange) -> bool {
    let applied = apply(ctx, |e| match change {
        EmojiChange::Add { name, value } => Some(e.with(&name, stored(value))),
        EmojiChange::Remove { names } => Some(e.without(&names)),
        EmojiChange::Rename {
            old_name,
            new_name,
            value,
        } => e.renamed(&old_name, &new_name, value.map(stored)),
        EmojiChange::Reload => None,
    });
    if !applied {
        reread::trigger(ctx, List::Emoji);
    }
    applied
}

/// Reads `emoji.list` into the cache and the model.
pub(super) async fn read<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) -> Outcome {
    let reread = &ctx.rereads.emoji;
    let at = reread.start();
    let Ok(list) = ctx.source.emoji_list().await else {
        return Outcome::Failed;
    };
    let pairs: Vec<(String, String)> = list
        .emoji
        .into_iter()
        .map(|(name, v)| (name, stored(v)))
        .collect();
    {
        let mut m = ctx.model.lock().unwrap();
        if !reread.claim(at) {
            return Outcome::Crossed;
        }
        m.set_emoji(CustomEmoji::from_pairs(pairs.clone()));
    }
    let _ = ctx.store.lock().unwrap().replace_custom_emoji(&pairs);
    ctx.publish();
    Outcome::Applied
}
