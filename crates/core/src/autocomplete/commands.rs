//! `/` rows: the built-in commands and the loaded command list.

use super::{AcData, AcIcon, AcKind, AcRow, Entry, Insertion, score};

/// A slash command the list can offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcCommand {
    /// Without the slash.
    pub name: String,
    pub description: String,
    pub usage: String,
    /// The app that owns it; `None` for the built-ins.
    pub app: Option<String>,
}

/// Where the loaded command list comes from (the slash commands task fills it).
pub trait CommandSource {
    fn loaded(&self) -> Vec<AcCommand>;
}

/// No commands loaded.
pub struct NoCommands;

impl CommandSource for NoCommands {
    fn loaded(&self) -> Vec<AcCommand> {
        Vec::new()
    }
}

/// The commands this client runs itself (decision D6).
pub fn builtin_commands() -> Vec<AcCommand> {
    let c = |name: &str, usage: &str, description: &str| AcCommand {
        name: name.into(),
        description: description.into(),
        usage: usage.into(),
        app: None,
    };
    vec![
        c("away", "", "Toggle your away status"),
        c("collapse", "", "Collapse the images in this channel"),
        c("dnd", "[some time]", "Pause notifications for a while"),
        c("expand", "", "Expand the images in this channel"),
        c("gif", "[search]", "Attach a GIF"),
        c("invite", "@user", "Invite people to this channel"),
        c("leave", "", "Leave this channel"),
        c("me", "[your message]", "Display action text"),
        c("mute", "", "Mute this channel"),
        c(
            "remind",
            "[@someone or #channel] [what] [when]",
            "Set a reminder",
        ),
        c(
            "shrug",
            "[your message]",
            "Append \u{af}\\_(\u{30c4})_/\u{af} to your message",
        ),
        c(
            "status",
            "[clear] or [:emoji:] [text]",
            "Set or clear your status",
        ),
        c("topic", "[text]", "Set the channel topic"),
    ]
}

/// The built-ins (`/gif` only when `runs_gif`), then `source`'s commands that do not share a
/// built-in's name.
pub fn all_commands(source: &impl CommandSource, runs_gif: bool) -> Vec<AcCommand> {
    let mut all = builtin_commands();
    all.retain(|c| runs_gif || c.name != "gif");
    for c in source.loaded() {
        if !all.iter().any(|b| b.name.eq_ignore_ascii_case(&c.name)) {
            all.push(c);
        }
    }
    all
}

/// Commands whose name matches, by match, then name.
pub(super) fn entries(query: &str, data: &AcData) -> Vec<Entry> {
    let q = query.to_lowercase();
    let mut found: Vec<(u8, String, &AcCommand)> = data
        .commands
        .iter()
        .filter_map(|c| Some((score(&q, &[&c.name], false)?, c.name.to_lowercase(), c)))
        .collect();
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    found
        .into_iter()
        .map(|(_, _, c)| {
            let mut row = AcRow::new(
                format!("command:{}", c.name),
                AcKind::Command,
                format!("/{}", c.name),
                AcIcon::Command,
            );
            row.secondary = Some(c.description.clone()).filter(|d| !d.is_empty());
            row.hint = Some(c.usage.clone()).filter(|u| !u.is_empty());
            row.context = c.app.clone();
            Entry {
                row,
                insertion: Insertion::Text(format!("/{} ", c.name)),
            }
        })
        .collect()
}
