//! The team's custom emoji (`emoji.list`) and how a name resolves through aliases.

use crate::emoji_alias;
use crate::media::MediaKey;
use crate::mrkdwn::{EmojiRef, emoji_ref_with};
use std::collections::HashMap;

/// Alias hops followed before a name counts as unresolvable (cycles end here).
const MAX_ALIAS_HOPS: usize = 5;

/// What a custom emoji name stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomTarget {
    /// A custom image.
    Image(MediaKey),
    /// An alias of a standard emoji, by its name.
    Standard(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Url(String),
    Alias(String),
}

/// Custom emoji by name, without colons.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomEmoji {
    entries: HashMap<String, Entry>,
}

impl CustomEmoji {
    /// From `(name, value)` pairs, the value an image URL or `alias:<name>` as `emoji.list`
    /// gives it.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (String, String)>) -> Self {
        let entries = pairs
            .into_iter()
            .map(|(name, value)| {
                let entry = match value.strip_prefix("alias:") {
                    Some(target) => Entry::Alias(target.to_string()),
                    None => Entry::Url(value),
                };
                (name, entry)
            })
            .collect();
        Self { entries }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// What custom emoji `name` shows: its image, or the standard emoji an alias chain ends
    /// in. `None` when it is not custom or the chain ends nowhere known (or runs past
    /// [`MAX_ALIAS_HOPS`], which also stops cycles).
    pub fn resolve(&self, name: &str) -> Option<CustomTarget> {
        let mut cur = name;
        for _ in 0..=MAX_ALIAS_HOPS {
            match self.entries.get(cur) {
                Some(Entry::Url(url)) => return Some(CustomTarget::Image(MediaKey(url.clone()))),
                Some(Entry::Alias(next)) => cur = next,
                None => {
                    let standard = cur != name
                        && (emojis::get_by_shortcode(cur).is_some()
                            || emojis::get_by_shortcode(emoji_alias::canonical(cur)).is_some());
                    return standard.then(|| CustomTarget::Standard(cur.to_string()));
                }
            }
        }
        None
    }

    /// Resolvable names containing `query` (lower case): those starting with it first, then
    /// alphabetical.
    pub(crate) fn search(&self, query: &str) -> Vec<EmojiRef> {
        let mut names: Vec<&String> = self
            .entries
            .keys()
            .filter(|n| n.to_lowercase().contains(query))
            .collect();
        names.sort_by_key(|n| (!n.to_lowercase().starts_with(query), n.to_lowercase()));
        names
            .into_iter()
            .filter_map(|n| {
                let target = self.resolve(n)?;
                Some(emoji_ref_with(n, |_| Some(target)))
            })
            .collect()
    }
}
