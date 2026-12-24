//! Standard emoji by name. Slack names them as iamcal/emoji-data does, the `emojis` crate as
//! gemoji does: Slack's list wins, and gemoji names still resolve.
//!
//! `data/emoji_names.tsv` comes from iamcal/emoji-data (MIT, `data/LICENSE-emoji-data`);
//! `scripts/gen-emoji-names` pins the commit and regenerates it.

use crate::custom_emoji::CustomEmoji;
use crate::mrkdwn::EmojiRef;
use crate::richtext::{ends_address, find_url};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

const TABLE: &str = include_str!("../data/emoji_names.tsv");

struct Listed {
    name: &'static str,
    glyph: &'static str,
    /// The emoji's main name, the one to send.
    main: bool,
}

/// The table's lines, sorted by name.
fn table() -> &'static [Listed] {
    static LINES: OnceLock<Vec<Listed>> = OnceLock::new();
    LINES.get_or_init(|| {
        TABLE
            .lines()
            .filter_map(|line| {
                let mut fields = line.split('\t');
                Some(Listed {
                    name: fields.next()?,
                    glyph: fields.next()?,
                    main: fields.next().is_none(),
                })
            })
            .collect()
    })
}

fn listed(name: &str) -> Option<&'static str> {
    let t = table();
    let at = t.binary_search_by_key(&name, |l| l.name).ok()?;
    Some(t[at].glyph)
}

/// Names in neither Slack's list nor gemoji's, as Slack's.
fn extra(name: &str) -> &str {
    match name {
        "thumbsup_all" => "+1",
        "simple_smile" => "slightly_smiling_face",
        "party_popper" => "tada",
        other => other,
    }
}

/// The characters of the standard emoji `name` (no colons, no skin tone).
pub(crate) fn standard(name: &str) -> Option<&'static str> {
    listed(extra(name)).or_else(|| Some(emojis::get_by_shortcode(name)?.as_str()))
}

/// [`standard`] in the skin tones `tones` (2 light to 6 dark; two for two people). A tone the
/// emoji does not take leaves it plain.
pub(crate) fn with_tones(name: &str, tones: &[u8]) -> Option<&'static str> {
    let base = standard(name)?;
    if tones.is_empty() {
        return Some(base);
    }
    let full: String = tones.iter().map(|t| format!("::skin-tone-{t}")).collect();
    let toned = listed(&format!("{name}{full}")).or_else(|| toned(base, tones));
    Some(toned.unwrap_or(base))
}

/// The variant of the emoji `glyph` in `tones`, as the `emojis` crate knows it.
pub(crate) fn toned(glyph: &str, tones: &[u8]) -> Option<&'static str> {
    let modifier = |c: char| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c);
    let mut wanted: Vec<char> = tones
        .iter()
        .filter(|t| (2..=6).contains(*t))
        .filter_map(|t| char::from_u32(0x1f3fb + u32::from(*t) - 2))
        .collect();
    if wanted.len() != tones.len() {
        return None;
    }
    wanted.dedup();
    // Two people in one tone have it once or twice, depending on the emoji.
    let found = emojis::get(glyph)?.skin_tones()?.find(|e| {
        let mut got: Vec<char> = e.as_str().chars().filter(|c| modifier(*c)).collect();
        got.dedup();
        got == wanted
    })?;
    Some(found.as_str())
}

/// `e` in skin tone `tone` (2 to 6), for a standard emoji that takes one and has none yet.
pub fn in_tone(e: &EmojiRef, tone: Option<u8>, custom: &CustomEmoji) -> EmojiRef {
    let plain = e.custom.is_none() && !e.name.contains("::") && !custom.contains(&e.name);
    let found = tone
        .filter(|_| plain)
        .and_then(|t| Some((t, toned(e.unicode.as_deref()?, &[t])?)));
    match found {
        Some((t, glyph)) => EmojiRef {
            name: format!("{}::skin-tone-{t}", e.name),
            unicode: Some(glyph.to_string()),
            custom: None,
        },
        None => e.clone(),
    }
}

/// The skin tone to use: the one chosen here (1 is none), else the account's.
pub(crate) fn effective_tone(chosen: Option<u8>, account: Option<u8>) -> Option<u8> {
    match chosen {
        Some(t) => (2..=6).contains(&t).then_some(t),
        None => account,
    }
}

/// The hand in no tone and in each of the five, to choose a skin tone by: tone 1 to 6.
pub fn skin_tone_choices() -> [EmojiRef; 6] {
    let hand = crate::mrkdwn::emoji_ref("hand");
    let none = CustomEmoji::default();
    std::array::from_fn(|i| in_tone(&hand, effective_tone(Some(i as u8 + 1), None), &none))
}

