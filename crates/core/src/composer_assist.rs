//! What a message box does beyond text: `+:emoji:` reacts to the latest message, and a very
//! long paste is offered as a text snippet.

use crate::custom_emoji::CustomEmoji;
use crate::emoji_names::{send_name, standard};
use crate::{Doc, DocBlock, Inline};
use std::ops::Range;

/// A paste of this many characters or more is offered as a snippet.
pub const LONG_PASTE_CHARS: usize = 4000;

/// The offer's words, shown and announced.
pub const LONG_PASTE_OFFER: &str = "Long text. Send it as a text snippet?";

pub fn is_long_paste(text: &str) -> bool {
    text.chars().nth(LONG_PASTE_CHARS - 1).is_some()
}

/// Where a paste landed: it replaced `selection` of a text that was `before` bytes long and is
/// `after` bytes now.
pub fn inserted_range(selection: (usize, usize), before: usize, after: usize) -> Range<usize> {
    let tail = before.saturating_sub(selection.1);
    selection.0..after.saturating_sub(tail).max(selection.0)
}

/// Where `part` still stands unchanged in `text`: the occurrence nearest to byte `at`.
pub fn find_part(text: &str, part: &str, at: usize) -> Option<Range<usize>> {
    if part.is_empty() {
        return None;
    }
    // Overlapping occurrences too, so a repeating paste is found where it was put.
    let near = text
        .get(at..)
        .filter(|rest| rest.starts_with(part))
        .map(|_| at);
    let start = near.or_else(|| {
        let all = text.match_indices(part).map(|(i, _)| i);
        all.min_by_key(|i| i.abs_diff(at))
    })?;
    Some(start..start + part.len())
}

/// The reaction a message that is only `+:emoji:` asks for, spelled as Slack takes it. `None`:
/// send it as text.
pub fn plus_reaction(doc: &Doc, custom: &CustomEmoji) -> Option<String> {
    let mut lines = doc.blocks.iter().filter(|b| !blank(b));
    let (Some(DocBlock::Paragraph(inlines)), None) = (lines.next(), lines.next()) else {
        return None;
    };
    let mut before = String::new();
    let mut after = String::new();
    let mut element = None;
    for inline in inlines {
        match inline {
            Inline::Text { text, style } if !style.code => match element {
                None => before.push_str(text),
                Some(_) => after.push_str(text),
            },
            Inline::Emoji {
                name, skin_tone, ..
            } if element.is_none() => element = Some((name.clone(), *skin_tone)),
            _ => return None,
        }
    }
    let (name, tone) = match element {
        Some(found) if before.trim() == "+" && after.trim().is_empty() => found,
        Some(_) => return None,
        None => typed(before.trim().strip_prefix('+')?)?,
    };
    let (name, tone) = match name.split_once("::skin-tone-") {
        Some((base, t)) => (base.to_string(), Some(t.parse().ok()?)),
        None => (name, tone),
    };
    let known = standard(&name).is_some() || custom.resolve(&name).is_some();
    if !known || tone.is_some_and(|t| !(2..=6).contains(&t)) {
        return None;
    }
    let name = send_name(&name, custom);
    Some(match tone {
        Some(t) => format!("{name}::skin-tone-{t}"),
        None => name,
    })
}

/// What is said after `+:name:`; `already`: your reaction was there.
pub fn plus_reaction_said(name: &str, already: bool) -> String {
    let name = name.split("::").next().unwrap_or(name).replace('_', " ");
    match already {
        true => format!("You already reacted with {name} to the latest message"),
        false => format!("Reacted with {name} to the latest message"),
    }
}

fn blank(b: &DocBlock) -> bool {
    matches!(b, DocBlock::Paragraph(i) if i.iter().all(
        |i| matches!(i, Inline::Text { text, .. } if text.trim().is_empty())
    ))
}

/// `:name:` with an optional `:skin-tone-N:`, or one standard emoji character.
fn typed(s: &str) -> Option<(String, Option<u8>)> {
    if let Some(inner) = s.strip_prefix(':').and_then(|s| s.strip_suffix(':')) {
        let (name, tone) = match inner.split_once("::skin-tone-") {
            Some((name, t)) => (name, Some(t.parse().ok()?)),
            None => (inner, None),
        };
        let plain = !name.is_empty() && !name.contains([':', ' ']);
        return plain.then(|| (name.to_string(), tone));
    }
    let tone_of =
        |c: char| (('\u{1f3fb}'..='\u{1f3ff}').contains(&c)).then(|| c as u32 - 0x1f3fb + 2);
    let tone = s.chars().find_map(tone_of).map(|t| t as u8);
    let base: String = s.chars().filter(|c| tone_of(*c).is_none()).collect();
    // A digit alone is text, though `emojis` knows it as the start of a keycap.
    if base.is_ascii() {
        return None;
    }
    let emoji = emojis::get(&base).or_else(|| emojis::get(&format!("{base}\u{fe0f}")))?;
    Some((emoji.shortcode()?.to_string(), tone))
}

#[cfg(test)]
mod tests;
