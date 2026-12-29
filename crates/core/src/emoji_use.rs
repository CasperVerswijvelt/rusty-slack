//! "Frequently used" emoji: what you used here, ranked together with Slack's own list. The
//! picker, the one-click reactions and the autocomplete all use this ranking.

use crate::custom_emoji::{CustomEmoji, CustomTarget};
use crate::emoji_names::{names_of, send_name, standard};
use crate::mrkdwn::{EmojiRef, NameLookup, Span, emoji_ref_with, parse_mrkdwn};
use crate::quick_reactions::base;
use slack_store::EmojiUseRecord;
use std::sync::Arc;

/// The names counted at most.
const KEEP: usize = 100;
/// What the top of Slack's list weighs, in uses here; each place below weighs one less, to 1.
const SLACK_WEIGHT: usize = 30;
/// Rows of the picker's "Frequently used" at most.
const FREQUENT_ROWS: usize = 3;
/// What shows before any history; the first three are Slack's one-click defaults.
pub(crate) const STARTING: [&str; 9] = [
    "slightly_smiling_face",
    "heart",
    "+1",
    "joy",
    "tada",
    "eyes",
    "pray",
    "raised_hands",
    "white_check_mark",
];

/// Counts one use of each of `names`, at time `now`. Past [`KEEP`] names the least used go,
/// the oldest first; the ones counted now stay.
pub(crate) fn count(used: &mut Vec<EmojiUseRecord>, names: &[String], now: i64) {
    for name in names {
        match used.iter_mut().find(|u| u.name == *name) {
            Some(u) => {
                u.count = u.count.saturating_add(1);
                u.used_at = now;
            }
            None => used.push(EmojiUseRecord {
                name: name.clone(),
                count: 1,
                used_at: now,
            }),
        }
    }
    while used.len() > KEEP {
        let gone = (used.iter().enumerate())
            .filter(|(_, u)| !names.contains(&u.name))
            .min_by_key(|(_, u)| (u.count, u.used_at))
            .map(|(i, _)| i);
        let Some(gone) = gone else { break };
        used.remove(gone);
    }
}

/// The name an emoji is counted under: without its skin tone, a standard one's main name.
pub(crate) fn counted_name(name: &str, custom: &CustomEmoji) -> String {
    send_name(base(name), custom)
}

/// The ranking, kept so a publish does not sort again ([`crate::model::Model::rank_emoji`]).
pub(crate) struct Ranking {
    /// Follows every counted use: the picker and the autocomplete.
    pub names: Arc<Vec<String>>,
    pub refs: Arc<[EmojiRef]>,
    /// The order the one-click buttons keep until the next load or sync, so that a button does
    /// not move under the pointer.
    held: Vec<String>,
    /// `held` without the names that are no emoji (any more).
    pub buttons: Vec<String>,
}

impl Default for Ranking {
    fn default() -> Ranking {
        let mut ranking = Ranking {
            names: Arc::default(),
            refs: Vec::new().into(),
            held: Vec::new(),
            buttons: Vec::new(),
        };
        ranking.rank(&[], &[], &CustomEmoji::default());
        ranking
    }
}

impl Ranking {
    /// After the counts, Slack's list or the custom emoji changed.
    pub fn rank(&mut self, used: &[EmojiUseRecord], slack: &[String], custom: &CustomEmoji) {
        let names = ranked(used, slack, custom);
        self.refs = refs(&names, custom);
        self.names = Arc::new(names);
        self.buttons = self.held.clone();
        self.buttons.retain(|n| exists(n, custom));
    }

    /// [`Ranking::rank`], and the buttons take the order as it is now. Whether theirs changed.
    pub fn hold(
        &mut self,
        used: &[EmojiUseRecord],
        slack: &[String],
        custom: &CustomEmoji,
    ) -> bool {
        let was = std::mem::take(&mut self.buttons);
        // Unfiltered: the custom emoji may load after this.
        self.held = order(used, slack, custom);
        self.rank(used, slack, custom);
        was != self.buttons
    }
}

fn exists(name: &str, custom: &CustomEmoji) -> bool {
    custom.contains(name) || standard(name).is_some()
}

/// The names, most used first: uses here plus the weight of the place in `slack`'s list, ties
/// by the latest use here, then Slack's order. Then the starting set. Names that are no emoji
/// (any more) are left out.
pub(crate) fn ranked(
    used: &[EmojiUseRecord],
    slack: &[String],
    custom: &CustomEmoji,
) -> Vec<String> {
    let mut out = order(used, slack, custom);
    out.retain(|n| exists(n, custom));
    out
}

