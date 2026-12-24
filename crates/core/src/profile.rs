//! The profile popover's data (D12): who, their local time and status, and the DM to open.

use crate::media::MediaKey;
use crate::mrkdwn::{EmojiRef, emoji_ref_with};
use crate::status::{chip_label, local_clock, self_status};
use slack_api::Presence;
use slack_store::UserRecord;

/// What the profile popover shows of one user.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileView {
    pub user_id: String,
    /// Real name, else the shown name, else the id while the user is unknown (still loading).
    pub name: String,
    pub display_name: String,
    pub title: Option<String>,
    /// The 192 px picture, else the 72 px one.
    pub avatar: Option<MediaKey>,
    /// "10:42 local time", on the clock the message rows use, in the user's zone;
    /// empty while the zone is unknown.
    pub local_time_label: String,
    /// Emoji, text and "Until 15:30" (empty when it has no end); none when unset or ended.
    pub status: Option<(EmojiRef, String, String)>,
    /// What hovering the status emoji tells ([`crate::StatusChip::label`]); empty without one.
    pub status_label: String,
    pub presence: Option<Presence>,
    pub is_self: bool,
    /// The direct message with this user, when the sidebar has one.
    pub dm_channel: Option<String>,
}

/// The view of `id` at `now` (unix seconds) for a reader in `reader`. `u` is `None` for a user
/// not loaded yet. Presence, `is_self` and the DM are the caller's to fill in.
pub(crate) fn build(
    id: &str,
    u: Option<&UserRecord>,
    now: i64,
    reader: chrono_tz::Tz,
    clock: crate::display::HourClock,
    custom: impl Fn(&str) -> Option<crate::custom_emoji::CustomTarget>,
) -> ProfileView {
    let mut view = ProfileView {
        user_id: id.into(),
        name: id.into(),
        display_name: String::new(),
        title: None,
        avatar: None,
        local_time_label: String::new(),
        status: None,
        status_label: String::new(),
        presence: None,
        is_self: false,
        dm_channel: None,
    };
    let Some(u) = u else {
        return view;
    };
    if let Some(name) = [&u.real_name, &u.display_name, &u.name]
        .into_iter()
        .find(|s| !s.is_empty())
    {
        view.name = name.clone();
    }
    view.display_name = u.display_name.clone();
    view.title = u.title.clone().filter(|t| !t.is_empty());
    view.avatar = u
        .image_192
        .clone()
        .or_else(|| u.avatar_url.clone())
        .map(MediaKey);
    if u.tz.is_some() || u.tz_offset.is_some() {
        view.local_time_label = format!("{} local time", local_clock(u, now, clock));
    }
    view.status = self_status(u, now, reader, clock, &custom).map(|s| {
        // Slack gives a text without an emoji the speech balloon.
        let emoji = s
            .emoji
            .unwrap_or_else(|| emoji_ref_with("speech_balloon", &custom));
        (emoji, s.text, s.until_label)
    });
    if let Some((emoji, text, until)) = &view.status {
        view.status_label = chip_label(text, until, emoji);
    }
    view
}