/// Without the variation selector, which the two sources do not always agree on.
fn bare(glyph: &str) -> String {
    glyph.replace('\u{fe0f}', "")
}

/// Slack's names of the emoji `glyph`, its main one first; empty when Slack has none.
pub(crate) fn names_of(glyph: &str) -> &'static [&'static str] {
    static NAMES: OnceLock<HashMap<String, Vec<&'static str>>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let mut map: HashMap<String, Vec<&str>> = HashMap::new();
        for l in table().iter().filter(|l| !l.name.contains("::")) {
            let of = map.entry(bare(l.glyph)).or_default();
            let at = if l.main { 0 } else { of.len() };
            of.insert(at, l.name);
        }
        map
    });
    names.get(&bare(glyph)).map_or(&[], Vec::as_slice)
}

/// Whether `name` takes a tone for each of two people.
pub(crate) fn takes_two_tones(name: &str) -> bool {
    listed(&format!("{name}::skin-tone-2::skin-tone-3")).is_some()
        || standard(name).is_some_and(|g| toned(g, &[2, 3]).is_some())
}

/// The name to send and store for `name`, any skin tones kept: a standard emoji's main Slack
/// name. A custom emoji, which wins, and an unknown name stay.
pub(crate) fn send_name(name: &str, custom: &CustomEmoji) -> String {
    let (base, tones) = name.split_at(name.find("::").unwrap_or(name.len()));
    let main = standard(base)
        .filter(|_| !custom.contains(base))
        .and_then(|glyph| names_of(glyph).first().copied());
    format!("{}{tones}", main.unwrap_or(base))
}

/// A letter of Chinese, Japanese or Korean, which are written without spaces.
fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{11ff}' | '\u{3005}' | '\u{3040}'..='\u{30ff}'
        | '\u{3130}'..='\u{318f}' | '\u{31f0}'..='\u{31ff}' | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}'
        | '\u{ff66}'..='\u{ff9f}' | '\u{20000}'..='\u{3ffff}')
}

/// The paths of addresses typed without a scheme (`x.org/a`, `x.org:80/a`), each from its
/// first `/` to where an address with one would end.
fn bare_paths(text: &str) -> impl Iterator<Item = Range<usize>> {
    text.match_indices('/').filter_map(|(slash, _)| {
        let before = &text[..slash];
        let before = before
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .strip_suffix(':')
            .unwrap_or(before);
        let host = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
            .next()?;
        let (name, top) = host.rsplit_once('.')?;
        if name.is_empty() || top.len() < 2 || !top.chars().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        let end = text[slash..].find(ends_address);
        Some(slash..end.map_or(text.len(), |e| slash + e))
    })
}

