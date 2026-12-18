//! Outgoing text (D26) and the emoji picker search (D19).

use crate::custom_emoji::CustomEmoji;
use crate::mrkdwn::EmojiRef;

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

/// Custom and standard emoji whose shortcode contains `query` (case-insensitive, colons
/// ignored), ranked across both sets: exact, prefix, word start, contains; within a tier
/// custom first, then alphabetical. Each standard emoji once, under its best matching
/// shortcode. An empty query gives the standard emoji in the set's own order, then at most a
/// third of `limit` custom ones.
pub fn search_emoji(query: &str, limit: usize, custom: &CustomEmoji) -> Vec<EmojiRef> {
    let q = query.trim().trim_matches(':').to_lowercase();
    let emoji = |name: &str, e: &emojis::Emoji| EmojiRef {
        name: name.to_string(),
        unicode: Some(e.as_str().to_string()),
        custom: None,
    };
    let found_custom = custom.search(&q);
    if q.is_empty() {
        let reserved = found_custom.len().min(limit / 3);
        let mut out: Vec<EmojiRef> = emojis::iter()
            .filter_map(|e| Some(emoji(e.shortcode()?, e)))
            .take(limit - reserved)
            .collect();
        out.extend(found_custom.into_iter().take(reserved).map(|(_, r)| r));
        return out;
    }
    // (tier, standard, name, ref)
    let mut found: Vec<(u8, bool, String, EmojiRef)> = found_custom
        .into_iter()
        .filter_map(|(low, r)| Some((tier(low, &q)?, false, low.to_string(), r)))
        .collect();
    found.extend(emojis::iter().filter_map(|e| {
        let (t, best) = e
            .shortcodes()
            .filter_map(|s| Some((tier(s, &q)?, s)))
            .min()?;
        Some((t, true, best.to_string(), emoji(best, e)))
    }));
    found.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    found.into_iter().take(limit).map(|f| f.3).collect()
}
