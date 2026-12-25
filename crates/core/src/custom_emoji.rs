//! The team's custom emoji (`emoji.list`) and how a name resolves through aliases.

use crate::emoji_names::standard;
use crate::media::MediaKey;
use crate::mrkdwn::{EmojiRef, emoji_ref_with};
use std::collections::{HashMap, HashSet};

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

    /// The set as [`CustomEmoji::from_pairs`] takes it.
    pub(crate) fn pairs(&self) -> Vec<(String, String)> {
        let value = |e: &Entry| match e {
            Entry::Url(url) => url.clone(),
            Entry::Alias(target) => format!("alias:{target}"),
        };
        self.entries
            .iter()
            .map(|(name, e)| (name.clone(), value(e)))
            .collect()
    }

    /// With `name` standing for `value`.
    pub(crate) fn with(&self, name: &str, value: String) -> Self {
        let others = self.pairs().into_iter().filter(|(n, _)| n != name);
        Self::from_pairs(others.chain([(name.to_string(), value)]))
    }

    /// Without `names`, and without every alias that pointed at one of them, however far.
    pub(crate) fn without(&self, names: &[String]) -> Self {
        let mut gone: HashSet<&str> = names.iter().map(String::as_str).collect();
        loop {
            let before = gone.len();
            for (name, e) in &self.entries {
                if matches!(e, Entry::Alias(target) if gone.contains(target.as_str())) {
                    gone.insert(name);
                }
            }
            if gone.len() == before {
                break;
            }
        }
        let kept = self.pairs().into_iter();
        Self::from_pairs(kept.filter(|(n, _)| !gone.contains(n.as_str())))
    }

    /// `old` under the name `new`, with `value` when given, and the aliases of `old` following.
    /// `None` when neither `value` nor `old` says what it stands for.
    pub(crate) fn renamed(&self, old: &str, new: &str, value: Option<String>) -> Option<Self> {
        let pairs = self.pairs();
        let kept = pairs.iter().find(|(n, _)| n == old).map(|(_, v)| v.clone());
        let value = value.or(kept)?;
        let (from, to) = (format!("alias:{old}"), format!("alias:{new}"));
        let others = pairs
            .into_iter()
            .filter(|(n, _)| n != old && n != new)
            .map(|(n, v)| (n, if v == from { to.clone() } else { v }));
        Some(Self::from_pairs(others.chain([(new.to_string(), value)])))
    }

    /// The emoji a new alias of `typed` should name: the end of its alias chain, so an alias of
    /// an alias resolves as far as its target. `None` when there is no such emoji.
    pub(crate) fn alias_target(&self, typed: &str) -> Option<String> {
        let mut cur = crate::emoji_add::bare_name(typed);
        self.resolve(cur)
            .or_else(|| standard(cur).map(|_| CustomTarget::Standard(cur.into())))?;
        // A standard name can also be a custom alias cycle: the same hop limit.
        for _ in 0..=MAX_ALIAS_HOPS {
            match self.entries.get(cur) {
                Some(Entry::Alias(next)) => cur = next,
                _ => return Some(cur.to_string()),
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

    #[test]
    fn an_alias_cycle_is_no_target() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let c = CustomEmoji::from_pairs([("smile".into(), "alias:smile".into())]);
            tx.send(c.alias_target("smile"))
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(20));
        assert_eq!(got, Ok(None));
    }
}
