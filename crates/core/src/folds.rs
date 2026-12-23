//! Which pictures and previews are folded away. One [`Folds`] per workspace: conversation ids
//! and `/collapse` numbers of two workspaces never meet.
//!
//! A conversation is folded as its last `/collapse` or `/expand` said, or without one as the
//! setting says. A picture whose caret was pressed is the other way round.

use crate::FoldAll;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
struct Conversation {
    /// `Some(true)` after `/collapse`, `Some(false)` after `/expand`.
    command: Option<bool>,
    /// The pictures whose caret was pressed.
    toggled: HashSet<String>,
}

/// The folds of one workspace, kept while the app runs.
#[derive(Debug, Default)]
pub struct Folds {
    conversations: HashMap<String, Conversation>,
    /// The `seq` of the last command taken.
    seq: u64,
}

impl Folds {
    /// Whether picture `key` of conversation `channel` is folded away. `show_media` is the
    /// setting.
    pub fn is_folded(&self, channel: &str, key: &str, show_media: bool) -> bool {
        let c = self.conversations.get(channel);
        let all = c.and_then(|c| c.command).unwrap_or(!show_media);
        all != c.is_some_and(|c| c.toggled.contains(key))
    }

    /// The caret of picture `key` was pressed.
    pub fn toggle(&mut self, channel: &str, key: &str) {
        let c = self.conversations.entry(channel.to_string()).or_default();
        if !c.toggled.remove(key) {
            c.toggled.insert(key.to_string());
        }
    }

    /// Takes a `/collapse` or `/expand`: every picture of its conversation follows it. False
    /// when it was taken before.
    pub fn take(&mut self, all: &FoldAll) -> bool {
        if all.seq == self.seq {
            return false;
        }
        self.seq = all.seq;
        let c = self.conversations.entry(all.channel.clone()).or_default();
        c.command = Some(all.folded);
        c.toggled.clear();
        true
    }

    /// The `seq` of the last command taken.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Whether the setting decides `channel`: it had no command.
    pub fn follows_setting(&self, channel: &str) -> bool {
        let c = self.conversations.get(channel);
        c.is_none_or(|c| c.command.is_none())
    }

    /// The setting changed: where it decides, carets pressed before are forgotten.
    pub fn setting_changed(&mut self) {
        for c in self.conversations.values_mut() {
            if c.command.is_none() {
                c.toggled.clear();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(seq: u64, channel: &str, folded: bool) -> FoldAll {
        FoldAll {
            seq,
            channel: channel.into(),
            folded,
        }
    }

    #[test]
    fn every_setting_command_and_caret() {
        for show in [true, false] {
            for command in [None, Some(true), Some(false)] {
                for toggled in [false, true] {
                    let mut f = Folds::default();
                    if let Some(folded) = command {
                        assert!(f.take(&all(1, "C1", folded)));
                    }
                    if toggled {
                        f.toggle("C1", "a");
                    }
                    let base = command.unwrap_or(!show);
                    let case = format!("{show} {command:?} {toggled}");
                    assert_eq!(f.is_folded("C1", "a", show), base != toggled, "{case}");
                    assert_eq!(f.is_folded("C1", "b", show), base, "{case}: another");
                    assert_eq!(f.follows_setting("C1"), command.is_none(), "{case}");
                    // A second press takes the first back.
                    f.toggle("C1", "a");
                    f.toggle("C1", "a");
                    assert_eq!(f.is_folded("C1", "a", show), base != toggled, "{case}");
                }
            }
        }
    }

    #[test]
    fn a_command_is_taken_once_and_takes_the_carets_with_it() {
        let mut f = Folds::default();
        f.toggle("C1", "a");
        assert!(f.take(&all(1, "C1", true)));
        assert!(f.is_folded("C1", "a", true));
        f.toggle("C1", "a");
        assert!(!f.take(&all(1, "C1", true)), "the same one again");
        assert!(!f.is_folded("C1", "a", true), "the caret stays");
        assert!(f.take(&all(2, "C1", true)));
        assert!(f.is_folded("C1", "a", true));
        assert_eq!(f.seq(), 2);
    }

    #[test]
    fn a_new_setting_clears_carets_only_where_no_command_was_given() {
        let mut f = Folds::default();
        f.take(&all(1, "CUT", true));
        f.take(&all(2, "OPEN", false));
        for c in ["CUT", "OPEN", "PLAIN"] {
            f.toggle(c, "a");
        }
        f.setting_changed();
        for show in [true, false] {
            assert!(!f.is_folded("CUT", "a", show), "its caret stays");
            assert!(f.is_folded("OPEN", "a", show), "its caret stays");
            assert_eq!(f.is_folded("PLAIN", "a", show), !show);
        }
    }

    #[test]
    fn two_workspaces_share_nothing() {
        let (mut one, mut two) = (Folds::default(), Folds::default());
        // The same conversation id and the same command number.
        assert!(one.take(&all(1, "C1", true)));
        assert!(two.is_folded("C1", "a", false) && !two.is_folded("C1", "a", true));
        assert!(two.take(&all(1, "C1", false)), "not taken by the other");
        assert!(one.is_folded("C1", "a", true));
        assert!(!two.is_folded("C1", "a", false));
        one.toggle("C1", "a");
        assert!(!two.is_folded("C1", "a", true));
    }
}
