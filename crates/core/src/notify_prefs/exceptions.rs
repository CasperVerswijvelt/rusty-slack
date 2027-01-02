//! Preferences > Notifications, "Exceptions to the defaults": the conversations with a level of
//! their own, or muted. The row's toggles write what the bell menu writes.

use super::{BellChoice, ChannelBell, Level};
use crate::Command;
use crate::media::MediaKey;
use crate::model::Model;
use crate::mrkdwn::NameLookup;
use crate::view::ChannelKind;
use crate::view_sidebar::channel_row;
use slack_store::ConversationKind;

/// One conversation that differs from the defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExceptionRow {
    pub id: String,
    /// As the sidebar writes it.
    pub name: String,
    pub kind: ChannelKind,
    pub avatar: Option<MediaKey>,
    /// What its tile says while it has no picture.
    pub tile: String,
    /// What the bell shows: level, mute and temporary mute.
    pub bell: ChannelBell,
    /// The default level for its kind.
    default: Level,
    /// It has a level of its own that notifies differently from the default.
    own_level: bool,
}

impl ExceptionRow {
    /// What a press on the toggle `choice` sends: nothing for the pressed one.
    pub fn choose(&self, choice: BellChoice) -> Vec<Command> {
        if choice == self.bell.choice() {
            return Vec::new();
        }
        let mut out = choice.commands(&self.bell, &self.id);
        // The level before the unmute, so a row that stays is listed all along.
        if matches!(out.last(), Some(Command::SetChannelLevel { .. })) {
            out.rotate_right(1);
        }
        out
    }

    /// Whether the row goes once `choice` is taken: the default level, and not muted.
    pub fn leaves_on(&self, choice: BellChoice) -> bool {
        let level = match choice {
            BellChoice::AllNewPosts => Level::Everything,
            BellChoice::JustMentions => Level::Mentions,
            BellChoice::MuteAndHide => return false,
        };
        choice != self.bell.choice() && level == self.default
    }

    /// Whether "Reset to default" can reach the default: a default of Nothing cannot be
    /// written for one conversation.
    pub fn can_reset(&self) -> bool {
        !(self.own_level && self.default == Level::Nothing)
    }

    /// "Reset to default": mute and temporary mute off, and the default level where its own
    /// differs. Nothing where [`Self::can_reset`] says no.
    pub fn reset(&self) -> Vec<Command> {
        if !self.can_reset() {
            return Vec::new();
        }
        let channel = self.id.clone();
        let mut out = Vec::new();
        if self.bell.muted {
            out.push(Command::SetMuted {
                channel: channel.clone(),
                muted: false,
            });
        }
        if self.bell.temp_muted_until_label.is_some() {
            out.push(Command::TempMute {
                channel: channel.clone(),
                mute: crate::TempMuteFor::At(0),
            });
        }
        if self.own_level {
            out.push(Command::SetChannelLevel {
                channel,
                level: self.default,
            });
        }
        out
    }
}

impl Model {
    /// The conversations known here that are muted (also for a time) or whose level differs
    /// from the default for their kind: channels first, then direct messages, each by name.
    pub(crate) fn notify_exceptions(
        &self,
        names: &impl NameLookup,
        now: i64,
        tz: chrono_tz::Tz,
    ) -> Vec<ExceptionRow> {
        let p = &self.notify;
        let mut rows: Vec<ExceptionRow> = self
            .convs
            .iter()
            .filter_map(|c| {
                let default = match c.kind {
                    ConversationKind::Mpim => p.mpdm,
                    _ => p.global,
                };
                // Slack reads a conversation's own `nothing` as mentions.
                let own_level = p
                    .channels
                    .get(&c.id)
                    .and_then(|c| c.desktop)
                    .is_some_and(|l| match l {
                        Level::Nothing => Level::Mentions != default,
                        l => l != default,
                    });
                let silenced = self.is_muted(&c.id) || p.temp_muted(&c.id, now);
                if !own_level && !silenced {
                    return None;
                }
                let row = channel_row(c, names);
                Some(ExceptionRow {
                    tile: row.tile_label(),
                    id: row.id,
                    name: row.name,
                    kind: row.kind,
                    avatar: row.avatar,
                    bell: self.bell_of(&c.id, c.kind, now, tz),
                    default,
                    own_level,
                })
            })
            .collect();
        rows.sort_by_cached_key(|r| {
            let direct = matches!(r.kind, ChannelKind::Im | ChannelKind::Mpim);
            (direct, r.name.to_lowercase(), r.id.clone())
        });
        rows
    }
}

#[cfg(test)]
mod tests;
