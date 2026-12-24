//! The team's custom emoji (`emoji.list`) and how a name resolves through aliases.

use crate::emoji_names::standard;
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
    /// Names lower case, with the original, alphabetical; for search.
    lower: Vec<(String, String)>,
}

impl CustomEmoji {
    /// From `(name, value)` pairs, the value an image URL or `alias:<name>` as `emoji.list`
    /// gives it.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (String, String)>) -> Self {
        let entries: HashMap<String, Entry> = pairs
            .into_iter()
            .map(|(name, value)| {
                let entry = match value.strip_prefix("alias:") {
                    Some(target) => Entry::Alias(target.to_string()),
                    None => Entry::Url(value),
                };
                (name, entry)
            })
            .collect();
        let mut lower: Vec<(String, String)> = entries
            .keys()
            .map(|n| (n.to_lowercase(), n.clone()))
            .collect();
        lower.sort();
        Self { entries, lower }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `name` is a custom emoji, resolvable or not.
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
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
                    let is_standard = cur != name && standard(cur).is_some();
                    return is_standard.then(|| CustomTarget::Standard(cur.to_string()));
                }
            }
        }
        None
    }

    /// Resolvable names containing `query` (lower case), alphabetical.
    pub(crate) fn search(&self, query: &str) -> Vec<(&str, EmojiRef)> {
        self.lower
            .iter()
            .filter(|(low, _)| low.contains(query))
            .filter_map(|(low, n)| {
                let target = self.resolve(n)?;
                Some((low.as_str(), emoji_ref_with(n, |_| Some(target))))
            })
            .collect()
    }
    /// The emoji a bare `name` draws, custom or standard; `None` for "" and an unknown one.
    pub fn named(&self, name: &str) -> Option<EmojiRef> {
        let e = emoji_ref_with(name, |base| self.resolve(base));
        (e.unicode.is_some() || e.custom.is_some()).then_some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_knows_standard_custom_and_alias_only() {
        let c = CustomEmoji::from_pairs([
            ("dance".into(), "https://example.test/dance.gif".into()),
            ("read".into(), "alias:books".into()),
            ("dead".into(), "alias:nothing".into()),
        ]);
        assert!(c.named("books").unwrap().unicode.is_some());
        assert!(c.named("wave::skin-tone-3").unwrap().unicode.is_some());
        assert!(c.named("dance").unwrap().custom.is_some());
        assert!(c.named("read").unwrap().unicode.is_some());
        for unknown in ["", "no-such-emoji", "dead"] {
            assert_eq!(c.named(unknown), None, "{unknown}");
        }
    }
}
