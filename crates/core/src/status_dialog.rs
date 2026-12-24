//! What the Set status dialog draws: the suggestions, your recent statuses and the pause that
//! goes with a status.

use crate::display::HourClock;
use crate::model::Model;
use crate::mrkdwn::{EmojiRef, emoji_ref, emoji_ref_with};
use crate::saved::now_secs;
use crate::schedule::{Purpose, check_custom_now, custom_default_now, local, when_label};
use crate::status::{ClearAfter, expiration, is_live, presets};
use chrono::NaiveDate;
use chrono_tz::Tz;
use slack_store::StatusRecentRecord;
use std::sync::Arc;

/// Recent statuses kept.
const RECENTS: usize = 5;
/// How far the pause Slack reports may be from the one we started, in seconds.
const SAME_PAUSE: i64 = 5;
/// `dnd.setSnooze` takes whole minutes, so a pause outlasts its status by less than this.
const ROUNDING: i64 = 60;

/// A status one click fills in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusSuggestion {
    pub emoji: EmojiRef,
    pub text: String,
    pub clear: ClearAfter,
}

/// The dialog's data. What depends on the time is worked out when asked.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusDialog {
    /// Under "Recent", newest first, at most five.
    pub recents: Vec<StatusSuggestion>,
    /// Slack's defaults.
    pub suggestions: Vec<StatusSuggestion>,
    /// Your status has notifications paused: editing it opens with the pause ticked.
    pub paused_by_status: bool,
    /// Your Slack zone, which every date and time of the dialog is in.
    pub tz: Tz,
    clock: HourClock,
    /// The end your status has now.
    current_end: Option<i64>,
    /// A pause that is not the status's: "Notifications paused until 14:30", and its end
    /// (`None` without one).
    other_pause: Option<(String, Option<i64>)>,
}

impl Default for StatusDialog {
    fn default() -> Self {
        StatusDialog {
            recents: Vec::new(),
            suggestions: Vec::new(),
            paused_by_status: false,
            tz: Tz::UTC,
            clock: HourClock::default(),
            current_end: None,
            other_pause: None,
        }
    }
}

impl StatusDialog {
    /// Today in your zone.
    pub fn today(&self) -> NaiveDate {
        local(now_secs(), self.tz).date_naive()
    }

    /// Where "Choose date and time" starts: a date [`Self::custom_end`] reads, and a time.
    pub fn custom_default(&self) -> (String, (u32, u32)) {
        custom_default_now(Purpose::Remind, self.tz)
    }

    /// The end of a chosen date and time, or what is wrong with it: at least a minute and at
    /// most a year ahead.
    pub fn custom_end(&self, date: &str, time: (u32, u32)) -> Result<ClearAfter, &'static str> {
        check_custom_now(date, time, Purpose::Remind, self.tz).map(ClearAfter::At)
    }

    /// `clear` in words: "1 hour", "Current end" for the end the status has, else "Today at
    /// 13:00".
    pub fn clear_label(&self, clear: ClearAfter) -> String {
        match clear {
            ClearAfter::At(end) if self.current_end != Some(end) => {
                when_label(now_secs(), end, self.tz, self.clock)
            }
            c => c.label().into(),
        }
    }

    /// The pause that makes "Pause notifications" do nothing until `clear`, because it lasts at
    /// least as long: "Notifications paused until 14:30".
    pub fn pause_hint(&self, clear: ClearAfter) -> Option<&str> {
        let (label, until) = self.other_pause.as_ref()?;
        let end = expiration(clear, local(now_secs(), self.tz));
        (end > 0 && until.is_none_or(|u| u >= end)).then_some(label)
    }
}

/// What this app remembers of your statuses, in the cache too.
#[derive(Default)]
pub(crate) struct Kept {
    /// Newest first.
    pub recents: Vec<StatusRecentRecord>,
    /// The end of the pause your status started, as Slack gave it.
    pub pause: Option<i64>,
    /// Counts saves and clears: only the latest one changes the pause.
    pub generation: u64,
    /// Held while a save or clear changes the pause, so their calls go one after the other.
    pub turn: Arc<tokio::sync::Mutex<()>>,
}

