//! The commands this client runs itself with documented calls (decision D6).

use super::{DndArg, PlanCtx, PresenceChange, SlashAction, SlashInput, dnd_minutes, errors};
use crate::autocomplete::builtin_commands;
use crate::richtext::{Doc, DocBlock, Inline};

/// The shrug Slack appends.
const SHRUG: &str = "\u{af}\\_(\u{30c4})_/\u{af}";

/// The action for a built-in command, or `None` when it is not one (or, for `/dnd`, when its
/// arguments are a form Slack's server reads).
pub(super) fn plan(input: &SlashInput, ctx: &PlanCtx) -> Option<SlashAction> {
    if let Some(doc) = posted(input) {
        return Some(SlashAction::PostDoc(doc));
    }
    let args = &input.args_doc;
    let text = plain(args);
    let usage = || SlashAction::Error(usage_line(input));
    Some(match input.command.as_str() {
        "me" if text.is_empty() => usage(),
        "me" => SlashAction::Me(text),
        "status" => status(&text),
        "collapse" => SlashAction::FoldAll(true),
        "expand" => SlashAction::FoldAll(false),
        "gif" if ctx.runs_gif => SlashAction::OpenGifs(text),
        "away" => SlashAction::Presence(if ctx.self_away {
            PresenceChange::Auto
        } else {
            PresenceChange::Away
        }),
        "dnd" => match dnd_minutes(&text)? {
            DndArg::Minutes(n) => SlashAction::DndSnooze(n),
            DndArg::Off => SlashAction::DndOff,
        },
        "mute" => {
            let channel = pills(args).1.unwrap_or_else(|| ctx.conversation.into());
            let muted = !ctx.muted.contains(&channel);
            SlashAction::Mute { channel, muted }
        }
        "leave" => SlashAction::Leave(ctx.conversation.into()),
        "invite" => {
            let (users, channel, stray) = pills(args);
            if users.is_empty() || stray {
                return Some(usage());
            }
            SlashAction::Invite {
                channel: channel.unwrap_or_else(|| ctx.conversation.into()),
                users,
            }
        }
        "topic" if text.is_empty() => usage(),
        "topic" => SlashAction::Topic {
            channel: ctx.conversation.into(),
            text,
        },
        _ => return None,
    })
}

/// The message a command posts as an ordinary one.
pub(super) fn posted(input: &SlashInput) -> Option<Doc> {
    (input.command == "shrug").then(|| shrug(&input.args_doc))
}

fn usage_line(input: &SlashInput) -> String {
    let hint = builtin_commands()
        .into_iter()
        .find(|c| c.name == input.command)
        .map(|c| c.usage)
        .unwrap_or_default();
    errors::usage(&input.disp, &hint)
}

/// `/status`: nothing opens the modal, `clear` clears, `:emoji: text` or `text` sets.
fn status(text: &str) -> SlashAction {
    if text.is_empty() {
        return SlashAction::OpenStatus;
    }
    if text.eq_ignore_ascii_case("clear") {
        return SlashAction::ClearStatus;
    }
    let lead = text.strip_prefix(':').and_then(|t| t.split_once(':'));
    match lead {
        Some((name, rest))
            if !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+')) =>
        {
            let (mut emoji, mut rest) = (name.to_string(), rest);
            // Its skin tones follow as `:skin-tone-N:`.
            while let Some((tone, after)) = rest
                .strip_prefix(":skin-tone-")
                .and_then(|t| t.split_once(':'))
                .filter(|(tone, _)| matches!(*tone, "2" | "3" | "4" | "5" | "6"))
            {
                emoji = format!("{emoji}::skin-tone-{tone}");
                rest = after;
            }
            SlashAction::SetStatus {
                emoji,
                text: rest.trim().into(),
            }
        }
        _ => SlashAction::SetStatus {
            emoji: String::new(),
            text: text.into(),
        },
    }
}

/// The arguments with the shrug at the end of the last line.
fn shrug(args: &Doc) -> Doc {
    let mut doc = args.clone();
    if doc.is_empty() {
        doc.blocks.clear();
    }
    let text = |t: &str| Inline::Text {
        text: t.into(),
        style: Default::default(),
    };
    match doc.blocks.last_mut() {
        Some(DocBlock::Paragraph(inlines)) => match inlines.last_mut() {
            Some(Inline::Text { text: t, .. }) => {
                t.truncate(t.trim_end().len());
                t.push(' ');
                t.push_str(SHRUG);
            }
            _ => inlines.push(text(&format!(" {SHRUG}"))),
        },
        _ => doc.blocks.push(DocBlock::Paragraph(vec![text(SHRUG)])),
    }
    doc
}

/// The user ids and the channel id of the pills in `doc`, and whether anything else (words,
/// other pills) is there besides spaces and commas.
fn pills(doc: &Doc) -> (Vec<String>, Option<String>, bool) {
    let (mut users, mut channel, mut stray) = (Vec::new(), None, false);
    for block in &doc.blocks {
        let DocBlock::Paragraph(inlines) = block else {
            stray = true;
            continue;
        };
        for inline in inlines {
            match inline {
                Inline::User(id, _) => users.push(id.clone()),
                Inline::Channel(id, _) => channel = Some(id.clone()),
                Inline::Text { text, .. }
                    if text
                        .trim_matches(|c: char| c.is_whitespace() || c == ',')
                        .is_empty() => {}
                _ => stray = true,
            }
        }
    }
    (users, channel, stray)
}

/// The arguments as plain text: words as typed (no escaping), links as their label, emoji as
/// `:name:`, other pills as Slack writes them.
pub(super) fn plain(doc: &Doc) -> String {
    let lines: Vec<String> = doc
        .blocks
        .iter()
        .map(|b| match b {
            DocBlock::Paragraph(i) | DocBlock::Quote(i) => inlines_text(i),
            DocBlock::List { items, .. } => items
                .iter()
                .map(|i| inlines_text(i))
                .collect::<Vec<_>>()
                .join("\n"),
            DocBlock::Code { text, .. } => text.clone(),
            DocBlock::Other(_) => String::new(),
        })
        .collect();
    lines.join("\n").trim().to_string()
}

fn inlines_text(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|i| match i {
            Inline::Text { text, .. } => text.clone(),
            Inline::Link { url, text, .. } => text.clone().unwrap_or_else(|| url.clone()),
            Inline::Emoji {
                name,
                skin_tone: Some(t),
                ..
            } => format!(":{name}::skin-tone-{t}:"),
            Inline::Emoji { name, .. } => format!(":{name}:"),
            other => Doc {
                blocks: vec![DocBlock::Paragraph(vec![other.clone().unstyled()])],
            }
            .to_mrkdwn(),
        })
        .collect()
}
