//! Using the controls of app messages and dialogs: what names a control, what a user chose,
//! what to draw ([`control`]) and what to send ([`action`]). Pure: no I/O.

pub(crate) mod action;
pub(crate) mod carry;
pub mod control;
pub mod menu;
pub(crate) mod options;
pub mod time;
pub(crate) mod uses;

#[cfg(test)]
mod tests;

use chrono::{NaiveDate, NaiveTime};
use slack_api::{AppRef, Container, ElementValue};
use slack_store::{
    AttachmentRecord, BlockRecord, ElementOptionRecord, ElementRecord, MessageRecord,
    OptionGroupRecord, PickerKindRecord, PicksRecord,
};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
pub use uses::Uses;

/// Tells the element a control was drawn from: a use of one that changed since sends nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp(u64);

impl Stamp {
    /// `None` for an element that sends nothing.
    pub(crate) fn of(e: &ElementRecord) -> Option<Self> {
        let mut h = DefaultHasher::new();
        e.info()?.raw.as_ref()?.0.hash(&mut h);
        Some(Self(h.finish()))
    }
}

/// What a control is in.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Place {
    Message {
        conversation: String,
        ts: String,
    },
    /// The dialog with this view id.
    View(String),
}

/// `Debug` leaves out the view id: it is never logged.
impl fmt::Debug for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message { conversation, ts } => write!(f, "Message({conversation}, {ts})"),
            Self::View(_) => f.write_str("View"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ControlKey {
    Block {
        block: String,
        action: String,
    },
    /// A legacy attachment action, by its own `id`.
    Legacy(String),
    /// A legacy attachment action without one, by its position in the attachment.
    LegacyAt(usize),
}

/// Names one control.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ControlId {
    pub place: Place,
    /// The attachment it is in, if any.
    pub attachment: Option<i64>,
    pub key: ControlKey,
}

impl ControlId {
    /// The id of `e`, at `index` in its block. `None` for one that cannot be named.
    pub(crate) fn new(
        place: Place,
        attachment: Option<i64>,
        e: &ElementRecord,
        index: usize,
    ) -> Option<Self> {
        let info = e.info()?;
        let key = match &info.legacy {
            Some(l) => match &l.id {
                Some(id) => ControlKey::Legacy(id.clone()),
                None => ControlKey::LegacyAt(index),
            },
            None => ControlKey::Block {
                block: info.block_id.clone()?,
                action: info.action_id.clone()?,
            },
        };
        Some(Self {
            place,
            attachment,
            key,
        })
    }

    pub(crate) fn container(&self) -> Container {
        match (&self.place, self.attachment) {
            (Place::View(id), _) => Container::View {
                view_id: id.clone(),
            },
            (Place::Message { conversation, ts }, None) => Container::Message {
                channel: conversation.clone(),
                ts: ts.clone(),
                ephemeral: false,
            },
            (Place::Message { conversation, ts }, Some(attachment_id)) => Container::Attachment {
                channel: conversation.clone(),
                ts: ts.clone(),
                attachment_id,
                ephemeral: false,
            },
        }
    }
}

/// Names an option core holds, by position. An app's value never leaves core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OptionKey {
    /// Among the element's own options, across its groups.
    Own(usize),
    /// Among the element's initial options, for one that is not in its own list.
    Initial(usize),
    /// Among the options the app suggested for the search `query`, across groups.
    Found { query: u64, index: usize },
}

/// What a user chose in a control.
#[derive(Clone, PartialEq, Eq)]
pub enum Choice {
    /// A button.
    Press,
    /// Of a static or external menu, an overflow, checkboxes (all ticked ones) or radios.
    Options(Vec<OptionKey>),
    Users(Vec<String>),
    Conversations(Vec<String>),
    Channels(Vec<String>),
    Date(NaiveDate),
    Time(NaiveTime),
    /// Unix seconds.
    DateTime(i64),
    Text(String),
    /// The earlier choice is taken away.
    Cleared,
}