/// What a saved status asks of the pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PauseStep {
    Start,
    End,
}

/// Puts the status just set in front. One of Slack's defaults is not kept. `kept_end`: it has
/// the end it had before, which says nothing about how long it takes the next time.
pub(crate) fn remember(
    recents: &mut Vec<StatusRecentRecord>,
    emoji: &str,
    text: &str,
    clear: ClearAfter,
    kept_end: bool,
) {
    if presets().iter().any(|p| p.emoji == emoji && p.text == text) {
        return;
    }
    let at = recents
        .iter()
        .position(|r| r.emoji == emoji && r.text == text);
    let old = at.map(|i| recents.remove(i).clear);
    recents.insert(
        0,
        StatusRecentRecord {
            emoji: emoji.into(),
            text: text.into(),
            clear: old
                .filter(|_| kept_end)
                .unwrap_or_else(|| clear.key().into()),
        },
    );
    recents.truncate(RECENTS);
}

impl Model {
    /// The pause at `now` is the one your status started. Until Slack said what is paused, the
    /// record alone counts.
    pub(crate) fn pause_is_ours(&self, now: i64) -> bool {
        let same = |end: i64| {
            let shown = self
                .dnd
                .snooze_until
                .filter(|_| !self.dnd.snooze_indefinite);
            shown.is_some_and(|t| (t - end).abs() <= SAME_PAUSE)
        };
        self.status_kept
            .pause
            .is_some_and(|end| end > now && (!self.dnd.known || same(end)))
    }

    /// What to do with the pause for a status that ends at `end` (`None`: it wants none).
    pub(crate) fn pause_step(&self, end: Option<i64>, now: i64) -> Option<PauseStep> {
        let ours = self.pause_is_ours(now);
        let Some(end) = end.filter(|e| *e > now) else {
            return ours.then_some(PauseStep::End);
        };
        let until = match ours {
            true => self.status_kept.pause,
            false => self.dnd.snooze_until,
        };
        let enough = if ours {
            until.is_some_and(|u| (-SAME_PAUSE..ROUNDING).contains(&(u - end)))
        } else {
            self.dnd.snooze_indefinite || until.is_some_and(|u| u >= end)
        };
        (!enough).then_some(PauseStep::Start)
    }

    pub(crate) fn status_dialog(&self, fallback: Tz) -> StatusDialog {
        let (now, tz) = (now_secs(), self.self_tz(fallback));
        let me = self.self_id.as_deref().and_then(|me| self.users.get(me));
        let ours = self.pause_is_ours(now);
        let current_end = me
            .and_then(|u| u.status_expiration)
            .filter(|e| *e > 0 && is_live(Some(*e), now));
        let label = self.dnd.paused_label(now, tz, self.display.clock);
        StatusDialog {
            recents: self
                .status_kept
                .recents
                .iter()
                .map(|r| StatusSuggestion {
                    emoji: emoji_ref_with(r.emoji.trim_matches(':'), |n| self.emoji.resolve(n)),
                    text: r.text.clone(),
                    clear: ClearAfter::from_key(&r.clear),
                })
                .collect(),
            suggestions: presets()
                .iter()
                .map(|p| StatusSuggestion {
                    emoji: emoji_ref(p.emoji.trim_matches(':')),
                    text: p.text.into(),
                    clear: p.clear,
                })
                .collect(),
            paused_by_status: ours && current_end.is_some(),
            tz,
            clock: self.display.clock,
            current_end,
            other_pause: label.filter(|_| !ours).map(|l| {
                let until = self.dnd.snooze_until;
                (l, until.filter(|_| !self.dnd.snooze_indefinite))
            }),
        }
    }
}

#[cfg(test)]
mod tests;
