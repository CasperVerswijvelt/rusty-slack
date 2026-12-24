//! Notification prefs (phase 8 T10a): the global and group DM levels, per channel levels and
//! temporary mutes, keywords and the sound, read leniently from `all_notifications_prefs`,
//! `highlight_words` and `mute_sounds` (D9). Mute itself stays in [`crate::model::Model::muted`].

mod dnd;
mod keywords;
mod levels;
mod schedule;
mod schedule_view;

pub(crate) use dnd::dnd_active;
pub use dnd::{
    DndMenu, DndState, PauseFor, PauseOption, TempMuteFor, TempMuteOption, pause_options,
    snooze_minutes,
};
pub use schedule::{DayMode, DaySchedule, Days, DndSchedule, SCHEDULE_DAYS, half_hours};
pub use schedule_view::{
    Choice, DayFrom, DayRowView, HoursView, ScheduleView, TimeSelect, time_label,
};

pub(crate) use keywords::span_hits;
pub use keywords::{keyword_ranges, parse_keywords};
pub use levels::{BellChoice, Level};

use crate::display::HourClock;
use crate::model::Model;
use levels::level_of;
use serde_json::{Map, Value};
use slack_store::ConversationKind;
use std::collections::HashMap;

/// One conversation's prefs from `all_notifications_prefs.channels`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelPrefs {
    /// `None`: the global level (or the group DM level) applies.
    pub desktop: Option<Level>,
    pub mobile: Option<Level>,
    /// "Temporarily mute" ends then (unix seconds).
    pub temp_mute_until: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyPrefs {
    /// `global.global_desktop`; mentions and DMs when unset.
    pub global: Level,
    /// `global.global_mpdm_desktop`: group DMs; every message when unset.
    pub mpdm: Level,
    /// `global.global_keywords`, else `highlight_words`.
    pub keywords: Vec<String>,
    pub mute_sounds: bool,
    /// `threads_everything`: replies in threads you follow notify. On when unset.
    pub followed_threads: bool,
    pub channels: HashMap<String, ChannelPrefs>,
    /// `None` while `all_notifications_prefs` has no `global_keywords`.
    global_keywords: Option<Vec<String>>,
    highlight_words: Vec<String>,
}

impl Default for NotifyPrefs {
    fn default() -> Self {
        NotifyPrefs {
            global: Level::Mentions,
            mpdm: Level::Everything,
            keywords: Vec::new(),
            mute_sounds: false,
            followed_threads: true,
            channels: HashMap::new(),
            global_keywords: None,
            highlight_words: Vec::new(),
        }
    }
}

/// A pref value as JSON: a string holding JSON is parsed.
fn json(v: &Value) -> Option<Value> {
    match v {
        Value::String(s) => serde_json::from_str(s).ok(),
        other => Some(other.clone()),
    }
}

