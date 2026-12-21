//! Slack emoji names that the `emojis` shortcode table does not know.

/// Maps a Slack alias to a shortcode of the `emojis` crate.
pub fn canonical(name: &str) -> &str {
    match name {
        "thumbsup" | "thumbsup_all" => "+1",
        "thumbsdown" => "-1",
        "simple_smile" | "slightly_smiling_face" => "slight_smile",
        "satisfied" => "laughing",
        "facepunch" => "punch",
        "hand" => "raised_hand",
        "ok" => "ok_hand",
        "party_popper" => "tada",
        other => other,
    }
}

/// The emoji whose Unicode name is `name` (`large_green_circle` for "green circle"). The
/// `emojis` table has gemoji shortcodes, which lack many of Slack's names, a few with Slack's
/// older "large_" prefix. The first emoji of a name wins.
pub fn by_name(name: &str) -> Option<&'static emojis::Emoji> {
    type Names = std::collections::HashMap<String, &'static emojis::Emoji>;
    static NAMES: std::sync::OnceLock<Names> = std::sync::OnceLock::new();
    let names = NAMES.get_or_init(|| {
        let mut map = Names::new();
        for e in emojis::iter() {
            map.entry(e.name().to_lowercase().replace([' ', '-'], "_"))
                .or_insert(e);
        }
        map
    });
    names
        .get(name)
        .or_else(|| names.get(name.strip_prefix("large_")?))
        .copied()
}

#[cfg(test)]
mod tests {
    use crate::mrkdwn::standard;

    #[test]
    fn slack_names_missing_from_shortcodes_resolve() {
        let glyph = |n: &str| standard(n).map(|e| e.as_str());
        assert_eq!(glyph("large_green_circle"), Some("\u{1f7e2}"));
        assert_eq!(glyph("large_blue_circle"), Some("\u{1f535}"));
        assert_eq!(glyph("thumbsup"), Some("\u{1f44d}"));
        assert_eq!(glyph("tada"), Some("\u{1f389}"));
        assert_eq!(glyph("not_an_emoji_name"), None);
    }
}
