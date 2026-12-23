//! Outgoing text (D26) and documents (phase 8 D1), and the emoji picker search (D19).

use crate::custom_emoji::CustomEmoji;
use crate::emoji_names::{names_of, standard, text_names};
use crate::mrkdwn::EmojiRef;
use crate::richtext::Doc;
use serde_json::Value;
use slack_api::RichTextBlock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// What a composer sends: text as typed (the text commands) or a document (phase 8 D1).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outgoing {
    Text(String),
    Doc(Doc),
}

impl Outgoing {
    /// The text Slack shows for it: the escaped text, or the document's mrkdwn. `None` when
    /// blank.
    pub fn wire_text(&self, custom: &CustomEmoji) -> Option<String> {
        match self {
            Self::Text(t) => encode_outgoing(t).map(|t| text_names(&t, custom)),
            Self::Doc(d) => (!d.is_empty()).then(|| d.with_slack_names(custom).to_mrkdwn()),
        }
    }

    /// As a composer holds it: the typed text, or the document's draft text (D2).
    pub fn typed(&self) -> String {
        match self {
            Self::Text(t) => t.clone(),
            Self::Doc(d) => d.to_draft(),
        }
    }

    pub fn doc(&self) -> Option<&Doc> {
        match self {
            Self::Text(_) => None,
            Self::Doc(d) => Some(d),
        }
    }
}

