//! The commands that only open something in the app. None of them is ever sent to Slack.

use super::table::{self, Run};
use super::{errors, parse};
use crate::mrkdwn::NameLookup;
use crate::richtext::{Doc, DocBlock, Inline};

/// Where `/feedback` goes: our issues, not Slack.
pub const FEEDBACK_URL: &str = "https://github.com/CasperVerswijvelt/rusty-slack/issues";

/// What a command asks the app to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashOpen {
    /// The channel browser.
    Channels,
    /// The Files view.
    Files,
    People,
    /// The snippet dialog of the box the command ran in.
    Snippet,
    CreateChannel,
    /// The conversation's notification menu.
    Notifications,
    /// Search for these terms; the empty search menu without any.
    Search(String),
    NewMessage,
    /// The Direct messages view.
    Dms,
    /// Light to dark and back.
    Theme,
    Downloads,
    Drafts,
    Mentions,
    Saved,
    Shortcuts,
    /// [`FEEDBACK_URL`].
    Feedback,
}

/// The last open command: the app carries it out once per new `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashOpened {
    pub seq: u64,
    pub open: SlashOpen,
    pub conversation: String,
    pub thread: Option<String>,
}

/// What a row's arguments come to.
pub(super) enum Arg {
    Open(SlashOpen),
    /// Not something the command takes.
    Unusable,
    /// A form Slack handles.
    Server,
}

pub(super) fn alone(args: &str, open: SlashOpen) -> Arg {
    match args {
        "" => Arg::Open(open),
        _ => Arg::Unusable,
    }
}

pub(super) fn browse(args: &str) -> Arg {
    match args.to_lowercase().as_str() {
        "" | "channels" => Arg::Open(SlashOpen::Channels),
        "files" => Arg::Open(SlashOpen::Files),
        _ => Arg::Unusable,
    }
}

pub(super) fn create(args: &str) -> Arg {
    match args.to_lowercase().as_str() {
        "" | "channel" => Arg::Open(SlashOpen::CreateChannel),
        "workflow" => Arg::Server,
        _ => Arg::Unusable,
    }
}

pub(super) fn search(args: &str) -> Arg {
    Arg::Open(SlashOpen::Search(args.into()))
}

/// The terms of `/search` as the search field takes them: a picked person or channel by name.
pub(crate) fn search_terms(args: &Doc, names: &impl NameLookup) -> String {
    let named = |mark: char, name: String| match name.contains(char::is_whitespace) {
        true => format!("{mark}\"{name}\""),
        false => format!("{mark}{name}"),
    };
    let mut doc = args.clone();
    for block in &mut doc.blocks {
        let DocBlock::Paragraph(inlines) = block else {
            continue;
        };
        for inline in inlines {
            let (text, style) = match inline {
                Inline::User(id, style) => (names.user(id).map(|n| named('@', n)), *style),
                Inline::Channel(id, style) => (names.channel(id).map(|n| named('#', n)), *style),
                _ => continue,
            };
            if let Some(text) = text {
                *inline = Inline::Text { text, style };
            }
        }
    }
    super::builtins::line(&doc)
}

/// What Send in the New message pane does with a command that opens something. There is no
/// conversation there yet, so it is never text to post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneCommand {
    Open(SlashOpen),
    /// Why it cannot run; the text stays.
    Refuse(String),
}

/// `None` when `doc` is not a command that opens something.
pub fn pane_command(doc: &Doc) -> Option<PaneCommand> {
    let input = parse(doc)?;
    let row = table::lookup(&input.command)?;
    let Run::Open(args) = row.run else {
        return None;
    };
    Some(match args(&super::builtins::line(&input.args_doc)) {
        Arg::Open(SlashOpen::Snippet | SlashOpen::Notifications) => {
            PaneCommand::Refuse(format!("{} needs a conversation.", input.disp))
        }
        Arg::Open(open) => PaneCommand::Open(open),
        Arg::Unusable => PaneCommand::Refuse(errors::usage(&input.disp, row.hint)),
        Arg::Server => PaneCommand::Refuse(format!("{} needs a conversation.", input.disp)),
    })
}

/// Whether `doc` is a command that opens something: it runs also when files wait to be sent,
/// rather than going along as their comment.
pub fn is_open_command(doc: &Doc) -> bool {
    pane_command(doc).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> Doc {
        Doc {
            blocks: vec![DocBlock::Paragraph(vec![Inline::Text {
                text: s.into(),
                style: Default::default(),
            }])],
        }
    }

    #[test]
    fn the_new_message_pane_opens_or_refuses_and_leaves_the_rest_alone() {
        assert_eq!(
            pane_command(&typed("/Browse  files")),
            Some(PaneCommand::Open(SlashOpen::Files))
        );
        for no in ["/snippet", "/notifications", "/create workflow", "/dm bob"] {
            assert!(
                matches!(pane_command(&typed(no)), Some(PaneCommand::Refuse(_))),
                "{no}"
            );
        }
        for other in ["/shrug", "/poll", "/remind me", "hello", " /browse"] {
            assert_eq!(pane_command(&typed(other)), None, "{other}");
        }
    }

    #[test]
    fn the_two_appearances_swap() {
        use crate::Appearance as A;
        assert_eq!(A::System.toggled(false), A::Dark);
        assert_eq!(A::System.toggled(true), A::Light);
        assert_eq!(A::Light.toggled(true), A::Dark);
        assert_eq!(A::Dark.toggled(false), A::Light);
    }
}