/// Raw text with [`send_name`] applied to its `:name:` codes, each at the start or after a
/// non-word character or a CJK letter. Code, web addresses and `<...>` tokens stay.
pub(crate) fn text_names(text: &str, custom: &CustomEmoji) -> String {
    let mut addresses: Vec<_> = bare_paths(text).collect();
    let mut from = 0;
    while let Some(url) = find_url(&text[from..]) {
        addresses.push(from + url.start..from + url.end);
        from += url.end;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find([':', '`', '<']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // How much of `rest` to copy as it is.
        let mut keep = 1;
        if rest.starts_with('`') {
            let ticks = if rest.starts_with("```") { 3 } else { 1 };
            let end = rest[ticks..].find(&rest[..ticks]);
            keep = end.map_or(ticks, |e| e + 2 * ticks);
        } else if let Some(token) = rest.strip_prefix('<') {
            if !token.starts_with(char::is_whitespace) {
                keep = token.find('>').map_or(1, |e| e + 2);
            }
        } else if !out.ends_with(|c: char| (c.is_alphanumeric() && !is_cjk(c)) || c == '_')
            && !addresses
                .iter()
                .any(|a| a.contains(&(text.len() - rest.len())))
        {
            let after = &rest[1..];
            let len = after
                .find(|c: char| !(c.is_ascii_alphanumeric() || "_+-'".contains(c)))
                .unwrap_or(after.len());
            let name = &after[..len];
            if after[len..].starts_with(':') && (standard(name).is_some() || custom.contains(name))
            {
                out.push(':');
                out.push_str(&send_name(name, custom));
                out.push(':');
                rest = &after[len + 1..];
                continue;
            }
        }
        out.push_str(&rest[..keep]);
        rest = &rest[keep..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{listed, standard, table, text_names};
    use crate::custom_emoji::CustomEmoji;
    use crate::richtext::Doc;
    use crate::{emoji_groups, emoji_ref, search_emoji};

    fn glyph(name: &str) -> Option<String> {
        emoji_ref(name).unicode
    }

    fn drawn(name: &str, glyph_: &str) {
        assert_eq!(glyph(name).as_deref(), Some(glyph_), "{name}");
    }

    #[test]
    fn every_listed_name_resolves() {
        assert!(table().len() > 1980);
        assert!(table().is_sorted_by_key(|l| l.name));
        for l in table() {
            drawn(l.name, l.glyph);
        }
    }

    #[test]
    fn slack_names_draw() {
        drawn("sleeping_accommodation", "\u{1f6cc}");
        drawn("flag-be", "\u{1f1e7}\u{1f1ea}");
        drawn("male-doctor", "\u{1f468}\u{200d}\u{2695}\u{fe0f}");
        drawn("large_green_circle", "\u{1f7e2}");
        assert_eq!(glyph("not_an_emoji_name"), None);
    }

    #[test]
    fn skin_tones_apply() {
        drawn("sleeping_accommodation::skin-tone-3", "\u{1f6cc}\u{1f3fc}");
        drawn("+1::skin-tone-6", "\u{1f44d}\u{1f3ff}");
        drawn(
            "handshake::skin-tone-2::skin-tone-3",
            "\u{1faf1}\u{1f3fb}\u{200d}\u{1faf2}\u{1f3fc}",
        );
        drawn("handshake::skin-tone-4", "\u{1f91d}\u{1f3fd}");
        // Newer than the `emojis` crate: from the table.
        drawn(
            "ballet_dancer::skin-tone-2",
            "\u{1f9d1}\u{1f3fb}\u{200d}\u{1fa70}",
        );
        // No tone to take.
        drawn("flag-be::skin-tone-2", "\u{1f1e7}\u{1f1ea}");
    }

    #[test]
    fn slacks_meaning_wins_over_gemojis() {
        drawn("satellite", "\u{1f6f0}\u{fe0f}");
        drawn("umbrella", "\u{2602}\u{fe0f}");
        drawn("email", "\u{2709}\u{fe0f}");
    }

    #[test]
    fn gemoji_names_and_extras_still_draw() {
        drawn("sleeping_bed", "\u{1f6cc}");
        drawn("belgium", "\u{1f1e7}\u{1f1ea}");
        drawn("thumbsup_all", "\u{1f44d}");
        drawn("party_popper", "\u{1f389}");
        drawn("simple_smile", "\u{1f642}");
    }

    #[test]
    fn the_picker_offers_only_slack_names() {
        let groups = emoji_groups(&CustomEmoji::default());
        let all: Vec<_> = groups.iter().flat_map(|g| g.emoji.iter()).collect();
        assert!(all.len() > 1800);
        for e in all {
            let slack = listed(&e.name).map(|g| g.replace('\u{fe0f}', ""));
            let shown = e.unicode.as_ref().map(|g| g.replace('\u{fe0f}', ""));
            assert_eq!(slack, shown, "{}", e.name);
        }
    }

    #[test]
    fn search_takes_gemoji_names_and_gives_slacks() {
        let first = |q: &str| search_emoji(q, 5, &CustomEmoji::default())[0].name.clone();
        assert_eq!(first("sleeping_bed"), "sleeping_accommodation");
        assert_eq!(first("belgium"), "flag-be");
        assert_eq!(first("thumbsup"), "thumbsup");
        assert_eq!(first("flag-be"), "flag-be");
        assert_eq!(first("satellite"), "satellite");
    }

    #[test]
    fn blocks_send_slack_names() {
        let sent = |text: &str, custom: &CustomEmoji| {
            serde_json::to_string(&Doc::from_mrkdwn(text).to_blocks(custom)).unwrap()
        };
        let none = CustomEmoji::default();
        let bed = sent(":sleeping_bed:", &none);
        assert!(bed.contains(r#""name":"sleeping_accommodation""#), "{bed}");
        assert!(bed.contains(r#""unicode":"1f6cc""#), "{bed}");
        // A custom emoji keeps its name.
        let custom = CustomEmoji::from_pairs([("belgium".into(), "https://x/be.png".into())]);
        let be = sent(":belgium:", &custom);
        assert!(be.contains(r#""name":"belgium""#), "{be}");
    }

    /// Topics and forward notes go as raw text.
    #[test]
    fn raw_text_takes_slack_names_outside_code() {
        let custom = CustomEmoji::from_pairs([("belgium".into(), "https://x/be.png".into())]);
        let text =
            ":thumbsup::skin-tone-2: :belgium: 10:30:45 `:sleeping_bed:` <u|:a:> \u{e9}:nope:";
        assert_eq!(
            text_names(text, &custom),
            text.replacen("thumbsup", "+1", 1)
        );
    }

    #[test]
    fn raw_text_keeps_addresses_and_colon_words() {
        let kept = "https://x.org/urn:nbn:uk:bl https://x.org/:uk: region:uk:prod status:running:5";
        let custom = CustomEmoji::default();
        assert_eq!(
            text_names(&format!("{kept} :thumbsup::belgium:"), &custom),
            format!("{kept} :+1::flag-be:")
        );
    }

    /// Chinese, Japanese and Korean text has no spaces, so a code may follow a letter of it.
    #[test]
    fn raw_text_takes_codes_after_cjk_letters() {
        let custom = CustomEmoji::default();
        let text =
            "好:thumbsup: は:thumbsup: ン:thumbsup: 한:thumbsup: a:thumbsup: \u{e9}:thumbsup:";
        assert_eq!(
            text_names(text, &custom),
            "好:+1: は:+1: ン:+1: 한:+1: a:thumbsup: \u{e9}:thumbsup:"
        );
    }

    #[test]
    fn raw_text_keeps_addresses_without_a_scheme() {
        let custom = CustomEmoji::default();
        let kept = "x.org/:uk: (sub.example.co.uk/a/:uk:) 看x.org:8080/:uk: www.x.org/:uk:";
        assert_eq!(text_names(kept, &custom), kept);
        assert_eq!(
            text_names("看x.org/a。好:thumbsup: x.org/a，好:thumbsup:", &custom),
            "看x.org/a。好:+1: x.org/a，好:+1:"
        );
        assert_eq!(
            text_names("and/:uk: e.g./:uk: 1.5/:uk: x.org :uk:", &custom),
            "and/:gb: e.g./:gb: 1.5/:gb: x.org :gb:"
        );
    }

    /// The emoji newer than the `emojis` crate can be picked and searched.
    #[test]
    fn every_emoji_can_be_picked() {
        let custom = CustomEmoji::default();
        let groups = emoji_groups(&custom);
        let picked: Vec<_> = groups.iter().flat_map(|g| g.emoji.iter()).collect();
        for (name, _) in crate::compose::NEWER {
            assert!(
                picked.iter().any(|e| e.name == name && e.unicode.is_some()),
                "{name}"
            );
            assert_eq!(search_emoji(name, 5, &custom)[0].name, name);
        }
    }

    #[test]
    fn built_in_names_are_slacks() {
        for name in crate::quick_reactions::DEFAULTS {
            assert!(listed(name).is_some(), "{name}");
        }
        for preset in crate::status::presets() {
            let name = preset.emoji.trim_matches(':');
            assert!(listed(name).is_some(), "{name}");
        }
        assert!(listed("speech_balloon").is_some());
        assert!(standard("not_an_emoji_name").is_none());
    }
}

#[cfg(test)]
mod tone_tests {
    use super::*;
    use crate::mrkdwn::emoji_ref;

    #[test]
    fn a_tone_goes_only_to_a_standard_emoji_that_takes_one_and_has_none() {
        let custom = CustomEmoji::from_pairs([("wave".to_string(), "alias:ok_hand".to_string())]);
        let none = CustomEmoji::default();
        let table = [
            ("+1", Some(3), "+1::skin-tone-3"),
            ("+1", None, "+1"),
            ("+1", Some(1), "+1"),
            ("+1::skin-tone-2", Some(5), "+1::skin-tone-2"),
            ("tada", Some(3), "tada"),
            ("no_such_emoji", Some(3), "no_such_emoji"),
        ];
        for (name, tone, want) in table {
            let got = in_tone(&emoji_ref(name), tone, &none);
            assert_eq!(got.name, want, "{name} {tone:?}");
            assert_eq!(got.unicode, emoji_ref(want).unicode, "{name} {tone:?}");
        }
        // A custom emoji under that name wins.
        assert_eq!(in_tone(&emoji_ref("wave"), Some(3), &custom).name, "wave");
    }

    #[test]
    fn the_tone_chosen_here_wins_over_the_accounts() {
        assert_eq!(effective_tone(None, Some(4)), Some(4));
        assert_eq!(effective_tone(Some(2), Some(4)), Some(2));
        assert_eq!(effective_tone(Some(1), Some(4)), None, "no tone");
        assert_eq!(effective_tone(None, None), None);
    }
}
