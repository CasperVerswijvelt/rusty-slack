//! Slash commands (phase 8 T6): parsing a document that starts with one, planning what runs
//! (D6: built-ins with documented calls, everything else through `chat.command`), the command
//! list the composer offers, and the ephemeral rows a command's reply and Slack's ephemeral
//! messages show (D7: memory only).

mod builtins;
mod dnd_args;
mod errors;

use crate::autocomplete::{AcCommand, CommandSource};
use crate::richtext::{Doc, DocBlock, Inline};
use slack_api::SlashCommand;
use tokio::time::{Duration, Instant};

pub use dnd_args::{DndArg, dnd_minutes};
pub(crate) use errors::command_error;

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
    /// `chat.command`: `command` is the listed name (with its slash) or the typed word.
    Remote {
        command: String,
        disp: String,
        args: Doc,
    },
    /// Shown as feedback; nothing is sent.
    Error(String),
}

/// What [`plan`] looks at besides the command.
pub(crate) struct PlanCtx<'a> {
    pub conversation: &'a str,
    pub thread: Option<&'a str>,
    /// The loaded command list.
    pub commands: &'a [SlashCommand],
    /// Your presence is away.
    pub self_away: bool,
    /// The muted conversations.
    pub muted: &'a [String],
    /// Names (lowercase, no slash) Slack called unknown here within the last 30 s.
    pub recent_unknown: &'a [String],
}

/// The built-ins win over the list; then a name Slack just called unknown, or a command that
/// does not run in threads, fails here; the rest goes to Slack (which answers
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
fn find<'a>(commands: &'a [SlashCommand], name: &str) -> Option<&'a SlashCommand> {
    let is = |n: &str| n.trim_start_matches('/').to_lowercase() == name;
    commands.iter().find(|c| {
        is(&c.name)
            || c.canonical_name.as_deref().is_some_and(is)
            || c.aliases.iter().any(|a| is(a))
    })
}

/// A line only you see: a command's reply or error, or an ephemeral message Slack sent.
#[derive(Debug, Clone, PartialEq)]
pub struct EphemeralRow {
    /// For [`crate::Command::DismissEphemeral`].
    pub id: u64,
    pub conversation: String,
    /// The thread it belongs to; `None` in the conversation itself.
    pub thread: Option<String>,
    /// mrkdwn.
    pub text: String,
    /// `text` parsed for drawing (filled when the view is built).
    pub spans: Vec<crate::Span>,
    /// Who says it: "Slackbot", or the app or person.
    pub from: String,
    /// Slack ts of the reply (its own, or the time we made the row).
    pub ts: String,
    /// `ts` as the clock of message rows (filled when the view is built).
    pub time_label: String,
    /// What a screen reader says (filled when the view is built).
    pub a11y_label: String,
    /// A command's own reply or error: the next command in the conversation removes it. An
    /// app's ephemeral stays until dismissed.
    pub feedback: bool,
}

/// The command list and the ephemeral rows, in memory.
#[derive(Default)]
pub(crate) struct State {
    pub commands: Vec<SlashCommand>,
    /// Bumped when `commands` changes.
    pub commands_gen: u64,
    pub rows: Vec<EphemeralRow>,
    next_id: u64,
    /// (conversation, name) Slack called unknown, and when.
    unknown: Vec<(String, String, Instant)>,
    /// Bumped by each `/status` without arguments: the app opens the Set status modal.
    pub open_status_seq: u64,
}

impl State {
    pub fn add_row(
        &mut self,
        conversation: &str,
        thread: Option<String>,
        text: String,
        from: String,
        ts: Option<String>,
        feedback: bool,
    ) {
        self.next_id += 1;
        self.rows.push(EphemeralRow {
            id: self.next_id,
            conversation: conversation.into(),
            thread,
            text,
            spans: Vec::new(),
            from,
            ts: ts.unwrap_or_else(|| format!("{}.000000", crate::saved::now_secs())),
            time_label: String::new(),
            a11y_label: String::new(),
            feedback,
        });
        let extra = self.rows.len().saturating_sub(MAX_ROWS);
        self.rows.drain(..extra);
    }

    /// Drops the command feedback of `conversation`; whether any went.
    pub fn drop_feedback(&mut self, conversation: &str) -> bool {
        let before = self.rows.len();
        self.rows
            .retain(|r| !(r.feedback && r.conversation == conversation));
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

    pub fn rows_in(&self, conversation: &str) -> Vec<EphemeralRow> {
        self.rows
            .iter()
            .filter(|r| r.conversation == conversation)
            .cloned()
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
                description: c.desc.clone(),
                usage: c.usage.clone(),
                app: c.app_name.clone().filter(|a| !a.is_empty()),
            })
            .collect()
    }
}
