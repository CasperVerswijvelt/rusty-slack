//! Slash commands (phase 8 T6): parsing a document that starts with one, planning what runs
//! (D6: built-ins with documented calls, everything else through `chat.command`), the command
//! list the composer offers, and the ephemeral rows a command's reply and Slack's ephemeral
//! messages show (D7: memory only).

mod builtins;
mod dnd_args;
mod errors;
mod open;
mod table;
mod write;

use crate::autocomplete::{AcCommand, CommandSource};
use crate::mrkdwn::NameLookup;
use crate::richtext::{Doc, DocBlock, Inline};
use crate::view::RowContext;
use crate::{BlockRow, ControlPress, ControlRow};
use slack_api::{Block, Bot, ButtonElement, Element, ElementValue, Message, SlashCommand};
use slack_store::MessageRecord;
use std::collections::HashMap;
use tokio::time::{Duration, Instant};

pub use dnd_args::{DndArg, dnd_minutes};
pub(crate) use errors::command_error;
pub(crate) use open::search_terms;
pub use open::{
    FEEDBACK_URL, PaneCommand, SlashOpen, SlashOpened, pane_command, runs_beside_files,
};
pub(crate) use table::TABLE;
pub(crate) use write::{Matched, To, match_names, only_mention, strip};

/// The person typed after `/remove`: one line, without its `@`.
pub(crate) fn plain_name(who: &Doc) -> String {
    let line = builtins::line(who);
    line.strip_prefix('@').unwrap_or(&line).to_string()
}

/// How long a command Slack called unknown fails locally in the same channel.
const UNKNOWN_FOR: Duration = Duration::from_secs(30);
/// Most ephemeral rows kept, oldest dropped first.
const MAX_ROWS: usize = 50;
/// Who a command's own reply comes from.
pub(crate) const SLACKBOT: &str = "Slackbot";

/// A command typed at the start of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashInput {
    /// The word after the slash, lowercase.
    pub command: String,
    /// The text after the word, with its pills.
    pub args_doc: Doc,
    /// The word as typed, with its slash.
    pub disp: String,
}

/// `doc` as a command: its first paragraph starts with `/word` followed by a space or the end.
/// A command anywhere else, or a path such as `/usr/bin`, is plain text.
pub fn parse(doc: &Doc) -> Option<SlashInput> {
    let DocBlock::Paragraph(inlines) = doc.blocks.first()? else {
        return None;
    };
    let Inline::Text { text, style } = inlines.first()? else {
        return None;
    };
    let rest = text.strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let word = &rest[..end];
    if word.is_empty()
        || !word
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
    {
        return None;
    }
    let mut first: Vec<Inline> = Vec::new();
    let tail = rest[end..].trim_start();
    if !tail.is_empty() {
        first.push(Inline::Text {
            text: tail.into(),
            style: *style,
        });
    }
    first.extend(inlines[1..].iter().cloned());
    let mut blocks = Vec::new();
    if !first.is_empty() {
        blocks.push(DocBlock::Paragraph(first));
    }
    blocks.extend(doc.blocks[1..].iter().cloned());
    Some(SlashInput {
        command: word.to_lowercase(),
        args_doc: Doc { blocks },
        disp: format!("/{word}"),
    })
}

/// The message that running `doc` as a command posts: an ordinary one
/// ([`SlashAction::PostDoc`]), or the text of `/me`. The flag is true when it goes to the
/// channel from a thread too.
pub(crate) fn posted_doc(doc: &Doc) -> Option<(Doc, bool)> {
    let input = parse(doc)?;
    if input.command == "me" {
        return Some((input.args_doc, true));
    }
    builtins::posted(&input).map(|doc| (doc, false))
}

/// Whether sending `doc` runs a command (the app sends [`crate::Command::RunSlash`] then).
pub fn is_slash_command(doc: &Doc) -> bool {
    parse(doc).is_some()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PresenceChange {
    Away,
    Auto,
}

/// What a command does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SlashAction {
    Me(String),
    /// `/shrug`: the document to send.
    PostDoc(Doc),
    OpenStatus,
    /// Something the app opens.
    Open(SlashOpen),
    /// `/collapse` (true) and `/expand`: every picture of the conversation.
    FoldAll(bool),
    /// `/gif`: the GIF picker on this query, the featured GIFs when empty.
    OpenGifs(String),
    ClearStatus,
    SetStatus {
        emoji: String,
        text: String,
    },
    Presence(PresenceChange),
    DndSnooze(u32),
    DndOff,
    Mute {
        channel: String,
        muted: bool,
    },
    Leave(String),
    Invite {
        channel: String,
        users: Vec<String>,
    },
    Topic {
        channel: String,
        text: String,
    },
    /// `/archive` of this channel.
    Archive(String),
    /// `/remove`: who, as typed.
    Remove {
        channel: String,
        who: Doc,
    },
    /// `/rename`; no name opens the edit.
    Rename {
        channel: String,
        name: String,
    },
    /// `/description`; no text opens the edit.
    Description {
        channel: String,
        text: String,
    },
    /// `/msg` and `/dm @someone`: an empty `message` only opens the conversation.
    Msg {
        to: To,
        message: Doc,
    },
    /// `chat.command`: `command` is the listed name (with its slash) or the typed word.
    Remote {
        command: String,
        disp: String,
        args: Doc,
    },
    /// Shown as feedback; nothing is sent.
    Error(String),
}

