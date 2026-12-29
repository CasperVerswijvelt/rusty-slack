//! The line above the message box of a one-to-one DM: the other person is away, paused their
//! notifications, or has a status that ends. Reading the pause is `sync/dm_notice.rs`.

use crate::display::HourClock;
use crate::model::{Model, Names, Seqs};
use crate::mrkdwn::{EmojiRef, NameLookup};
use crate::notify_prefs::{pause_end, snooze_of};
use crate::status::{chip_label, emoji_of, until_of};
use chrono_tz::Tz;
use slack_api::DndInfo;
use slack_store::{ConversationKind, UserRecord};

/// The status emoji that say someone is away, and the words for one without a text.
const AWAY: [(&str, &str); 3] = [
    ("palm_tree", "Vacationing"),
    ("face_with_thermometer", "Out sick"),
    ("no_entry", "Out of office"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DmNotice {
    pub icon: NoticeIcon,
    /// All of it on one line: "Mia: Vacationing · Until Friday".
    pub text: String,
    pub about: NoticeId,
}

/// What a notice is about. The words of one change at midnight, with the clock or with the form
/// of names; this does not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeId {
    Status {
        emoji: String,
        text: String,
        end: Option<i64>,
    },
    /// Until when, if that is known.
    Paused(Option<i64>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeIcon {
    /// The emoji of their status.
    Status(EmojiRef),
    /// Their notifications are paused.
    Paused,
}

/// The one-to-one DM on screen and what Slack said of the other person's pause.
#[derive(Debug, Default)]
pub(crate) struct DmPause {
    /// (conversation, person); `None` while no such DM is open.
    open: Option<(String, String)>,
    info: Option<DndInfo>,
    /// The last read, event or departure: an answer asked for before it is dropped.
    generation: u64,
    /// The last read failed.
    failed: bool,
}

/// A read of a person's pause, as it was asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub user: String,
    generation: u64,
}

impl DmPause {
    /// `open` is on screen now. What to read, unless it was already.
    fn opened(&mut self, open: Option<(String, String)>, seqs: &mut Seqs) -> Option<Ask> {
        if self.open == open {
            return None;
        }
        self.left(seqs);
        self.open = open;
        self.ask(seqs)
    }

    /// The DM on screen closed.
    pub fn left(&mut self, seqs: &mut Seqs) {
        self.open = None;
        self.info = None;
        self.generation = seqs.next();
    }

    /// The gateway connected, `again` or for the first time. What to read: a change was missed
    /// while it was down, so nothing the first time, unless the read failed.
    pub fn connected(&mut self, again: bool, seqs: &mut Seqs) -> Option<Ask> {
        if again || self.failed {
            self.ask(seqs)
        } else {
            None
        }
    }

    fn ask(&mut self, seqs: &mut Seqs) -> Option<Ask> {
        let user = self.open.as_ref()?.1.clone();
        self.generation = seqs.next();
        self.failed = false;
        let generation = self.generation;
        Some(Ask { user, generation })
    }

    /// The answer to `ask`, `None` for a failed one. Whether anything changed.
    pub fn answered(&mut self, ask: &Ask, info: Option<DndInfo>) -> bool {
        if ask.generation != self.generation {
            return false;
        }
        self.failed = info.is_none();
        self.set(info)
    }

    /// `dnd_updated_user`: newer than any read on its way. Whether anything changed.
    pub fn heard(&mut self, user: &str, info: DndInfo, seqs: &mut Seqs) -> bool {
        if self.open.as_ref().is_none_or(|o| o.1 != user) {
            return false;
        }
        self.generation = seqs.next();
        self.set(Some(info))
    }

    fn set(&mut self, info: Option<DndInfo>) -> bool {
        let changed = self.info != info;
        self.info = info;
        changed
    }

    /// The soonest time after `now` at which a pause starts or ends.
    pub fn next_change(&self, now: i64) -> Option<i64> {
        let i = self.info.as_ref()?;
        let window = [i.next_start, i.next_end];
        let window = window.into_iter().flatten().filter(|_| i.dnd_enabled);
        let ends = snooze_of(i).0.into_iter().chain(window);
        ends.filter(|t| *t > now).min()
    }

    /// Whether notifications are paused at `now`, and until when if that is known.
    fn paused(&self, now: i64) -> Option<Option<i64>> {
        let i = self.info.as_ref()?;
        let (end, on) = snooze_of(i);
        if on || i.snooze_enabled && i.snooze_indefinite {
            return Some(None);
        }
        let window = match (i.dnd_enabled, i.next_start, i.next_end) {
            (true, Some(start), Some(end)) if start <= now => Some(end),
            _ => None,
        };
        // Both hold them: until the last one ends.
        end.max(window).filter(|t| *t > now).map(Some)
    }
}

impl Model {
    /// The conversation on screen changed, or is the one it was. The pause to read, if any.
    pub(crate) fn follow_dm(&mut self) -> Option<Ask> {
        let open = self.notice_dm().map(|(c, u)| (c.into(), u.into()));
        self.open.dm_pause.opened(open, &mut self.seqs)
    }

    /// The conversation on screen and the other person, when it is a DM with one person (not
    /// you, an app or a deactivated account) you can write in.
    fn notice_dm(&self) -> Option<(&str, &str)> {
        let c = self.details_conv(self.open.selected.as_deref()?)?;
        let peer = c.dm_peer.as_deref()?;
        let person = c.kind == ConversationKind::Im
            && self.self_id.as_deref() != Some(peer)
            && !self.is_app(peer)
            && !self.users.get(peer).is_some_and(|u| u.deleted);
        (person && !self.refuses_sends(&c.id)).then_some((c.id.as_str(), peer))
    }

    /// The notice at `now` for the reader in `tz`: away first, then a pause, then any other
    /// status with an end.
    pub(crate) fn dm_notice(&self, names: &Names, now: i64, tz: Tz) -> Option<DmNotice> {
        let (channel, peer) = self.notice_dm()?;
        let name = names.user(peer)?;
        let clock = self.display.clock;
        let user = self.users.get(peer);
        let status = |away| {
            let (emoji, label) =
                status_line(user?, away, now, tz, clock, |n| self.emoji.resolve(n))?;
            Some(DmNotice {
                about: NoticeId::Status {
                    emoji: emoji.name.clone(),
                    text: user?.status_text.clone().unwrap_or_default(),
                    end: user?.status_expiration.filter(|e| *e > 0),
                },
                icon: NoticeIcon::Status(emoji),
                text: format!("{name}: {label}"),
            })
        };
        let followed = (self.open.dm_pause.open.as_ref()).is_some_and(|o| o.0 == channel);
        let pause = || {
            let end = self.open.dm_pause.paused(now).filter(|_| followed)?;
            let until = end.map(|t| format!(" until {}", pause_end(t, now, tz, clock)));
            Some(DmNotice {
                about: NoticeId::Paused(end),
                icon: NoticeIcon::Paused,
                text: format!(
                    "{name} has paused notifications{}",
                    until.unwrap_or_default()
                ),
            })
        };
        status(true).or_else(pause).or_else(|| status(false))
    }
}

/// The emoji and words of `u`'s live status when it says they are away (`away`), else when it
/// is another one with an end.
fn status_line(
    u: &UserRecord,
    away: bool,
    now: i64,
    tz: Tz,
    clock: HourClock,
    custom: impl FnOnce(&str) -> Option<crate::CustomTarget>,
) -> Option<(EmojiRef, String)> {
    let emoji = emoji_of(u, now, custom)?;
    let words = AWAY.iter().find(|a| a.0 == emoji.name).map(|a| a.1);
    let until = until_of(u, now, tz, clock);
    if words.is_some() != away || (!away && until.is_empty()) {
        return None;
    }
    let text = u.status_text.as_deref().unwrap_or_default().trim();
    let text = if text.is_empty() {
        words.unwrap_or_default()
    } else {
        text
    };
    let label = chip_label(text, &until, &emoji.name);
    Some((emoji, label))
}
