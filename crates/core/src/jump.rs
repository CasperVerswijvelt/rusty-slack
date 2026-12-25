//! The "Jump to..." matcher: recents when the query is empty, else a fuzzy ranking.

use crate::media::MediaKey;
use slack_api::Presence;

/// Recents an empty query lists.
pub const JUMP_RECENTS: usize = 8;
/// Conversations the title bar's Recent list shows.
pub const RECENT_LIMIT: usize = 25;
/// Results a search shows.
pub const JUMP_LIMIT: usize = 10;

const MATCH: i32 = 10;
const PREFIX: i32 = 20;
const WORD_START: i32 = 10;
const CONSECUTIVE: i32 = 8;
/// Taken off per skipped character between two matches.
const GAP: i32 = 1;
/// Recency adds up to this, the most recent first: more than a gap, less than a bonus.
const RECENT_BOOST: i32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpKind {
    Channel,
    PrivateChannel,
    Dm,
    GroupDm,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JumpItem {
    /// The conversation id.
    pub id: String,
    /// The channel name without `#`, or the people's names.
    pub label: String,
    pub kind: JumpKind,
    pub avatar: Option<MediaKey>,
    /// The avatar tile's text when there is no picture (`ChannelRow::tile_label`).
    pub tile: String,
    pub unread: bool,
    /// A direct message's person is active or away.
    pub presence: Option<Presence>,
    /// A person's other name, beside the shown `label`; empty for the rest.
    pub second_name: String,
    /// [`crate::view::ChannelRow::search_name`].
    pub search_name: String,
    /// A group's people, you included; 0 for the rest.
    pub members: u32,
    /// A group's last message day, short ("17 Apr"); empty for the rest or without one.
    pub last_message: String,
    /// A person's names besides `label`: they match too, after `label` matches.
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JumpRow {
    pub item: JumpItem,
    /// Indices (in chars) of `item.label` that matched the query, ascending.
    pub matched: Vec<usize>,
}

/// The Recent list: the `recents` (ids, most recent first) that exist, at most `limit`. Unlike
/// the empty-query switcher it is not padded with other conversations.
pub fn recent_items(items: &[JumpItem], recents: &[String], limit: usize) -> Vec<JumpItem> {
    let mut seen = std::collections::HashSet::new();
    recents
        .iter()
        .filter(|id| seen.insert(*id))
        .filter_map(|id| items.iter().find(|i| i.id == *id))
        .take(limit)
        .cloned()
        .collect()
}

/// A match to rank: another name's, score, recency, sidebar order, item, matched chars.
type Hit<'a> = (bool, i32, usize, usize, &'a JumpItem, Vec<usize>);

/// At most `limit` rows. An empty query lists the first [`JUMP_RECENTS`] of `recents` (ids,
/// most recent first) that exist, padded with the other `items` in their order up to that many.
pub fn jump_results(
    query: &str,
    items: &[JumpItem],
    recents: &[String],
    limit: usize,
) -> Vec<JumpRow> {
    let plain = |item: &JumpItem| JumpRow {
        item: item.clone(),
        matched: Vec::new(),
    };
    let query: Vec<char> = query.trim().to_lowercase().chars().collect();
    let rank = |id: &str| recents.iter().position(|r| r == id);
    if query.is_empty() {
        let want = JUMP_RECENTS.min(limit);
        let mut list: Vec<&JumpItem> = recents
            .iter()
            .filter_map(|id| items.iter().find(|i| i.id == *id))
            .take(want)
            .collect();
        // Fewer recents than rows: the rest is sidebar order.
        let rest: Vec<&JumpItem> = items
            .iter()
            .filter(|i| !list.iter().any(|l| l.id == i.id))
            .take(want - list.len())
            .collect();
        list.extend(rest);
        return list.into_iter().map(plain).collect();
    }
    // Matches of the shown label come first, then those of another name alone.
    let mut hits: Vec<Hit> = items
        .iter()
        .enumerate()
        .filter_map(|(order, item)| {
            let (other, score, matched) = match fuzzy(&query, &item.label) {
                Some((score, matched)) => (false, score, matched),
                None => {
                    let names = item.aliases.iter().filter_map(|a| fuzzy(&query, a));
                    (true, names.map(|f| f.0).max()?, Vec::new())
                }
            };
            let recent = rank(&item.id);
            let boost = recent.map_or(0, |r| (RECENT_BOOST - r as i32).max(1));
            let recent = recent.unwrap_or(usize::MAX);
            Some((other, score + boost, recent, order, item, matched))
        })
        .collect();
    hits.sort_by_key(|(other, score, recent, order, ..)| {
        (*other, std::cmp::Reverse(*score), *recent, *order)
    });
    // Only the rows returned are cloned.
    let row = |(.., item, matched): Hit| JumpRow {
        item: item.clone(),
        matched,
    };
    hits.into_iter().take(limit).map(row).collect()
}

/// The best score of `query` (lower case) as a subsequence of `label`, and the matched char
/// indices; `None` when it is not one. Bonuses for the label's start, the start of a word
/// (after space, `-`, `_`, `.`) and consecutive characters.
fn fuzzy(query: &[char], label: &str) -> Option<(i32, Vec<usize>)> {
    let chars: Vec<char> = label.chars().collect();
    // Per char, so indices stay those of the label; a char that lowercases to several
    // (such as "İ") keeps its first.
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    if query.len() > chars.len() {
        return None;
    }
    let n = chars.len();
    // best[j][i]: the best score with query[j] matched at chars[i], and where query[j-1] was.
    let mut best: Vec<Vec<Option<(i32, usize)>>> = vec![vec![None; n]; query.len()];
    for (j, &q) in query.iter().enumerate() {
        for i in (0..n).filter(|&i| lower[i] == q) {
            let start = i == 0;
            let word = i > 0 && matches!(chars[i - 1], ' ' | '-' | '_' | '.');
            let mut here = MATCH;
            if start {
                here += PREFIX;
            } else if word {
                here += WORD_START;
            }
            if j == 0 {
                best[j][i] = Some((here, usize::MAX));
                continue;
            }
            best[j][i] = (0..i)
                .filter_map(|k| {
                    let (s, _) = best[j - 1][k]?;
                    let link = if k + 1 == i {
                        CONSECUTIVE
                    } else {
                        -GAP * (i - k - 1) as i32
                    };
                    Some((s + here + link, k))
                })
                .max_by_key(|&(s, _)| s);
        }
    }
    let last = query.len() - 1;
    let (mut i, (score, mut prev)) = (0..n)
        .filter_map(|i| best[last][i].map(|b| (i, b)))
        .max_by_key(|&(_, (s, _))| s)?;
    let mut matched = vec![i];
    for j in (0..last).rev() {
        i = prev;
        matched.push(i);
        prev = best[j][i]?.1;
    }
    matched.reverse();
    Some((score, matched))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, label: &str) -> JumpItem {
        JumpItem {
            id: id.into(),
            label: label.into(),
            kind: JumpKind::Channel,
            avatar: None,
            tile: String::new(),
            unread: false,
            presence: None,
            second_name: String::new(),
            search_name: String::new(),
            members: 0,
            last_message: String::new(),
            aliases: Vec::new(),
        }
    }

    fn items() -> Vec<JumpItem> {
        ["general", "random", "design-review", "ops", "Mia Rivera"]
            .iter()
            .enumerate()
            .map(|(i, l)| item(&format!("C{i}"), l))
            .collect()
    }

    fn ids(rows: &[JumpRow]) -> Vec<&str> {
        rows.iter().map(|r| r.item.id.as_str()).collect()
    }

    fn recents(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn recent_list_keeps_order_skips_gone_and_is_not_padded() {
        let list = recent_items(&items(), &recents(&["C3", "GONE", "C1", "C3"]), 25);
        let got: Vec<&str> = list.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(got, ["C3", "C1"]);
        assert_eq!(
            recent_items(&items(), &recents(&["C0", "C1", "C2"]), 2).len(),
            2
        );
        assert!(recent_items(&items(), &[], 25).is_empty());
    }

    #[test]
    fn jump_empty_query_lists_recents() {
        let many: Vec<_> = (0..12)
            .map(|i| item(&format!("C{i}"), &format!("c{i}")))
            .collect();
        let rec: Vec<String> = (0..12).rev().map(|i| format!("C{i}")).collect();
        let rows = jump_results("", &many, &rec, 10);
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[0].item.id, "C11");
        assert_eq!(rows[7].item.id, "C4");
        // An id no longer in the sidebar is skipped.
        let rows = jump_results("", &items(), &recents(&["gone", "C2"]), 10);
        assert_eq!(ids(&rows)[0], "C2");
    }

    #[test]
    fn jump_pads_recents_with_sidebar_order() {
        let many: Vec<_> = (0..12)
            .map(|i| item(&format!("C{i}"), &format!("c{i}")))
            .collect();
        let rows = jump_results("", &many, &recents(&["C5", "gone", "C2"]), 10);
        assert_eq!(ids(&rows), ["C5", "C2", "C0", "C1", "C3", "C4", "C6", "C7"]);
        // The limit still caps it.
        assert_eq!(jump_results("", &many, &recents(&["C5"]), 3).len(), 3);
    }

    #[test]
    fn jump_no_recents_falls_back_to_sidebar_order() {
        let rows = jump_results("", &items(), &[], 3);
        assert_eq!(ids(&rows), ["C0", "C1", "C2"]);
    }

    #[test]
    fn jump_subsequence_and_word_start_rank() {
        let mut all = items();
        all.push(item("C9", "android-room"));
        // Case-insensitive; a non-subsequence never shows.
        let rows = jump_results("GEN", &all, &[], 10);
        assert_eq!(ids(&rows), ["C0"]);
        assert_eq!(rows[0].matched, [0, 1, 2]);
        // "dr": word starts of design-review beat a scattered match in android-room.
        let rows = jump_results("dr", &all, &[], 10);
        assert_eq!(rows[0].item.id, "C2");
        assert_eq!(rows[0].matched, [0, 7]);
        assert!(ids(&rows).contains(&"C9"));
        // A word start in the middle beats a consecutive run elsewhere in a word.
        let rows = jump_results("rev", &all, &[], 10);
        assert_eq!(rows[0].item.id, "C2");
        // Prefix beats a later match.
        let rows = jump_results("ra", &all, &[], 10);
        assert_eq!(rows[0].item.id, "C1");
        // The limit holds.
        assert_eq!(jump_results("e", &all, &[], 2).len(), 2);
    }

    #[test]
    fn jump_ranks_the_shown_name_before_another_name() {
        let mut other = item("A", "zed");
        other.aliases = vec!["mia".into()];
        let all = [other, item("B", "my instant ideas archive")];
        let rows = jump_results("mia", &all, &recents(&["A"]), 10);
        assert_eq!(ids(&rows), ["B", "A"]);
        assert!(rows[1].matched.is_empty());
    }

    #[test]
    fn jump_recent_breaks_ties() {
        let all = vec![
            item("A", "team-a"),
            item("B", "team-b"),
            item("C", "team-c"),
        ];
        assert_eq!(ids(&jump_results("team", &all, &[], 10)), ["A", "B", "C"]);
        let rec = recents(&["C", "B"]);
        assert_eq!(ids(&jump_results("team", &all, &rec, 10)), ["C", "B", "A"]);
    }

    #[test]
    fn jump_matches_label_whose_lowercase_changes_length() {
        let rows = jump_results("demir", &[item("D1", "İlker Demir")], &[], 10);
        assert_eq!(rows[0].matched, [6, 7, 8, 9, 10]);
    }
}