impl SlashAction {
    /// The conversation the command, run in `here`, posts into or changes: an archived one
    /// refuses it. `None` for what is yours or the app's alone.
    pub(crate) fn writes_to<'a>(&'a self, here: &'a str) -> Option<&'a str> {
        match self {
            SlashAction::Me(_)
            | SlashAction::Open(SlashOpen::Snippet)
            | SlashAction::PostDoc(_)
            | SlashAction::OpenGifs(_)
            | SlashAction::Remote { .. } => Some(here),
            SlashAction::Leave(channel)
            | SlashAction::Invite { channel, .. }
            | SlashAction::Topic { channel, .. }
            | SlashAction::Remove { channel, .. }
            | SlashAction::Rename { channel, .. }
            | SlashAction::Description { channel, .. } => Some(channel),
            // Each says itself why: its target is not `here`.
            SlashAction::Archive(_) | SlashAction::Msg { .. } => None,
            // Muting stays offered for an archived channel.
            SlashAction::Mute { .. }
            | SlashAction::Open(_)
            | SlashAction::OpenStatus
            | SlashAction::FoldAll(_)
            | SlashAction::ClearStatus
            | SlashAction::SetStatus { .. }
            | SlashAction::Presence(_)
            | SlashAction::DndSnooze(_)
            | SlashAction::DndOff
            | SlashAction::Error(_) => None,
        }
    }
}

/// What [`plan`] looks at besides the command.
pub(crate) struct PlanCtx<'a> {
    pub conversation: &'a str,
    pub thread: Option<&'a str>,
    /// The loaded command list.
    pub commands: &'a [SlashCommand],
    /// `/gif` opens our GIF picker.
    pub runs_gif: bool,
    /// You are away, by hand as far as known.
    pub self_away: bool,
    /// The muted conversations.
    pub muted: &'a [String],
    /// Names (lowercase, no slash) Slack called unknown here within the last 30 s.
    pub recent_unknown: &'a [String],
}

/// The built-ins win over the list (`/gif` does not); then a name Slack just called unknown, or
/// a command that does not run in threads, fails here; the rest goes to Slack (which answers
/// `unknown_command` for a name it lacks).
pub(crate) fn plan(input: &SlashInput, ctx: &PlanCtx) -> SlashAction {
    if let Some(action) = builtins::plan(input, ctx) {
        return action;
    }
    let listed = find(ctx.commands, &input.command);
    match listed {
        None if ctx.recent_unknown.contains(&input.command) => {
            return SlashAction::Error(errors::unknown(&input.disp));
        }
        Some(c) if ctx.thread.is_some() && !c.runnable_in_thread => {
            return SlashAction::Error(errors::in_threads(&input.disp));
        }
        _ => {}
    }
    SlashAction::Remote {
        command: listed.map_or_else(|| format!("/{}", input.command), |c| c.name.clone()),
        disp: input.disp.clone(),
        args: input.args_doc.clone(),
    }
}

/// The listed command called `name` (lowercase, no slash) by its name, canonical name or alias.
pub(crate) fn find<'a>(commands: &'a [SlashCommand], name: &str) -> Option<&'a SlashCommand> {
    let is = |n: &str| n.trim_start_matches('/').to_lowercase() == name;
    commands.iter().find(|c| {
        is(&c.name)
            || c.canonical_name.as_deref().is_some_and(is)
            || c.aliases.iter().any(|a| is(a))
    })
}

/// A line only you see: a command's reply or error, or an ephemeral message an app sent.
#[derive(Debug, Clone, PartialEq)]
pub struct EphemeralRow {
    /// For [`crate::Command::DismissEphemeral`].
    pub id: u64,
    pub conversation: String,
    /// The thread it belongs to; `None` in the conversation itself.
    pub thread: Option<String>,
    /// Drawn as any message.
    pub message: crate::MessageRow,
    /// Changes with each edit of the message: a press names the one it saw.
    pub rev: u64,
    /// A press is on its way: the buttons wait. Those that can be pressed carry a
    /// [`crate::ControlPress`] in `message`.
    pub busy: bool,
}

impl EphemeralRow {
    /// [`crate::MessageRow::a11y_label`], saying first that nobody else sees it.
    pub fn a11y_label(&self, today: chrono::NaiveDate) -> String {
        format!("Only visible to you. {}", self.message.a11y_label(today))
    }
}

