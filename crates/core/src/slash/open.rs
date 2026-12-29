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
    /// The archive confirm of channel `name`. This and the next two are answered with
    /// [`crate::Command::SlashAnswer`].
    ConfirmArchive {
        name: String,
    },
    /// The confirm to remove `user` (shown as `person`) from channel `name`.
    ConfirmRemove {
        user: String,
        person: String,
        name: String,
    },
    /// The question before a `/msg` that mentions everyone there.
    ConfirmSend {
        title: String,
        body: String,
    },
    /// The details' rename form.
    EditName,
    /// The details' description form.
    EditDescription,
    /// A command from the New message pane opened this conversation: the pane closes, and what
    /// was typed in it since goes along ([`crate::Command::LeaveNewMessage`]).
    LeavePane(String),
    /// A command from a conversation's own window opened something in the main one, which has to
    /// be seen.
    MainWindow,
}

impl SlashOpen {
    /// Waits for a [`crate::Command::SlashAnswer`].
    pub fn asks(&self) -> bool {
        matches!(
            self,
            SlashOpen::ConfirmArchive { .. }
                | SlashOpen::ConfirmRemove { .. }
                | SlashOpen::ConfirmSend { .. }
        )
    }
}

/// The last open command: the app carries it out once per new `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashOpened {
    pub seq: u64,
    pub open: SlashOpen,
    pub conversation: String,
    pub thread: Option<String>,
    /// The channel of the window it was sent from; `None` for the main one.
    pub window: Option<String>,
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

/// What Send in the New message pane does with a command. There is no conversation there yet,
/// so a command is never posted as it was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneCommand {
    Open(SlashOpen),
    /// Needs no conversation: [`crate::Command::RunPaneSlash`] with the text.
    Run,
    /// A message form: it goes to the people as this.
    Send(Doc),
    /// Why it cannot run; the text stays.
    Refuse(String),
}

/// `None` when `doc` is not a command.
pub fn pane_command(doc: &Doc) -> Option<PaneCommand> {
    let input = parse(doc)?;
    let needs = || PaneCommand::Refuse(format!("{} needs a conversation.", input.disp));
    let Some(row) = table::lookup(&input.command) else {
        return Some(needs());
    };
    let text = super::builtins::line(&input.args_doc);
    Some(match row.run {
        Run::Open(args) => match args(&text) {
            Arg::Open(SlashOpen::Snippet | SlashOpen::Notifications) => needs(),
            Arg::Open(open) => PaneCommand::Open(open),
            Arg::Unusable => PaneCommand::Refuse(errors::usage(&input.disp, row.hint)),
            Arg::Server => needs(),
        },
        Run::Status | Run::Away => PaneCommand::Run,
        Run::Dnd if super::dnd_minutes(&text).is_some() => PaneCommand::Run,
        Run::Msg(true) if input.args_doc.is_empty() => PaneCommand::Open(SlashOpen::Dms),
        Run::Msg(_) if super::write::target(&input.args_doc).is_some() => PaneCommand::Run,
        Run::Msg(_) => PaneCommand::Refuse(errors::usage(&input.disp, row.hint)),
        Run::Shrug => match super::builtins::posted(&input) {
            Some(doc) => PaneCommand::Send(doc),
            None => needs(),
        },
        _ => needs(),
    })
}

/// Whether `doc` is a command that runs also when files wait to be sent: they stay, rather
/// than the command going along as their comment. Every command that opens something, and the
/// ones that write elsewhere or change the channel.
pub fn runs_beside_files(doc: &Doc) -> bool {
    parse(doc)
        .and_then(|input| table::lookup(&input.command))
        .is_some_and(|row| {
            matches!(
                row.run,
                Run::Open(_)
                    | Run::Archive
                    | Run::Remove
                    | Run::Rename
                    | Run::Description
                    | Run::Msg(_)
            )
        })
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
        for no in [
            "/snippet",
            "/notifications",
            "/create workflow",
            "/dm bob",
            "/me waves",
            "/topic x",
            "/archive",
            "/remove @bob",
            "/mute",
            "/poll",
            "/remind me",
        ] {
            assert!(
                matches!(pane_command(&typed(no)), Some(PaneCommand::Refuse(_))),
                "{no}"
            );
        }
        for run in ["/status in a meeting", "/away", "/dnd 1h", "/msg @bob hi"] {
            assert_eq!(pane_command(&typed(run)), Some(PaneCommand::Run), "{run}");
        }
        assert!(matches!(
            pane_command(&typed("/shrug")),
            Some(PaneCommand::Send(_))
        ));
        for other in ["hello", " /browse", "/usr/bin"] {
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