/// A new `client_msg_id`: a random UUID v4 in its usual text form. Random enough to tell
/// this client's sends apart; not a secret.
pub(crate) fn new_client_msg_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut bytes = [0u8; 16];
    for (half, chunk) in bytes.chunks_mut(8).enumerate() {
        // Each `RandomState` has its own random keys.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(nanos);
        h.write_u64(n);
        h.write_usize(half);
        chunk.copy_from_slice(&h.finish().to_be_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// `rich_text` blocks as the JSON the cache keeps.
pub(crate) fn rich_values(blocks: &[RichTextBlock]) -> Vec<Value> {
    blocks
        .iter()
        .filter_map(|b| serde_json::to_value(b).ok())
        .collect()
}

/// The cache's JSON back as blocks; one that cannot be read is left out.
pub(crate) fn rich_blocks(values: &[Value]) -> Vec<RichTextBlock> {
    values
        .iter()
        .filter_map(|v| serde_json::from_value(v.clone()).ok())
        .collect()
}

/// What an edit of a message starts with: its `rich_text` blocks (cache JSON) when it has
/// any, else its mrkdwn `text`.
pub fn edit_doc(rich_text: &[Value], text: &str) -> Doc {
    edit_doc_of(&rich_blocks(rich_text), text)
}

/// [`edit_doc`] of blocks already read.
pub(crate) fn edit_doc_of(blocks: &[RichTextBlock], text: &str) -> Doc {
    if blocks.is_empty() {
        Doc::from_mrkdwn(text)
    } else {
        Doc::from_blocks(blocks)
    }
    .for_editing()
}

/// The text to send for what the user typed: trimmed, with `&`, `<` and `>` escaped outside
/// Slack tokens (`<@U..>`, `<#C..>`, `<!here>`, `<https://..|label>`), which are kept as they
/// are. `None` when blank.
pub fn encode_outgoing(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(len) = token_len(rest)
        {
            out.push_str(&rest[..len]);
            rest = &rest[len..];
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    Some(out)
}

/// The length of the Slack token `s` starts with (`<` to `>`), if it is one: a user, channel
/// or special mention, or a link, closed before any line break or other `<`.
fn token_len(s: &str) -> Option<usize> {
    let end = s[1..].find(['>', '<', '\n'])? + 1;
    if s.as_bytes()[end] != b'>' {
        return None;
    }
    let inner = &s[1..end];
    let target = inner.split('|').next().unwrap_or("");
    let id = |prefix: char| {
        target.strip_prefix(prefix).is_some_and(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
    };
    let special = target
        .strip_prefix('!')
        .is_some_and(|w| w.bytes().next().is_some_and(|b| b.is_ascii_lowercase()));
    let link = ["http://", "https://", "mailto:"]
        .iter()
        .any(|p| target.starts_with(p) && target.len() > p.len());
    (id('@') || id('#') || special || link).then_some(end + 1)
}

/// The text to put in an edit field for a message's raw text: `&amp;`, `&lt;` and `&gt;`
/// become characters; `<...>` tokens stay as they are, so [`encode_outgoing`] gives the raw
/// text back.
pub fn edit_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            out.push_str(&rest[..=end]);
            rest = &rest[end + 1..];
            continue;
        }
        let entity = [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>')]
            .into_iter()
            .find(|(e, _)| rest.starts_with(e));
        match entity {
            Some((e, ch)) => {
                out.push(ch);
                rest = &rest[e.len()..];
            }
            None => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

/// Whether saving `new_text` (as typed in the edit field) changes the message whose raw text is
/// `original_raw`: what would be sent differs. Blank text counts as a change.
pub fn edit_changed(original_raw: &str, new_text: &str) -> bool {
    encode_outgoing(new_text).as_deref() != Some(original_raw.trim())
}

/// How well `name` (lower case) matches `q`: 0 exact, 1 prefix, 2 a word start, 3 contains.
fn tier(name: &str, q: &str) -> Option<u8> {
    if name == q {
        return Some(0);
    }
    if name.starts_with(q) {
        return Some(1);
    }
    let word_start = name
        .match_indices(q)
        .any(|(i, _)| name[..i].ends_with(['_', '-', '+']));
    if word_start {
        Some(2)
    } else {
        name.contains(q).then_some(3)
    }
}

/// Custom and standard emoji whose name, Slack's or gemoji's, contains `query` (case-insensitive, colons
/// ignored), ranked across both sets: exact, prefix, word start, contains; within a tier
/// custom first, then Slack's names before gemoji's, then alphabetical. Each standard emoji
/// once, under its best matching Slack name, or its main one when only gemoji's matched. An empty query gives the standard emoji in the set's own order, then at most a
/// third of `limit` custom ones.
pub fn search_emoji(query: &str, limit: usize, custom: &CustomEmoji) -> Vec<EmojiRef> {
    let q = query.trim().trim_matches(':').to_lowercase();
    let found_custom = custom.search(&q);
    if q.is_empty() {
        let reserved = found_custom.len().min(limit / 3);
        let mut out: Vec<EmojiRef> = emojis::iter()
            .filter_map(|e| Some(standard_ref(names_of(e.as_str()).first()?, e.as_str())))
            .take(limit - reserved)
            .collect();
        out.extend(found_custom.into_iter().take(reserved).map(|(_, r)| r));
        return out;
    }
    // (tier, standard, gemoji, name, ref)
    let mut found: Vec<(u8, bool, bool, String, EmojiRef)> = found_custom
        .into_iter()
        .filter_map(|(low, r)| Some((tier(low, &q)?, false, false, low.to_string(), r)))
        .collect();
    found.extend(emojis::iter().filter_map(|e| {
        let slack = names_of(e.as_str());
        let main = *slack.first()?;
        let (t, gemoji, best) = slack
            .iter()
            .map(|n| (false, *n))
            .chain(e.shortcodes().map(|n| (true, n)))
            .filter_map(|(gemoji, n)| Some((tier(n, &q)?, gemoji, n)))
            .min()?;
        let shown = if gemoji { main } else { best };
        let shown = standard_ref(shown, e.as_str());
        Some((t, true, gemoji, best.to_string(), shown))
    }));
    found.extend(NEWER.iter().filter_map(|(name, _)| {
        let shown = standard_ref(name, standard(name)?);
        Some((tier(name, &q)?, true, false, name.to_string(), shown))
    }));
    found.sort_by(|a, b| (a.0, a.1, a.2, &a.3).cmp(&(b.0, b.1, b.2, &b.3)));
    found.into_iter().take(limit).map(|f| f.4).collect()
}

fn standard_ref(name: &str, glyph: &str) -> EmojiRef {
    EmojiRef {
        name: name.to_string(),
        unicode: Some(glyph.to_string()),
        custom: None,
    }
}

/// Slack's emoji that the `emojis` crate does not list yet, with their picker section.
pub(crate) const NEWER: [(&str, &str); 8] = [
    ("distorted_face", "Smileys & Emotion"),
    ("fight_cloud", "Smileys & Emotion"),
    ("hairy_creature", "People & Body"),
    ("ballet_dancer", "People & Body"),
    ("orca", "Animals & Nature"),
    ("landslide", "Travel & Places"),
    ("trombone", "Objects"),
    ("treasure_chest", "Objects"),
];

/// One section of the emoji picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiGroup {
    pub name: &'static str,
    /// A unicode emoji that stands for the group on its tab.
    pub icon: &'static str,
    pub emoji: Arc<[EmojiRef]>,
}

/// The picker's sections: "Custom" first (when there are custom emoji, alphabetical), then the
/// standard groups in the set's own order. Each standard emoji once, under Slack's main name.
pub fn emoji_groups(custom: &CustomEmoji) -> Vec<EmojiGroup> {
    static STANDARD: OnceLock<Vec<EmojiGroup>> = OnceLock::new();
    let standard = STANDARD.get_or_init(|| {
        let group = |name, icon, g: emojis::Group| EmojiGroup {
            name,
            icon,
            emoji: g
                .emojis()
                .filter_map(|e| Some(standard_ref(names_of(e.as_str()).first()?, e.as_str())))
                .chain(
                    NEWER
                        .iter()
                        .filter(|(_, section)| *section == name)
                        .filter_map(|(n, _)| Some(standard_ref(n, standard(n)?))),
                )
                .collect(),
        };
        use emojis::Group::*;
        vec![
            group("Smileys & Emotion", "\u{1f600}", SmileysAndEmotion),
            group("People & Body", "\u{1f44b}", PeopleAndBody),
            group("Animals & Nature", "\u{1f43b}", AnimalsAndNature),
            group("Food & Drink", "\u{1f354}", FoodAndDrink),
            group("Travel & Places", "\u{2708}\u{fe0f}", TravelAndPlaces),
            group("Activities", "\u{26bd}", Activities),
            group("Objects", "\u{1f4a1}", Objects),
            group("Symbols", "\u{2764}\u{fe0f}", Symbols),
            group("Flags", "\u{1f3c1}", Flags),
        ]
    });
    let found = custom.search("");
    let mut out = Vec::with_capacity(standard.len() + 1);
    if !found.is_empty() {
        out.push(EmojiGroup {
            name: "Custom",
            icon: "\u{2728}",
            emoji: found.into_iter().map(|(_, r)| r).collect(),
        });
    }
    out.extend(standard.iter().cloned());
    out
}
