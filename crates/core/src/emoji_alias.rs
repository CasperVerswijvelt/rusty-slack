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
