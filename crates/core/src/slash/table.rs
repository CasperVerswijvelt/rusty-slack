//! The commands this client knows, one row each. A name not listed here goes to Slack.

use super::open::{self, Arg, SlashOpen};

/// What a row does; `builtins` plans it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Run {
    Me,
    Shrug,
    Status,
    /// `/collapse` (true) and `/expand`.
    Fold(bool),
    Gif,
    Away,
    Dnd,
    Mute,
    Leave,
    Invite,
    Topic,
    Archive,
    Remove,
    Rename,
    Description,
    /// `/msg`, and `/dm` (true), which without arguments opens the DMs.
    Msg(bool),
    /// Slack runs it; the row only describes it.
    Server,
    /// Opens something in the app, from the arguments as one line.
    Open(fn(&str) -> Arg),
}

pub(crate) struct Row {
    /// Without the slash, lowercase.
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub hint: &'static str,
    pub description: &'static str,
    pub(super) run: Run,
}

const fn row(name: &'static str, hint: &'static str, description: &'static str, run: Run) -> Row {
    Row {
        name,
        aliases: &[],
        hint,
        description,
        run,
    }
}

/// A command that opens `$open` and takes nothing.
macro_rules! just {
    ($open:ident) => {
        Run::Open(|args| open::alone(args, SlashOpen::$open))
    };
}

pub(crate) const TABLE: &[Row] = &[
    row("archive", "", "Archive this channel", Run::Archive),
    row("away", "", "Toggle your away status", Run::Away),
    row(
        "browse",
        "[channels] or [files]",
        "Browse channels or files",
        Run::Open(open::browse),
    ),
    row(
        "collapse",
        "",
        "Collapse the images in this channel",
        Run::Fold(true),
    ),
    row(
        "create",
        "[channel]",
        "Create a channel",
        Run::Open(open::create),
    ),
    row("darkmode", "", "Turn dark mode on or off", just!(Theme)),
    row(
        "description",
        "[text]",
        "Edit the channel description",
        Run::Description,
    ),
    row(
        "dm",
        "[@someone] [message]",
        "Send a direct message, or view them",
        Run::Msg(true),
    ),
    row(
        "dnd",
        "[some time]",
        "Pause notifications for a while",
        Run::Dnd,
    ),
    row(
        "downloads",
        "",
        "Open your downloads folder",
        just!(Downloads),
    ),
    row("drafts", "", "View your draft messages", just!(Drafts)),
    row(
        "expand",
        "",
        "Expand the images in this channel",
        Run::Fold(false),
    ),
    row(
        "feedback",
        "",
        "Report a problem or an idea",
        just!(Feedback),
    ),
    row("gif", "[search]", "Attach a GIF", Run::Gif),
    row(
        "invite",
        "@user",
        "Invite people to this channel",
        Run::Invite,
    ),
    row("leave", "", "Leave this channel", Run::Leave),
    row("me", "[your message]", "Display action text", Run::Me),
    row("mentions", "", "View your mentions", just!(Mentions)),
    row(
        "msg",
        "[@someone or #channel] [message]",
        "Send a message",
        Run::Msg(false),
    ),
    row("mute", "", "Mute this channel", Run::Mute),
    row(
        "notifications",
        "",
        "Manage notifications for this conversation",
        just!(Notifications),
    ),
    row("people", "", "Browse people and user groups", just!(People)),
    row(
        "remind",
        "[@someone or #channel] [what] [when]",
        "Set a reminder",
        Run::Server,
    ),
    Row {
        name: "remove",
        aliases: &["kick"],
        hint: "@someone",
        description: "Remove someone from this channel",
        run: Run::Remove,
    },
    row("rename", "[new name]", "Rename this channel", Run::Rename),
    row("saved", "", "View your saved items", just!(Saved)),
    row(
        "search",
        "[search terms]",
        "Search messages and files",
        Run::Open(open::search),
    ),
    row("send", "", "Write a new message", just!(NewMessage)),
    row("shortcuts", "", "View keyboard shortcuts", just!(Shortcuts)),
    row(
        "shrug",
        "[your message]",
        "Append \u{af}\\_(\u{30c4})_/\u{af} to your message",
        Run::Shrug,
    ),
    row(
        "snippet",
        "",
        "Create a text or code snippet",
        just!(Snippet),
    ),
    row(
        "status",
        "[clear] or [:emoji:] [text]",
        "Set or clear your status",
        Run::Status,
    ),
    row("topic", "[text]", "Set the channel topic", Run::Topic),
];

/// The row called `word` (lowercase, no slash) by its name or an alias.
pub(crate) fn lookup(word: &str) -> Option<&'static Row> {
    TABLE
        .iter()
        .find(|c| c.name == word || c.aliases.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autocomplete::{AcCommand, CommandSource, all_commands};

    #[test]
    fn every_name_and_alias_finds_its_own_row() {
        let mut words = std::collections::HashSet::new();
        for c in TABLE {
            for word in std::iter::once(&c.name).chain(c.aliases) {
                assert!(words.insert(*word), "{word} is in two rows");
                assert_eq!(lookup(word).map(|c| c.name), Some(c.name));
                assert_eq!(*word, word.to_lowercase());
            }
            assert!(!c.description.is_empty(), "{}", c.name);
        }
    }

    #[test]
    fn suggestions_list_each_once_ours_first() {
        /// A workspace with commands of its own under two of our names.
        struct Theirs;
        impl CommandSource for Theirs {
            fn loaded(&self) -> Vec<AcCommand> {
                ["Search", "dm", "poll"]
                    .into_iter()
                    .map(|name| AcCommand {
                        name: name.into(),
                        app: Some("Theirs".into()),
                        ..Default::default()
                    })
                    .collect()
            }
        }
        let all = all_commands(&Theirs, true);
        assert_eq!(all.len(), TABLE.len() + 1);
        for c in TABLE {
            let found: Vec<_> = all
                .iter()
                .filter(|a| a.name.eq_ignore_ascii_case(c.name))
                .collect();
            assert_eq!(found.len(), 1, "{}", c.name);
            assert_eq!(found[0].description, c.description);
            assert!(found[0].app.is_none());
        }
        // Switched off: not offered.
        assert!(all_commands(&Theirs, false).iter().all(|c| c.name != "gif"));
    }
}
