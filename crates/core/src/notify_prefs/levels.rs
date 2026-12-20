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

/// The bell menu's three rows: the one a channel is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BellChoice {
    AllNewPosts,
    JustMentions,
    MuteAndHide,
}

impl BellChoice {
    pub const ALL: [BellChoice; 3] = [
        BellChoice::AllNewPosts,
        BellChoice::JustMentions,
        BellChoice::MuteAndHide,
    ];

    /// The row's label.
    pub fn label(self) -> &'static str {
        match self {
            BellChoice::AllNewPosts => "All new posts",
            BellChoice::JustMentions => "Just mentions",
            BellChoice::MuteAndHide => "Mute and hide",
        }
    }

    /// What picking this row sends. A level row first unmutes a muted or temporarily muted
    /// channel; Mute and hide mutes.
    pub fn commands(self, bell: &super::ChannelBell, channel: &str) -> Vec<crate::Command> {
        use crate::Command;
        let channel = channel.to_string();
        let level = match self {
            BellChoice::AllNewPosts => Level::Everything,
            BellChoice::JustMentions => Level::Mentions,
            BellChoice::MuteAndHide => {
                return vec![Command::SetMuted {
                    channel,
                    muted: true,
                }];
            }
        };
        let mut out = Vec::new();
        if bell.muted {
            out.push(Command::SetMuted {
                channel: channel.clone(),
                muted: false,
            });
        }
        if bell.temp_muted_until_label.is_some() {
            out.push(Command::TempMute {
                channel: channel.clone(),
                mute: crate::TempMuteFor::At(0),
            });
        }
        out.push(Command::SetChannelLevel { channel, level });
        out
    }
}
