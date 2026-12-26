//! The commands this client runs itself with documented calls (decision D6).

use super::open::{Arg, SlashOpen};
use super::table::{self, Run};
use super::{DndArg, PlanCtx, PresenceChange, SlashAction, SlashInput, dnd_minutes, errors};
use crate::richtext::{Doc, DocBlock, Inline};

/// The shrug Slack appends.
const SHRUG: &str = "\u{af}\\_(\u{30c4})_/\u{af}";

/// The action for a command of the table, or `None` when it is not one or Slack runs this form
/// of it (`/remind`, a `/dnd` its server reads).
pub(super) fn plan(input: &SlashInput, ctx: &PlanCtx) -> Option<SlashAction> {
    let row = table::lookup(&input.command)?;
    let args = &input.args_doc;
    let text = plain(args);
    let usage = || SlashAction::Error(errors::usage(&input.disp, row.hint));
    Some(match row.run {
        Run::Shrug => SlashAction::PostDoc(shrug(args)),
        Run::Me if text.is_empty() => usage(),
        Run::Me => SlashAction::Me(text),
        Run::Status => status(&text),
        Run::Fold(folded) => SlashAction::FoldAll(folded),
        Run::Gif if ctx.runs_gif => SlashAction::OpenGifs(text),
        Run::Gif | Run::Server => return None,
        Run::Away => SlashAction::Presence(if ctx.self_away {
            PresenceChange::Auto
        } else {
            PresenceChange::Away
        }),
        Run::Dnd => match dnd_minutes(&text)? {
            DndArg::Minutes(n) => SlashAction::DndSnooze(n),
            DndArg::Off => SlashAction::DndOff,
        },
        Run::Mute => {
            let channel = pills(args).1.unwrap_or_else(|| ctx.conversation.into());
            let muted = !ctx.muted.contains(&channel);
            SlashAction::Mute { channel, muted }
        }
        Run::Leave => SlashAction::Leave(ctx.conversation.into()),
        Run::Invite => {
            let (users, channel, stray) = pills(args);
            if users.is_empty() || stray {
                return Some(usage());
            }
            SlashAction::Invite {
                channel: channel.unwrap_or_else(|| ctx.conversation.into()),
                users,
            }
        }
        Run::Topic if text.is_empty() => usage(),
        Run::Topic => SlashAction::Topic {
            channel: ctx.conversation.into(),
            text,
        },
        Run::Archive if text.is_empty() => SlashAction::Archive(ctx.conversation.into()),
        Run::Archive => usage(),
        Run::Remove if args.is_empty() => usage(),
        Run::Remove => SlashAction::Remove {
            channel: ctx.conversation.into(),
            who: args.clone(),
        },
        Run::Rename => SlashAction::Rename {
            channel: ctx.conversation.into(),
            name: line(args),
        },
        Run::Description => SlashAction::Description {
            channel: ctx.conversation.into(),
            text,
        },
        Run::Msg(true) if args.is_empty() => SlashAction::Open(SlashOpen::Dms),
        Run::Msg(_) => match super::write::target(args) {
            Some((to, message)) => SlashAction::Msg { to, message },
            None => usage(),
        },
        Run::Open(open) => match open(&line(args)) {
            Arg::Open(open) => SlashAction::Open(open),
            Arg::Unusable => usage(),
            Arg::Server => return None,
        },
    })
}

/// The arguments on one line, single spaces between words.
pub(super) fn line(doc: &Doc) -> String {
    plain(doc).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The message a command posts as an ordinary one.
pub(super) fn posted(input: &SlashInput) -> Option<Doc> {
    (input.command == "shrug").then(|| shrug(&input.args_doc))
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