/// Only the kind of choice: a pick that is not sent yet, and typed text, are never logged.
impl fmt::Debug for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Press => "Press",
            Self::Options(_) => "Options",
            Self::Users(_) => "Users",
            Self::Conversations(_) => "Conversations",
            Self::Channels(_) => "Channels",
            Self::Date(_) => "Date",
            Self::Time(_) => "Time",
            Self::DateTime(_) => "DateTime",
            Self::Text(_) => "Text",
            Self::Cleared => "Cleared",
        })
    }
}

/// The options an app suggested, by the number of the search. A search with a chosen option
/// stays here as long as the choice does.
pub(crate) type Found = BTreeMap<u64, Vec<OptionGroupRecord>>;

/// What core remembers of a control since it was drawn first.
#[derive(Debug, Clone, Default)]
pub(crate) struct Held {
    /// `None` until something is chosen: the element's initial choice counts.
    pub choice: Option<Choice>,
    pub found: Found,
    /// What chosen people, channels and conversations are called, by id, as the menu listed them.
    pub labels: BTreeMap<String, String>,
    /// The call with `choice` failed: the same one may go again.
    pub unsent: bool,
}

/// A text input of a dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextInput {
    /// Slack's `type`, such as `plain_text_input`.
    pub wire_type: &'static str,
    pub block_id: String,
    pub action_id: String,
    pub initial: Option<ElementValue>,
}

/// Anything that takes a choice.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Field<'a> {
    Element(&'a ElementRecord),
    Text(&'a TextInput),
}

impl Field<'_> {
    /// The choice the app put in it.
    pub(crate) fn initial(self) -> Option<Choice> {
        match self {
            Field::Element(e) => initial(e),
            Field::Text(t) => t.initial.as_ref().map(|v| Choice::Text(v.0.clone())),
        }
    }
}

fn initial(e: &ElementRecord) -> Option<Choice> {
    let first = |ids: &[String], multi: bool| {
        let n = if multi { ids.len() } else { 1 };
        ids.iter().take(n).cloned().collect::<Vec<_>>()
    };
    match e {
        ElementRecord::Select(s) => match &s.initial {
            PicksRecord::Options(list) => initial_options(e, list, s.multi),
            PicksRecord::Ids(ids) if ids.is_empty() => None,
            PicksRecord::Ids(ids) => {
                use slack_store::SelectSourceRecord as S;
                let ids = first(ids, s.multi);
                match s.source {
                    S::Users => Some(Choice::Users(ids)),
                    S::Conversations { .. } => Some(Choice::Conversations(ids)),
                    S::Channels => Some(Choice::Channels(ids)),
                    S::Static | S::External { .. } => None,
                }
            }
        },
        ElementRecord::Choices(c) => initial_options(e, &c.initial, !c.radio),
        ElementRecord::Picker(p) => {
            let v = p.initial.as_deref()?;
            match p.kind {
                PickerKindRecord::Date => time::read_date(v).map(Choice::Date),
                PickerKindRecord::Time => time::read_time(v).map(Choice::Time),
                PickerKindRecord::DateTime => time::read_unix(v).map(Choice::DateTime),
            }
        }
        ElementRecord::Button(_)
        | ElementRecord::Overflow(_)
        | ElementRecord::Unsupported { .. } => None,
    }
}

fn initial_options(e: &ElementRecord, list: &[ElementOptionRecord], many: bool) -> Option<Choice> {
    let own = |o: &ElementOptionRecord| {
        let at = |same: &dyn Fn(&ElementOptionRecord) -> bool| own_options(e).position(same);
        at(&|own| own.raw == o.raw)
            .or_else(|| at(&|own| own.value.is_some() && own.value == o.value))
            .map(OptionKey::Own)
    };
    let keys: Vec<_> = list
        .iter()
        .take(if many { list.len() } else { 1 })
        .enumerate()
        .map(|(i, o)| own(o).unwrap_or(OptionKey::Initial(i)))
        .collect();
    (!keys.is_empty()).then_some(Choice::Options(keys))
}