/// [`ranked`], with the names that are no emoji.
fn order(used: &[EmojiUseRecord], slack: &[String], custom: &CustomEmoji) -> Vec<String> {
    // Name, score, last use here, place in Slack's list.
    let mut all: Vec<(String, u64, i64, usize)> = Vec::new();
    for (at, name) in slack.iter().enumerate() {
        let name = counted_name(name, custom);
        if !all.iter().any(|a| a.0 == name) {
            let weight = SLACK_WEIGHT.saturating_sub(at).max(1) as u64;
            all.push((name, weight, 0, at));
        }
    }
    for u in used {
        let name = counted_name(&u.name, custom);
        match all.iter_mut().find(|a| a.0 == name) {
            Some(a) => {
                a.1 += u64::from(u.count);
                a.2 = a.2.max(u.used_at);
            }
            None => all.push((name, u64::from(u.count), u.used_at, usize::MAX)),
        }
    }
    all.sort_by(|a, b| {
        (b.1.cmp(&a.1))
            .then(b.2.cmp(&a.2))
            .then(a.3.cmp(&b.3))
            .then_with(|| a.0.cmp(&b.0))
    });
    let mut out: Vec<String> = all.into_iter().map(|a| a.0).collect();
    let starting = STARTING.iter().map(|s| s.to_string());
    for name in starting {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

struct Customs<'a>(&'a CustomEmoji);

impl NameLookup for Customs<'_> {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
    fn custom_emoji(&self, name: &str) -> Option<CustomTarget> {
        self.0.resolve(name)
    }
}

/// The distinct emoji of a message's mrkdwn `text`, `:name:` and unicode, outside code and
/// links.
pub(crate) fn in_message(text: &str, custom: &CustomEmoji) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |name: &str| {
        let name = counted_name(name, custom);
        if !out.contains(&name) {
            out.push(name);
        }
    };
    for span in parse_mrkdwn(text, &Customs(custom)) {
        match span {
            Span::Emoji(e) => add(&e.name),
            Span::Text { text, style } if !style.code => glyphs(&text).for_each(&mut add),
            _ => {}
        }
    }
    out
}

/// The names of the unicode emoji in `text`, each the longest sequence that is one.
fn glyphs(text: &str) -> impl Iterator<Item = &'static str> {
    /// Code points of the longest emoji without its skin tones.
    const LONGEST: usize = 10;
    let toneless = |c: &char| !('\u{1f3fb}'..='\u{1f3ff}').contains(c);
    let chars: Vec<char> = text.chars().filter(toneless).collect();
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < chars.len() {
            for len in (1..=LONGEST.min(chars.len() - at)).rev() {
                let glyph: String = chars[at..at + len].iter().collect();
                // Signs such as a plain (c) are text unless written as emoji.
                let emoji = glyph
                    .chars()
                    .any(|c| c >= '\u{2300}' || c == '\u{20e3}' || c == '\u{fe0f}');
                if let Some(name) = names_of(&glyph).first().filter(|_| emoji) {
                    at += len;
                    return Some(*name);
                }
            }
            at += 1;
        }
        None
    })
}

/// `names` as emoji to draw, without a skin tone.
pub(crate) fn refs(names: &[String], custom: &CustomEmoji) -> Arc<[EmojiRef]> {
    names
        .iter()
        .map(|n| emoji_ref_with(n, |c| custom.resolve(c)))
        .collect()
}

/// The picker's sections: "Frequently used" (the first `frequent`, at most [`FREQUENT_ROWS`]
/// rows of `columns`), then [`crate::emoji_groups`]. A custom emoji removed since `frequent`
/// was made is left out.
pub fn picker_groups(
    custom: &CustomEmoji,
    frequent: &[EmojiRef],
    columns: usize,
) -> Vec<crate::EmojiGroup> {
    let first: Arc<[EmojiRef]> = frequent
        .iter()
        .filter(|e| custom.contains(&e.name) || e.custom.is_none() && standard(&e.name).is_some())
        .take(FREQUENT_ROWS * columns)
        .map(|e| emoji_ref_with(&e.name, |c| custom.resolve(c)))
        .collect();
    let mut groups = crate::emoji_groups(custom);
    if !first.is_empty() {
        groups.insert(
            0,
            crate::EmojiGroup {
                name: FREQUENT,
                icon: "\u{1f552}",
                emoji: first,
            },
        );
    }
    groups
}

/// The name of the picker's first section.
pub const FREQUENT: &str = "Frequently used";

#[cfg(test)]
mod tests;
