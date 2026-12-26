//! Naming, describing and moving a file that waits in a composer: the rules the app's dialog
//! and tiles share with `sync/file_edit.rs`.

use crate::arrange::{Side, moved, stepped};
use crate::uploads::PendingStrip;
use crate::{Command, FilesCommand};

/// Most characters in a picture's description: Slack refuses more.
pub const DESCRIPTION_MAX: usize = 1000;

/// How many more characters a description may have, below 0 when it is too long. Blanks around
/// it do not count.
pub fn description_left(text: &str) -> i64 {
    DESCRIPTION_MAX as i64 - text.trim().chars().count() as i64
}

/// Why a description cannot be saved.
pub fn description_problem(text: &str) -> Option<&'static str> {
    (description_left(text) < 0).then_some("A description can have up to 1000 characters")
}

/// The description typed; `None` for a blank one.
pub(crate) fn description_of(typed: &str) -> Option<String> {
    Some(typed.trim()).filter(|t| !t.is_empty()).map(Into::into)
}

/// The name `typed` for file `name`: `name` when blank, and with its extension when that was
/// left out.
pub(crate) fn title_of(name: &str, typed: &str) -> String {
    let typed = typed.trim();
    let ext = name
        .rsplit_once('.')
        .filter(|(stem, ext)| {
            !stem.is_empty() && !ext.is_empty() && ext.chars().all(|c| c.is_ascii_alphanumeric())
        })
        .map(|(_, ext)| ext);
    let Some(ext) = ext else {
        return if typed.is_empty() { name } else { typed }.into();
    };
    let kept = typed
        .rsplit_once('.')
        .filter(|(_, e)| e.eq_ignore_ascii_case(ext));
    match kept {
        // Only the extension is left.
        Some((stem, _)) if stem.trim().is_empty() => name.into(),
        Some(_) => typed.into(),
        None => match typed.trim_end_matches(['.', ' ']) {
            "" => name.into(),
            stem => format!("{stem}.{ext}"),
        },
    }
}

/// A move of a pending file.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingMove {
    pub command: Command,
    /// "plan.pdf, 2 of 4": where it lands, for a screen reader.
    pub says: String,
}

impl PendingStrip {
    /// File `local_id` one place `earlier` or later; `None` at the end, or when it cannot move.
    pub fn step(&self, local_id: u64, earlier: bool) -> Option<PendingMove> {
        let (anchor, side) = stepped(&self.ids(), &local_id, earlier)?;
        self.move_beside(local_id, anchor, side)
    }

    /// File `local_id` dropped at `side` of file `anchor`; `None` when that changes nothing, or
    /// it cannot move.
    pub fn move_beside(&self, local_id: u64, anchor: u64, side: Side) -> Option<PendingMove> {
        let file = self.files.iter().find(|f| f.local_id == local_id)?;
        let ids = self.ids();
        let order = moved(&ids, &local_id, &anchor, side);
        if !file.can_move || order == ids {
            return None;
        }
        let at = order.iter().position(|id| *id == local_id)? + 1;
        Some(PendingMove {
            command: Command::Files(FilesCommand::MovePending {
                local_id,
                anchor,
                side,
            }),
            says: format!("{}, {at} of {}", file.title, order.len()),
        })
    }

    fn ids(&self) -> Vec<u64> {
        self.files.iter().map(|f| f.local_id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_its_extension_and_is_never_blank() {
        for (name, typed, want) in [
            ("plan.pdf", " Floor plan ", "Floor plan.pdf"),
            ("plan.pdf", "Floor plan.PDF", "Floor plan.PDF"),
            ("plan.pdf", "v1.2", "v1.2.pdf"),
            ("plan.pdf", "plan.", "plan.pdf"),
            ("plan.pdf", "  ", "plan.pdf"),
            ("plan.pdf", ".pdf", "plan.pdf"),
            ("Photo.JPG", "Beach", "Beach.JPG"),
            ("Makefile", "Build rules", "Build rules"),
            ("Makefile", "", "Makefile"),
            (".env", "settings", "settings"),
            ("v1. last draft", "Draft", "Draft"),
        ] {
            assert_eq!(title_of(name, typed), want, "{name:?} as {typed:?}");
        }
    }

    #[test]
    fn a_description_counts_characters() {
        // 2 and 4 bytes each.
        for c in ["é", "🌊"] {
            let full = c.repeat(DESCRIPTION_MAX);
            assert_eq!(description_left(&full), 0);
            assert_eq!(description_problem(&format!(" {full}\n")), None);
            assert_eq!(description_left(&format!("{full}{c}")), -1);
            assert!(description_problem(&format!("{full}{c}")).is_some());
        }
    }
}