/// An ephemeral message as held; the view makes its [`EphemeralRow`].
pub(crate) struct Ephemeral {
    pub id: u64,
    pub rec: MessageRecord,
    /// The name the message gives its sender besides a `username`, for one nobody knows.
    called: Option<String>,
    /// What a press of each control in the attachments' `actions` blocks sends, in order, with
    /// the id of its attachment. `None` for one we cannot press, and for all without a bot to
    /// press through. Controls in the message's own blocks are left out: what a press of those
    /// sends is not known. In memory only.
    pub presses: Vec<(i64, Option<ElementValue>)>,
    /// Bumped by each edit of the message.
    pub rev: u64,
    /// The buttons wait: a press is on its way, or Slack took it and the app has not answered.
    pub busy: bool,
    /// A press call is still out; an edit does not free the buttons then.
    pub sending: bool,
    /// A command's own reply or error: the next command in the conversation removes it. An
    /// app's ephemeral stays until dismissed.
    feedback: bool,
}

/// What a press of `b` sends: the element as received, with its block. `None` for one that asks
/// first or opens a link, and for a legacy action.
fn press_action(b: &ButtonElement) -> Option<ElementValue> {
    if b.info.confirm.is_some() {
        return None;
    }
    let mut v: serde_json::Value = serde_json::from_str(&b.info.raw.as_ref()?.0).ok()?;
    v.as_object_mut()?
        .insert("block_id".into(), b.info.block_id.clone()?.into());
    Some(ElementValue(v.to_string()))
}

impl Ephemeral {
    fn new(conversation: &str, m: Message, feedback: bool) -> Option<Self> {
        let has_bot = m.bot_id.is_some();
        let named = m.username.as_deref().is_some_and(|n| !n.is_empty());
        let presses = m
            .attachments
            .iter()
            .flatten()
            .enumerate()
            .flat_map(|(i, a)| {
                let id = a.id.unwrap_or(i as i64 + 1);
                a.blocks.iter().map(move |b| (id, b))
            })
            .filter_map(|(id, b)| match b {
                Block::Actions { elements, .. } => Some(elements.iter().map(move |e| (id, e))),
                _ => None,
            })
            .flatten()
            .map(|(id, e)| match e {
                Element::Button(b) if has_bot => (id, press_action(b)),
                _ => (id, None),
            })
            .collect();
        let mut rec = crate::sync::records(conversation, vec![m]).pop()?;
        let called = match named {
            true => None,
            false => rec.author_name.take(),
        };
        Some(Self {
            id: 0,
            rec,
            called,
            presses,
            rev: 0,
            busy: false,
            sending: false,
            feedback,
        })
    }

    /// The row: named by the message, else its known sender, else its bot, else Slackbot.
    pub fn row(
        &self,
        bots: &HashMap<String, Bot>,
        names: &impl NameLookup,
        tz: chrono_tz::Tz,
    ) -> EphemeralRow {
        let mut rec = self.rec.clone();
        let bot = rec.bot_id.as_ref().and_then(|b| bots.get(b));
        let known = rec.user.as_deref().and_then(|u| names.user(u)).is_some();
        if rec.author_name.is_some() || !known {
            rec.user = None;
            rec.author_name = rec
                .author_name
                .or_else(|| bot?.name.clone())
                .or_else(|| self.called.clone())
                .or_else(|| Some(SLACKBOT.into()));
        }
        if let Some(own) = &mut rec.bot {
            own.image = own.image.take().or_else(|| bot?.image.clone());
        }
        let mut message =
            crate::view::build_row(&rec, None, names, tz, RowContext::default(), false, None);
        self.set_presses(&mut message);
        EphemeralRow {
            id: self.id,
            conversation: rec.channel,
            thread: rec.thread_ts.filter(|t| *t != rec.ts),
            message,
            rev: self.rev,
            busy: self.busy,
        }
    }

    /// Gives the buttons of `message` their press: its controls and `presses` are in one order.
    fn set_presses(&self, message: &mut crate::MessageRow) {
        let controls: Vec<&mut ControlRow> = message
            .attachments
            .iter_mut()
            .flat_map(|a| &mut a.blocks)
            .filter_map(|b| match b {
                BlockRow::Actions(list) => Some(list),
                _ => None,
            })
            .flatten()
            .collect();
        // Never press another button than the one shown.
        if controls.len() != self.presses.len() {
            return;
        }
        for (button, (c, (_, raw))) in controls.into_iter().zip(&self.presses).enumerate() {
            if raw.is_some() {
                (c.control.enabled, c.control.busy) = (!self.busy, self.busy);
                c.press = Some(ControlPress {
                    id: self.id,
                    rev: self.rev,
                    button,
                });
            }
        }
    }
}

