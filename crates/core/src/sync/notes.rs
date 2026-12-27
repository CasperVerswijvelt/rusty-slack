//! The topic and the description of a conversation: the writes, and what Slack says of them.

use super::channel_admin::refusal;
use super::ctx::Ctx;
use super::in_turn::{Change, change};
use crate::emoji_names::text_names;
use crate::in_turn::{InTurn, Wish};
use crate::model::Model;
use crate::mrkdwn::unescape;
use crate::refused_forms::{FormKey, FormText};
use crate::source::SlackSource;
use slack_api::{ConversationInfo, Error};
use std::sync::Arc;
use tokio::task::JoinHandle;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct NoteOf {
    conversation: String,
    purpose: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Note {
    text: String,
    /// What the form held, and its number in [`crate::refused_forms`].
    typed: String,
    attempt: u64,
}

impl PartialEq for Note {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Wish for Note {}

impl NoteOf {
    fn form(&self) -> FormKey {
        match self.purpose {
            true => FormKey::Description(self.conversation.clone()),
            false => FormKey::Topic(self.conversation.clone()),
        }
    }

    fn text<'a>(&self, info: &'a ConversationInfo) -> &'a str {
        match self.purpose {
            true => &info.purpose.value,
            false => &info.topic.value,
        }
    }

    fn slot<'a>(&self, m: &'a mut Model) -> Option<&'a mut String> {
        let f = m.details.facts.get_mut(&self.conversation)?;
        Some(match self.purpose {
            true => &mut f.purpose,
            false => &mut f.topic,
        })
    }
}

impl<S: SlackSource + 'static> Change<S> for NoteOf {
    type Value = Note;

    fn turns(m: &mut Model) -> &mut InTurn<Self, Note> {
        &mut m.details.notes
    }

    fn now(&self, m: &Model) -> Option<Note> {
        let f = m.details.facts.get(&self.conversation);
        let text = f.map(|f| match self.purpose {
            true => f.purpose.clone(),
            false => f.topic.clone(),
        });
        Some(Note {
            text: text.unwrap_or_default(),
            ..Note::default()
        })
    }

    fn show(&self, _: &Ctx<S>, m: &mut Model, v: &Note) {
        if let Some(slot) = self.slot(m) {
            slot.clone_from(&v.text);
        }
    }

    async fn send(&self, ctx: &Arc<Ctx<S>>, _: &Note, to: &Note) -> slack_api::Result<()> {
        let NoteOf {
            conversation,
            purpose,
        } = self;
        match purpose {
            true => ctx.source.set_purpose(conversation, &to.text).await,
            false => ctx.source.set_topic(conversation, &to.text).await,
        }?;
        let mut m = ctx.model.lock().unwrap();
        let now = m.changes.now();
        if let Some(f) = m.details.facts.get_mut(conversation) {
            f.noted = now;
        }
        Ok(())
    }

    async fn read(&self, ctx: &Arc<Ctx<S>>, _: &Note, to: &Note) -> Option<Note> {
        let info = ctx
            .source
            .conversation_info(&self.conversation)
            .await
            .ok()?;
        // Slack trims the text and escapes `&`, `<` and `>`.
        let (now, sent) = (self.text(&info), to.text.trim());
        if now == sent || unescape(now) == sent {
            return Some(to.clone());
        }
        Some(Note {
            text: now.into(),
            ..Note::default()
        })
    }

    fn words(&self, e: &Error, _: &Note, _: &Note) -> String {
        let (what, other) = match self.purpose {
            _ if e.code() == Some("too_long") => {
                return "That is too long. Topics and descriptions can have up to 250 characters."
                    .into();
            }
            true => (
                "change this description",
                "Couldn't save the description. Try again.",
            ),
            false => ("change this topic", "Couldn't save the topic. Try again."),
        };
        refusal(e, what, other)
    }

    fn given_up(&self, m: &mut Model, wish: &Note) {
        let typed = FormText::Text(wish.typed.clone());
        (m.refused_forms).refused(&self.form(), wish.attempt, typed);
    }
}

/// [`crate::Command::SetTopic`] and [`crate::Command::SetPurpose`].
pub(super) fn set_note<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    conversation: String,
    typed: String,
    purpose: bool,
) -> Option<JoinHandle<bool>> {
    if !ctx.has_conversation(&conversation) {
        return None;
    }
    let of = NoteOf {
        conversation,
        purpose,
    };
    let note = {
        let mut m = ctx.model.lock().unwrap();
        m.details.facts.entry(of.conversation.clone()).or_default();
        Note {
            text: text_names(&typed, &m.emoji),
            attempt: m.refused_forms.sending(&of.form()),
            typed,
        }
    };
    let task = change(ctx, of, |_| Some(note));
    ctx.publish();
    task
}

/// `info`, asked at `since`, says what the notes are. One asked before Slack took ours is old;
/// while ours is on its way it says what Slack has under it.
pub(super) fn heard(m: &mut Model, conversation: &str, info: &ConversationInfo, since: u64) {
    let facts = m.details.facts.get(conversation);
    if facts.is_some_and(|f| f.noted > since) {
        return;
    }
    for purpose in [false, true] {
        let of = NoteOf {
            conversation: conversation.into(),
            purpose,
        };
        let text = of.text(info).to_string();
        let note = Note {
            text: text.clone(),
            ..Note::default()
        };
        if !m.details.notes.heard(&of, note)
            && let Some(slot) = of.slot(m)
        {
            *slot = text;
        }
    }
}