/// The element's own options, across its groups.
fn own_options(e: &ElementRecord) -> impl Iterator<Item = &ElementOptionRecord> {
    let (groups, flat): (&[OptionGroupRecord], &[ElementOptionRecord]) = match e {
        ElementRecord::Select(s) => (&s.groups, &[]),
        ElementRecord::Overflow(o) => (&[], &o.options),
        ElementRecord::Choices(c) => (&[], &c.options),
        _ => (&[], &[]),
    };
    groups.iter().flat_map(|g| &g.options).chain(flat)
}

/// The option `key` names. `None` when it is gone.
fn option<'a>(
    e: &'a ElementRecord,
    key: OptionKey,
    found: &'a Found,
) -> Option<&'a ElementOptionRecord> {
    match key {
        OptionKey::Own(i) => own_options(e).nth(i),
        OptionKey::Initial(i) => match e {
            ElementRecord::Select(s) => match &s.initial {
                PicksRecord::Options(list) => list.get(i),
                PicksRecord::Ids(_) => None,
            },
            ElementRecord::Choices(c) => c.initial.get(i),
            _ => None,
        },
        OptionKey::Found { query, index } => found
            .get(&query)?
            .iter()
            .flat_map(|g| &g.options)
            .nth(index),
    }
}

/// The attachments of `m` an app put there, with their ids (the position when Slack gave none).
/// Not forwarded messages: their controls belong to another message.
fn app_attachments(m: &MessageRecord) -> impl Iterator<Item = (i64, &AttachmentRecord)> {
    m.attachments
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.is_share && !a.is_msg_unfurl)
        .map(|(i, a)| (a.id.unwrap_or(i as i64 + 1), a))
}

/// The controls of a block.
pub(crate) fn elements(b: &BlockRecord) -> &[ElementRecord] {
    match b {
        BlockRecord::Actions { elements } => elements,
        BlockRecord::Section { accessory, .. } => accessory.as_slice(),
        _ => &[],
    }
}

/// The people an app preselected in `e`.
pub(crate) fn initial_users(e: &ElementRecord) -> Vec<String> {
    match initial(e) {
        Some(Choice::Users(ids)) => ids,
        _ => Vec::new(),
    }
}

/// Every control of `m` that can be named, in order.
pub(crate) fn message_controls(m: &MessageRecord) -> Vec<(ControlId, &ElementRecord)> {
    let place = Place::Message {
        conversation: m.channel.clone(),
        ts: m.ts.clone(),
    };
    let own = m.blocks.iter().map(|b| (None, b));
    let attached =
        app_attachments(m).flat_map(|(id, a)| a.blocks.iter().map(move |b| (Some(id), b)));
    own.chain(attached)
        .flat_map(|(attachment, b)| {
            elements(b)
                .iter()
                .enumerate()
                .map(move |(i, e)| (attachment, i, e))
        })
        .filter_map(|(attachment, i, e)| {
            Some((ControlId::new(place.clone(), attachment, e, i)?, e))
        })
        .collect()
}

/// The app behind the controls of `m`, or of one attachment of it. `team` is the signed-in
/// team. `None` without a bot: its controls cannot be used.
pub(crate) fn app_ref(m: &MessageRecord, attachment: Option<i64>, team: &str) -> Option<AppRef> {
    let attached = match attachment {
        Some(id) => Some(app_attachments(m).find(|(i, _)| *i == id)?.1),
        None => None,
    };
    let (bot_id, app_id) = match attached.and_then(|a| Some((a.bot_id.as_ref()?, &a.app_id))) {
        // The message's app only when it is the same bot.
        Some((bot, app)) if m.bot_id.as_ref() == Some(bot) => {
            (bot, app.as_ref().or(m.app_id.as_ref()))
        }
        Some((bot, app)) => (bot, app.as_ref()),
        None => (m.bot_id.as_ref()?, m.app_id.as_ref()),
    };
    let bot = m.bot.as_ref();
    Some(AppRef {
        bot_id: bot_id.clone(),
        app_id: app_id.cloned(),
        team_id: bot
            .and_then(|b| b.team_id.clone())
            .unwrap_or_else(|| team.to_string()),
        function_execution_id: bot.and_then(|b| b.function_execution_id.clone()),
    })
}

/// What is held of the controls of a message.
pub(crate) type HeldChoices = HashMap<ControlId, Held>;