/// `true`, `"true"`, `1` or `"1"` (and their false forms); anything else is `None`.
fn flag(v: Option<&Value>) -> Option<bool> {
    match v? {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_f64().map(|n| n != 0.0),
        Value::String(s) => match s.trim() {
            "true" | "1" => Some(true),
            "false" | "0" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// A unix time as a number or a numeric string; zero and below are `None`.
fn time(v: Option<&Value>) -> Option<i64> {
    let t = match v? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<f64>().ok().map(|f| f as i64),
        _ => None,
    }?;
    (t > 0).then_some(t)
}

impl NotifyPrefs {
    /// Prefs from a `users.prefs.get` answer (or boot's): the ones it lacks keep their defaults.
    pub fn from_prefs(prefs: &Map<String, Value>) -> Self {
        let mut p = NotifyPrefs::default();
        for (name, value) in prefs {
            p.apply(name, value);
        }
        p
    }

    /// Takes pref `name` (`all_notifications_prefs` whole, `highlight_words`, `mute_sounds`,
    /// `threads_everything`). Returns whether it is one of those and was readable; an unreadable value changes nothing.
    pub fn apply(&mut self, name: &str, value: &Value) -> bool {
        match name {
            "all_notifications_prefs" => {
                let Some(Value::Object(all)) = json(value) else {
                    return false;
                };
                let global = all.get("global");
                let g = |key: &str| global.and_then(|g| g.get(key));
                self.global = level_of(g("global_desktop")).unwrap_or(Level::Mentions);
                self.mpdm = level_of(g("global_mpdm_desktop")).unwrap_or(Level::Everything);
                self.global_keywords = g("global_keywords")
                    .and_then(Value::as_str)
                    .map(parse_keywords);
                self.channels = all
                    .get("channels")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                    .map(|(id, c)| {
                        let prefs = ChannelPrefs {
                            desktop: level_of(c.get("desktop")),
                            mobile: level_of(c.get("mobile")),
                            temp_mute_until: time(c.get("temp_mute_expiration_ts")),
                        };
                        (id.clone(), prefs)
                    })
                    .collect();
            }
            "highlight_words" => {
                let Some(words) = value.as_str() else {
                    return false;
                };
                self.highlight_words = parse_keywords(words);
            }
            "mute_sounds" => {
                let Some(mute) = flag(Some(value)) else {
                    return false;
                };
                self.mute_sounds = mute;
            }
            "threads_everything" => {
                let Some(on) = flag(Some(value)) else {
                    return false;
                };
                self.followed_threads = on;
            }
            _ => return false,
        }
        self.keywords = self
            .global_keywords
            .clone()
            .unwrap_or_else(|| self.highlight_words.clone());
        true
    }

    /// Sets `global_keywords` as a write of it does (`None`: back to `highlight_words`) and
    /// returns the previous value.
    pub(crate) fn replace_keywords(
        &mut self,
        keywords: Option<Vec<String>>,
    ) -> Option<Vec<String>> {
        let old = std::mem::replace(&mut self.global_keywords, keywords);
        self.keywords = self
            .global_keywords
            .clone()
            .unwrap_or_else(|| self.highlight_words.clone());
        old
    }

    /// The level of a conversation: its own, else the group DM level for a group DM, else the
    /// global level.
    pub fn level(&self, channel: &str, kind: ConversationKind) -> Level {
        self.channels
            .get(channel)
            .and_then(|c| c.desktop)
            .unwrap_or(match kind {
                ConversationKind::Mpim => self.mpdm,
                _ => self.global,
            })
    }

    /// The end of `channel`'s temporary mute while it lasts at `now`.
    pub fn temp_muted_until(&self, channel: &str, now: i64) -> Option<i64> {
        self.channels
            .get(channel)
            .and_then(|c| c.temp_mute_until)
            .filter(|t| *t > now)
    }

    pub fn temp_muted(&self, channel: &str, now: i64) -> bool {
        self.temp_muted_until(channel, now).is_some()
    }

    /// The system sound plays with a notification (D12).
    pub fn sound(&self) -> bool {
        !self.mute_sounds
    }
}

/// The channel bell: the conversation's level, mute and temporary mute.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelBell {
    /// The level in force: the conversation's own, else the global (or group DM) one.
    pub level: Level,
    /// "Mute and hide".
    pub muted: bool,
    /// "Muted until 14:30", "Muted until Friday at 09:00"; `None` unless temporarily muted.
    pub temp_muted_until_label: Option<String>,
    /// The "Temporarily mute" rows: 1 hour and Until tomorrow.
    pub temp_options: Vec<TempMuteOption>,
}

impl ChannelBell {
    /// The bell's current row: muted or temporarily muted is Mute and hide; Slack reads the
    /// `nothing` level as mentions.
    pub fn choice(&self) -> BellChoice {
        if self.muted || self.temp_muted_until_label.is_some() {
            return BellChoice::MuteAndHide;
        }
        match self.level {
            Level::Everything => BellChoice::AllNewPosts,
            Level::Mentions | Level::Nothing => BellChoice::JustMentions,
        }
    }
}

/// Preferences > Notifications.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotifyPane {
    pub global: Level,
    /// The keywords as the field shows them: "release, ship it".
    pub keywords_text: String,
    /// "Mute all sounds from Slack".
    pub mute_sounds: bool,
    /// The notification schedule (the defaults, off, until Slack's was read). The editor's
    /// times come from [`half_hours`], its custom rows' names from [`SCHEDULE_DAYS`].
    pub schedule: DndSchedule,
    /// The schedule section as drawn: labels, option rows and which are checked.
    pub schedule_view: ScheduleView,
}

/// "for 1 hour", "for 45 minutes" within two hours, else "until tomorrow".
fn temp_mute_phrase(now: i64, until: i64) -> String {
    let minutes = (until - now + 30) / 60;
    match minutes {
        1 => "for 1 minute".into(),
        60 => "for 1 hour".into(),
        120 => "for 2 hours".into(),
        2..=119 => format!("for {minutes} minutes"),
        _ => "until tomorrow".into(),
    }
}

fn until_label(until: i64, now: i64, tz: chrono_tz::Tz, clock: HourClock) -> String {
    use chrono::{TimeZone, Timelike};
    let at = |t: i64| {
        chrono::Utc
            .timestamp_opt(t, 0)
            .single()
            .unwrap_or_default()
            .with_timezone(&tz)
    };
    let (end, today) = (at(until), at(now).date_naive());
    let clock = clock.padded(end.hour(), end.minute());
    let days = (end.date_naive() - today).num_days();
    match days {
        0 => format!("Muted until {clock}"),
        1 => format!("Muted until tomorrow at {clock}"),
        2..7 => format!("Muted until {} at {clock}", end.format("%A")),
        _ => format!("Muted until {} at {clock}", end.format("%b %-d")),
    }
}

