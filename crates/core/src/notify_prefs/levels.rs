//! Notification levels: Slack's values and the copy for each.

/// How much of a conversation notifies (D10: three levels).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Level {
    /// Every new message.
    Everything,
    /// Direct messages, mentions of you or your groups, broadcasts and keywords.
    #[default]
    Mentions,
    /// Nothing, direct messages included (D10).
    Nothing,
}

impl Level {
    /// Slack's value: `everything`, `mentions_dms` or `nothing`. Anything else (`default`, an
    /// unknown value) is `None`: the conversation follows the global level.
    pub fn parse(value: &str) -> Option<Level> {
        match value.trim().to_ascii_lowercase().as_str() {
            "everything" | "all" => Some(Level::Everything),
            "mentions_dms" | "mentions" => Some(Level::Mentions),
            "nothing" | "none" => Some(Level::Nothing),
            _ => None,
        }
    }

    /// The value Slack takes.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Everything => "everything",
            Level::Mentions => "mentions_dms",
            Level::Nothing => "nothing",
        }
    }

    /// The radio in Preferences > Notifications.
    pub fn pane_label(self) -> &'static str {
        match self {
            Level::Everything => "Everything",
            Level::Mentions => "Mentions and direct messages",
            Level::Nothing => "Nothing",
        }
    }

    /// The row in the channel bell menu.
    pub fn bell_label(self) -> &'static str {
        match self {
            Level::Everything => "All new posts",
            Level::Mentions => "Just mentions",
            Level::Nothing => "Nothing",
        }
    }
}

/// A pref's level: a string value, else `None`.
pub(super) fn level_of(v: Option<&serde_json::Value>) -> Option<Level> {
    Level::parse(v?.as_str()?)
}
