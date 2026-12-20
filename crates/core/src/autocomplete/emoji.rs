//! `:` rows: standard and custom emoji, in the preferred skin tone.

use super::{AcData, AcIcon, AcKind, AcRow, Entry, Insertion, MAX_ROWS};
use crate::compose::search_emoji;
use crate::mrkdwn::{EmojiRef, standard};
use serde_json::Value;

/// The `preferred_skin_tone` pref as a tone from 2 (light) to 6 (dark), or `None` for the
/// default yellow, an empty or an unreadable value. Slack's form is unconfirmed, so a number
/// (1 to 6; 1 is the default), `"skin-tone-3"`, or the modifier's hex (`1F3FB` to `1F3FF`)
/// all read.
pub fn parse_skin_tone(v: &Value) -> Option<u8> {
    let text = match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().to_lowercase(),
        _ => return None,
    };
    let digits = text.strip_prefix("skin-tone-").unwrap_or(&text);
    let tone = match digits.parse::<u8>() {
        Ok(n) => n,
        Err(_) => {
            let hex = digits.trim_start_matches("u+");
            match u32::from_str_radix(hex, 16).ok()? {
                cp @ 0x1f3fb..=0x1f3ff => (cp - 0x1f3fb + 2) as u8,
                _ => return None,
            }
        }
    };
    (2..=6).contains(&tone).then_some(tone)
}

fn modifier(tone: u8) -> Option<emojis::SkinTone> {
    Some(match tone {
        2 => emojis::SkinTone::Light,
        3 => emojis::SkinTone::MediumLight,
        4 => emojis::SkinTone::Medium,
        5 => emojis::SkinTone::MediumDark,
        6 => emojis::SkinTone::Dark,
        _ => return None,
    })
}

/// `e`'s glyph in `tone` when it has tones, with the tone used.
fn toned(e: &EmojiRef, tone: Option<u8>, custom: bool) -> (Option<String>, Option<u8>) {
    let glyph = e.unicode.clone();
    let (Some(tone), Some(base), false) = (tone, glyph.as_deref().and_then(emojis::get), custom)
    else {
        return (glyph, None);
    };
    match modifier(tone).and_then(|m| base.with_skin_tone(m)) {
        Some(t) => (Some(t.as_str().to_string()), Some(tone)),
        None => (glyph, None),
    }
}

/// Matches of `query` on names and aliases, the frequently used first, then by match and
/// name as [`search_emoji`] ranks them.
pub(super) fn entries(query: &str, data: &AcData) -> Vec<Entry> {
    let mut found = search_emoji(query, 400, &data.custom_emoji);
    let frequent: Vec<_> = data
        .frequent_emoji
        .iter()
        .map(|n| (n.as_str(), standard(n).map(|e| e.as_str())))
        .collect();
    let rank = |r: &EmojiRef| {
        frequent
            .iter()
            .position(|(n, glyph)| {
                *n == r.name
                    || (r.custom.is_none() && glyph.is_some() && glyph == &r.unicode.as_deref())
            })
            .unwrap_or(usize::MAX)
    };
    found.sort_by_key(rank);
    found
        .into_iter()
        .take(MAX_ROWS)
        .map(|r| {
            let custom = data.custom_emoji.resolve(&r.name).is_some();
            let (unicode, tone) = toned(&r, data.skin_tone, custom);
            let id = format!(
                "emoji:{}:{}",
                r.name,
                tone.map(|t| t.to_string()).unwrap_or_default()
            );
            let label = unicode.clone().unwrap_or_else(|| format!(":{}:", r.name));
            let row = AcRow::new(
                format!("emoji:{}", r.name),
                AcKind::Emoji,
                format!(":{}:", r.name),
                AcIcon::Emoji {
                    unicode,
                    image: r.custom,
                },
            );
            Entry {
                row,
                insertion: Insertion::Pill {
                    id,
                    label,
                    trailing_space: true,
                },
            }
        })
        .collect()
}