impl Model {
    /// The bell of `channel` at `now`.
    pub(crate) fn bell(&self, channel: &str, now: i64, tz: chrono_tz::Tz) -> ChannelBell {
        let kind = self
            .convs
            .iter()
            .find(|c| c.id == channel)
            .map_or(ConversationKind::Channel, |c| c.kind);
        let p = &self.notify;
        ChannelBell {
            level: p.level(channel, kind),
            muted: self.is_muted(channel),
            temp_muted_until_label: p
                .temp_muted_until(channel, now)
                .map(|t| until_label(t, now, tz, self.display.clock)),
            temp_options: [
                ("1 hour", TempMuteFor::OneHour),
                ("Until tomorrow", TempMuteFor::UntilTomorrow),
            ]
            .into_iter()
            .filter(|(_, k)| k.resolve(now, tz, self.dnd.schedule.as_ref()).is_some())
            .map(|(label, kind)| TempMuteOption {
                label: label.into(),
                kind,
            })
            .collect(),
        }
    }

    /// The toast after muting `channel` until `until`: "Muted for 1 hour: #random". The outcome comes first, so a long
    /// name is what a narrow toast cuts.
    pub(crate) fn temp_mute_toast(&self, channel: &str, now: i64, until: i64) -> String {
        let names = crate::model::Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            None,
            self.display,
        );
        let name = self
            .convs
            .iter()
            .find(|c| c.id == channel)
            .map_or_else(|| channel.to_string(), |c| crate::notify::title(c, &names));
        format!("Muted {}: {name}", temp_mute_phrase(now, until))
    }

    pub(crate) fn notify_pane(&self) -> NotifyPane {
        let schedule = self.dnd.schedule.clone().unwrap_or_default();
        NotifyPane {
            schedule_view: schedule.view(self.display.clock),
            global: self.notify.global,
            keywords_text: self.notify.keywords.join(", "),
            mute_sounds: self.notify.mute_sounds,
            schedule,
        }
    }

    /// Takes the notification prefs of a `users.prefs.get` answer, a `pref_change` or boot:
    /// levels, keywords and sound, the schedule, and the mute lists. Returns (prefs changed,
    /// mute lists changed). Bumps the generations of what changed, so an older boot does not
    /// overwrite it.
    pub(crate) fn take_notify_prefs(&mut self, prefs: &Map<String, Value>) -> (bool, bool) {
        let mut notify = self.notify.clone();
        let mut schedule = self.dnd.schedule.clone();
        let mut read = false;
        let mut muted = false;
        for (name, value) in prefs {
            read |= notify.apply(name, value);
            if name.starts_with("dnd_") {
                let mut s = schedule.clone().unwrap_or_default();
                if s.apply(name, value) {
                    schedule = Some(s);
                    read = true;
                }
            }
            if let Some(ids) = slack_api::muted_in_pref(name, value) {
                self.muted.insert(name.clone(), ids.into_iter().collect());
                muted = true;
            }
        }
        if read {
            self.notify_gen += 1;
        }
        if muted {
            self.mute_gen += 1;
        }
        let changed = notify != self.notify || schedule != self.dnd.schedule;
        self.notify = notify;
        self.dnd.schedule = schedule;
        (changed, muted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn until_labels() {
        let tz = chrono_tz::UTC;
        // 2026-05-17 10:00 UTC, a Sunday.
        let now = 1_779_012_000;
        assert_eq!(
            until_label(now + 3600, now, tz, crate::display::HourClock::TwentyFour),
            "Muted until 11:00"
        );
        assert_eq!(
            until_label(
                now + 23 * 3600,
                now,
                tz,
                crate::display::HourClock::TwentyFour
            ),
            "Muted until tomorrow at 09:00"
        );
        assert_eq!(
            until_label(
                now + 3 * 86_400,
                now,
                tz,
                crate::display::HourClock::TwentyFour
            ),
            "Muted until Wednesday at 10:00"
        );
        assert_eq!(
            until_label(
                now + 30 * 86_400,
                now,
                tz,
                crate::display::HourClock::TwentyFour
            ),
            "Muted until Jun 16 at 10:00"
        );
    }

    #[test]
    fn temp_mute_phrase_reads_naturally() {
        let p = |secs| temp_mute_phrase(0, secs);
        assert_eq!(p(60), "for 1 minute");
        assert_eq!(p(45 * 60), "for 45 minutes");
        assert_eq!(p(3600), "for 1 hour");
        assert_eq!(p(7200), "for 2 hours");
        assert_eq!(p(20 * 3600), "until tomorrow");
    }
}
