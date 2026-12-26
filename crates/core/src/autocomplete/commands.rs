//! `/` rows: the built-in commands and the loaded command list.

use super::{AcData, AcIcon, AcKind, AcRow, Entry, Insertion, score};
use crate::slash::TABLE;

/// A slash command the list can offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcCommand {
    /// Without the slash.
    pub name: String,
    /// Typing one finds the command too.
    pub aliases: Vec<String>,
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

/// The commands of this client's own table.
pub fn builtin_commands() -> Vec<AcCommand> {
    TABLE
        .iter()
        .map(|c| AcCommand {
            name: c.name.into(),
            aliases: c.aliases.iter().map(|a| (*a).into()).collect(),
            description: c.description.into(),
            usage: c.hint.into(),
            app: None,
        })
        .collect()
}

/// The built-ins (`/gif` only when `runs_gif`), then `source`'s commands that do not share a
/// built-in's name.
pub fn all_commands(source: &impl CommandSource, runs_gif: bool) -> Vec<AcCommand> {
    let mut all = builtin_commands();
    all.retain(|c| runs_gif || c.name != "gif");
    for c in source.loaded() {
        let ours = |n: &String| n.eq_ignore_ascii_case(&c.name);
        if !all
            .iter()
            .any(|b| ours(&b.name) || b.aliases.iter().any(ours))
        {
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
        .filter_map(|c| {
            let names: Vec<&str> = std::iter::once(&c.name)
                .chain(&c.aliases)
                .map(String::as_str)
                .collect();
            Some((score(&q, &names, false)?, c.name.to_lowercase(), c))
        })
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
