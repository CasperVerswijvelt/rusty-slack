//! What you tell others about yourself: your status, and away or active.

use super::serve::Ctx;
use super::{presence, status};
use crate::source::SlackSource;
use crate::status::ClearAfter;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// Sets your status (D8), at once, then on Slack; a refusal puts the old one back with a
    /// toast. `emoji` is a name with or without colons (`calendar`); text without an emoji gets
    /// `:speech_balloon:`, text is cut to 100 characters, empty text and emoji clear the status.
    /// `clear` is counted from now in your zone ([`crate::status::expiration`]); an end that has
    /// passed or is over a year away is refused with a toast. `pause` pauses notifications until
    /// that end, once Slack has the status. Without it, or without an end, the pause of an
    /// earlier status ends; one you started yourself stays.
    SetStatus {
        text: String,
        emoji: String,
        clear: ClearAfter,
        pause: bool,
    },
    /// Clears your status: sends empty text, emoji and expiration, then ends the pause it
    /// started.
    ClearStatus,
    /// Sets you as away, or as active: away only when idle. Shown at once, put back with a
    /// toast on a refusal; of quick changes the last one wins.
    SetPresence { away: bool },
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: Availability) {
    match cmd {
        Availability::SetStatus {
            text,
            emoji,
            clear,
            pause,
        } => drop(status::set(ctx, &text, &emoji, clear, pause)),
        Availability::ClearStatus => drop(status::set(ctx, "", "", ClearAfter::Never, false)),
        Availability::SetPresence { away } => presence::set_or_toast(ctx, away),
    }
}