/// The command list and the ephemeral rows, in memory.
#[derive(Default)]
pub(crate) struct State {
    pub commands: Vec<SlashCommand>,
    /// Bumped when `commands` changes.
    pub commands_gen: u64,
    pub rows: Vec<Ephemeral>,
    /// The bots behind ephemerals that named none, by bot id.
    pub bots: HashMap<String, Bot>,
    next_id: u64,
    /// (conversation, name) Slack called unknown, and when.
    unknown: Vec<(String, String, Instant)>,
    /// Bumped by each `/status` without arguments: the app opens the Set status modal.
    pub open_status_seq: u64,
    /// The last command that opens something.
    pub opened: Option<SlashOpened>,
    /// The command waiting for a yes or no, by the `seq` of its `opened`.
    pub asked: Option<(u64, crate::sync::Asked)>,
    /// The last `/collapse` or `/expand`.
    pub fold_all: Option<crate::image_fold::FoldAll>,
    /// The last `/gif`.
    pub gif_open: Option<crate::gifs::GifOpen>,
}

impl State {
    /// The ts of a row we make: now, apart from the other rows.
    pub fn feedback_ts(&self) -> String {
        format!("{}.{:06}", crate::saved::now_secs(), self.next_id)
    }

    /// Adds an ephemeral message; one with the ts of a held row takes its place. Whether it
    /// is a new row, the last one then.
    pub fn add(&mut self, conversation: &str, m: Message, feedback: bool) -> bool {
        if self.find(conversation, &m.ts).is_some() {
            self.change(conversation, m);
            return false;
        }
        let Some(mut row) = Ephemeral::new(conversation, m, feedback) else {
            return false;
        };
        self.next_id += 1;
        row.id = self.next_id;
        self.rows.push(row);
        let extra = self.rows.len().saturating_sub(MAX_ROWS);
        self.rows.drain(..extra);
        true
    }

    /// An app edited its ephemeral; whether it is still held (not dismissed).
    pub fn change(&mut self, conversation: &str, m: Message) -> bool {
        let Some(at) = self.find(conversation, &m.ts) else {
            return false;
        };
        // A press of the old picture no longer fits, even when the edit cannot be read.
        let old = &mut self.rows[at];
        old.rev += 1;
        // A press call stays on its way: only its answer ends it. An edit ends the wait after
        // it.
        let (id, sending, rev) = (old.id, old.sending, old.rev);
        if let Some(row) = Ephemeral::new(conversation, m, old.feedback) {
            self.rows[at] = Ephemeral {
                id,
                rev,
                busy: sending,
                sending,
                ..row
            };
        }
        true
    }

    /// An app deleted its ephemeral; whether it was held.
    pub fn remove(&mut self, conversation: &str, ts: &str) -> bool {
        let at = self.find(conversation, ts);
        at.map(|at| self.rows.remove(at)).is_some()
    }

    fn find(&self, conversation: &str, ts: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| r.rec.channel == conversation && r.rec.ts == ts)
    }

    /// Drops the command feedback of `conversation`; whether any went.
    pub fn drop_feedback(&mut self, conversation: &str) -> bool {
        let before = self.rows.len();
        self.rows
            .retain(|r| !(r.feedback && r.rec.channel == conversation));
        self.rows.len() != before
    }

    pub fn dismiss(&mut self, id: u64) -> bool {
        let before = self.rows.len();
        self.rows.retain(|r| r.id != id);
        self.rows.len() != before
    }

    pub fn note_unknown(&mut self, conversation: &str, name: &str) {
        let now = Instant::now();
        self.unknown
            .retain(|(_, _, at)| now.duration_since(*at) < UNKNOWN_FOR);
        self.unknown.push((conversation.into(), name.into(), now));
    }

    /// The names called unknown in `conversation` within the last 30 s.
    pub fn recent_unknown(&self, conversation: &str) -> Vec<String> {
        let now = Instant::now();
        self.unknown
            .iter()
            .filter(|(c, _, at)| c == conversation && now.duration_since(*at) < UNKNOWN_FOR)
            .map(|(_, n, _)| n.clone())
            .collect()
    }
}

/// The loaded list as the composer's `/` rows.
pub(crate) struct LoadedCommands<'a>(pub &'a [SlashCommand]);

impl CommandSource for LoadedCommands<'_> {
    fn loaded(&self) -> Vec<AcCommand> {
        let mut seen = std::collections::HashSet::new();
        self.0
            .iter()
            .filter(|c| seen.insert(c.name.to_lowercase()))
            .map(|c| AcCommand {
                name: c.name.trim_start_matches('/').to_string(),
                aliases: Vec::new(),
                description: c.desc.clone(),
                usage: c.usage.clone(),
                app: c.app_name.clone().filter(|a| !a.is_empty()),
            })
            .collect()
    }
}
