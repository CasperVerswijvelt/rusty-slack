//! Renaming a channel: the name as the web client takes it, Slack's rules and copy (D8).

use crate::channels::CHANNEL_NAME_MAX;

const EMPTY: &str = "Don't forget to name your channel.";
const SPECIAL: &str = "Channel names can’t support special characters (i.e. !#$%&).";
const HINT: &str =
    "Names must be lowercase, without spaces or periods, and can’t be longer than 80 characters.";
const FAILED: &str = "Oops, something went wrong with renaming the channel. Please try again.";

/// What the rename field makes of `raw`: trimmed, lowercase, no leading `#`, spaces as `-`.
pub fn normalize_rename_name(raw: &str) -> String {
    let lower = raw.trim().to_lowercase();
    lower.trim_start_matches('#').replace(' ', "-")
}

/// Whether Slack would take `name` (as [`normalize_rename_name`] gives it): the refusal's
/// words otherwise.
pub fn validate_rename_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        Err(EMPTY)
    } else if name.chars().count() > CHANNEL_NAME_MAX {
        Err(HINT)
    } else if !name
        .chars()
        .all(|c| c == '-' || c == '_' || (c.is_alphanumeric() && !c.is_uppercase()))
    {
        Err(SPECIAL)
    } else {
        Ok(())
    }
}

/// The words for a refused `conversations.rename`.
pub(crate) fn rename_error(code: &str, name: &str) -> String {
    match code {
        "name_taken" => format!("{name} is already taken by a channel, username, or user group."),
        "invalid_name" | "invalid_name_specials" | "invalid_name_punctuation" => SPECIAL.into(),
        "invalid_name_maxlength" => HINT.into(),
        "invalid_name_required" => EMPTY.into(),
        _ => FAILED.into(),
    }
}
