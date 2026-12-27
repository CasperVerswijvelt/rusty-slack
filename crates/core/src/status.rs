//! Status (D8 to D11): Slack's presets, the clear-after math, and what a user's status shows
//! at a given time.

use crate::custom_emoji::CustomTarget;
use crate::display::HourClock;
use crate::mrkdwn::{EmojiRef, emoji_ref_with};
use crate::refused_forms::FormText;
use crate::saved::now_secs;
use crate::schedule::check_status_end;
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc, Weekday};
use chrono_tz::Tz;
use slack_store::UserRecord;

/// Most characters Slack takes for a status text.
pub const MAX_TEXT: usize = 100;

/// When a status ends (D9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearAfter {
    Never,
    Minutes30,
    Hour1,
    Hours4,
    /// Today at 23:59:59 local.
    Today,
    /// The coming Friday 23:59:59 local; on Saturday and Sunday, that Sunday 23:59:59.
    ThisWeek,
    /// A chosen end (unix seconds), or the one the status already has. Not in [`Self::ALL`].
    /// [`SelfStatus::end_label`] words the latter.
    At(i64),
}

impl ClearAfter {
    /// The options in menu order.
    pub const ALL: [ClearAfter; 6] = [
        ClearAfter::Never,
        ClearAfter::Minutes30,
        ClearAfter::Hour1,
        ClearAfter::Hours4,
        ClearAfter::Today,
        ClearAfter::ThisWeek,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ClearAfter::Never => "Don't clear",
            ClearAfter::Minutes30 => "30 minutes",
            ClearAfter::Hour1 => "1 hour",
            ClearAfter::Hours4 => "4 hours",
            ClearAfter::Today => "Today",
            ClearAfter::ThisWeek => "This week",
            ClearAfter::At(_) => "Current end",
        }
    }

    /// Itself, unless it is an end that has passed: then what to tell the person.
    pub fn still_ahead(self) -> Result<Self, &'static str> {
        if let ClearAfter::At(end) = self {
            check_status_end(end, now_secs(), true)?;
        }
        Ok(self)
    }

    /// How the cache keeps it; a chosen end is not kept.
    pub(crate) fn key(self) -> &'static str {
        match self {
            ClearAfter::Never | ClearAfter::At(_) => "never",
            ClearAfter::Minutes30 => "30m",
            ClearAfter::Hour1 => "1h",
            ClearAfter::Hours4 => "4h",
            ClearAfter::Today => "today",
            ClearAfter::ThisWeek => "week",
        }
    }

    /// The one [`Self::key`] names; anything unknown never clears.
    pub(crate) fn from_key(key: &str) -> Self {
        let mut all = Self::ALL.into_iter();
        all.find(|c| c.key() == key).unwrap_or(ClearAfter::Never)
    }
}

/// A status Slack offers by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    /// `:name:`.
    pub emoji: &'static str,
    pub text: &'static str,
    pub clear: ClearAfter,
}

/// Slack's default presets (D9); the workspace's own are not read.
pub fn presets() -> [Preset; 5] {
    let p = |emoji, text, clear| Preset { emoji, text, clear };
    [
        p(":calendar:", "In a meeting", ClearAfter::Hour1),
        p(":bus:", "Commuting", ClearAfter::Minutes30),
        p(":face_with_thermometer:", "Out sick", ClearAfter::Today),
        p(":palm_tree:", "Vacationing", ClearAfter::Never),
        p(":house_with_garden:", "Working remotely", ClearAfter::Today),
    ]
}

/// Unix seconds at which a status set at `now` ends; 0 never. Day rules use `now`'s zone.
pub fn expiration<Z: TimeZone>(clear: ClearAfter, now: DateTime<Z>) -> i64 {
    let after = |d: Duration| (now.clone() + d).timestamp();
    match clear {
        ClearAfter::Never => 0,
        ClearAfter::At(end) => end,
        ClearAfter::Minutes30 => after(Duration::minutes(30)),
        ClearAfter::Hour1 => after(Duration::hours(1)),
        ClearAfter::Hours4 => after(Duration::hours(4)),
        ClearAfter::Today => end_of_day(&now, 0),
        ClearAfter::ThisWeek => {
            let days = match now.weekday() {
                Weekday::Sat => 1,
                Weekday::Sun => 0,
                d => 4 - d.num_days_from_monday() as i64,
            };
            end_of_day(&now, days)
        }
    }
}

/// 23:59:59 local, `days` after `now`'s date.
fn end_of_day<Z: TimeZone>(now: &DateTime<Z>, days: i64) -> i64 {
    let date: NaiveDate = now.date_naive() + Duration::days(days);
    let local = date.and_hms_opt(23, 59, 59).expect("valid time");
    now.timezone()
        .from_local_datetime(&local)
        .latest()
        .map_or_else(|| now.timestamp() + 86_400 * (days + 1), |t| t.timestamp())
}

/// [`expiration`] at `at` (unix seconds) in the zone a user has: their IANA `tz`, else their
/// `tz_offset`, else `fallback`.
pub fn expiration_in(
    clear: ClearAfter,
    tz: Option<&str>,
    tz_offset: Option<i32>,
    fallback: Tz,
    at: i64,
) -> i64 {
    let utc = Utc.timestamp_opt(at, 0).single().unwrap_or_default();
    match zone(tz, tz_offset) {
        Some(Zone::Named(z)) => expiration(clear, utc.with_timezone(&z)),
        Some(Zone::Fixed(z)) => expiration(clear, utc.with_timezone(&z)),
        None => expiration(clear, utc.with_timezone(&fallback)),
    }
}

enum Zone {
    Named(Tz),
    Fixed(chrono::FixedOffset),
}

fn zone(tz: Option<&str>, tz_offset: Option<i32>) -> Option<Zone> {
    tz.and_then(|n| n.parse().ok())
        .map(Zone::Named)
        .or_else(|| Some(Zone::Fixed(chrono::FixedOffset::east_opt(tz_offset?)?)))
}

/// `u`'s zone: its IANA `tz`, else `tz_offset`, else `fallback`. A fixed offset is a `Tz`
/// only when whole hours, so [`expiration_in`] is the exact one for the offset case.
pub(crate) fn user_tz(u: &UserRecord, fallback: Tz) -> Tz {
    u.tz.as_deref()
        .and_then(|n| n.parse().ok())
        .or_else(|| {
            let hours = u.tz_offset? / 3600;
            // Etc/GMT+N is N hours west of UTC.
            format!("Etc/GMT{:+}", -hours).parse().ok()
        })
        .unwrap_or(fallback)
}

/// `u`'s wall clock at `now` in its zone (IANA `tz`, else `tz_offset`, else UTC).
pub(crate) fn local_clock(u: &UserRecord, now: i64, clock: HourClock) -> String {
    let utc = Utc.timestamp_opt(now, 0).single().unwrap_or_default();
    let t = match zone(u.tz.as_deref(), u.tz_offset) {
        Some(Zone::Named(z)) => utc.with_timezone(&z).time(),
        Some(Zone::Fixed(z)) => utc.with_timezone(&z).time(),
        None => utc.time(),
    };
    clock.padded(t.hour(), t.minute())
}

/// Moves [`crate::saved::now_secs`] ahead on this thread, for tests of timers that run on
/// paused tokio time. Never called in production.
#[doc(hidden)]
pub fn advance_test_clock(secs: i64) {
    crate::saved::CLOCK_SKEW.with(|c| c.set(c.get() + secs));
}

/// Whether a status with `expiration` shows at `now` (D10).
pub(crate) fn is_live(expiration: Option<i64>, now: i64) -> bool {
    expiration.is_none_or(|e| e == 0 || e > now)
}

/// The emoji of `u`'s status at `now`, none when it has none or has ended.
pub(crate) fn emoji_of(
    u: &UserRecord,
    now: i64,
    custom: impl FnOnce(&str) -> Option<CustomTarget>,
) -> Option<EmojiRef> {
    let name = u.status_emoji.as_deref()?.trim_matches(':');
    (!name.is_empty() && is_live(u.status_expiration, now)).then(|| emoji_ref_with(name, custom))
}

/// Someone's status beside their name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusChip {
    pub emoji: EmojiRef,
    /// What hovering it tells: "In a meeting · Until 15:30".
    pub label: String,
}

/// `u`'s status at `now` as the reader in `tz` sees it; none without an emoji, or ended.
pub(crate) fn chip(
    u: &UserRecord,
    now: i64,
    tz: Tz,
    clock: HourClock,
    custom: impl FnOnce(&str) -> Option<CustomTarget>,
) -> Option<StatusChip> {
    let emoji = emoji_of(u, now, custom)?;
    let until = until_of(u, now, tz, clock);
    let label = chip_label(u.status_text.as_deref().unwrap_or(""), &until, &emoji.name);
    Some(StatusChip { emoji, label })
}

/// [`until_label`] of `u`'s status; empty when it never ends.
pub(crate) fn until_of(u: &UserRecord, now: i64, tz: Tz, clock: HourClock) -> String {
    match u.status_expiration {
        Some(e) if e > 0 => until_label(e, now, tz, clock),
        _ => String::new(),
    }
}

/// The text and the end, what there is of them; else the emoji's `:name:`.
pub(crate) fn chip_label(text: &str, until: &str, emoji: &str) -> String {
    match (text.trim(), until) {
        ("", "") => format!(":{emoji}:"),
        ("", until) => until.into(),
        (text, "") => text.into(),
        (text, until) => format!("{text} \u{b7} {until}"),
    }
}

/// The signed-in user's status for the profile menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfStatus {
    pub emoji: Option<EmojiRef>,
    pub text: String,
    /// "Until 15:30", "Until Friday", "Until Dec 24"; empty when it never ends.
    pub until_label: String,
    /// All of it on one line, as [`StatusChip::label`].
    pub label: String,
    /// When it ends, unix seconds; `None` when it never ends. The status modal keeps it when
    /// the person edits without choosing a new clear-after.
    pub expires_at: Option<i64>,
    /// [`Self::expires_at`] as the clear-after select shows it: "Today at 15:15", "Friday at
    /// 15:15", "Dec 24 at 15:15"; empty when it never ends.
    pub end_label: String,
}

/// `u`'s status when it has an emoji or a text that has not ended at `now`, its end in `tz`,
/// the reader's zone.
pub(crate) fn self_status(
    u: &UserRecord,
    now: i64,
    tz: Tz,
    clock: HourClock,
    custom: impl FnOnce(&str) -> Option<CustomTarget>,
) -> Option<SelfStatus> {
    let text = u.status_text.clone().unwrap_or_default();
    let emoji = emoji_of(u, now, custom);
    if (emoji.is_none() && text.is_empty()) || !is_live(u.status_expiration, now) {
        return None;
    }
    let (until_label, end_label) = match u.status_expiration {
        Some(e) if e > 0 => (until_label(e, now, tz, clock), end_label(e, now, tz, clock)),
        _ => Default::default(),
    };
    let name = emoji.as_ref().map_or("", |e| &e.name);
    let label = chip_label(&text, &until_label, name);
    Some(SelfStatus {
        emoji,
        text,
        until_label,
        label,
        expires_at: u.status_expiration.filter(|e| *e > 0),
        end_label,
    })
}

/// What the status dialog held, for a refused save.
#[allow(clippy::too_many_arguments)]
pub(crate) fn typed_status(
    text: &str,
    emoji: &str,
    clear: ClearAfter,
    pause: bool,
    now: i64,
    tz: Tz,
    clock: HourClock,
    custom: impl FnOnce(&str) -> Option<CustomTarget>,
) -> FormText {
    let name = emoji.trim_matches(':');
    FormText::Status {
        text: text.into(),
        emoji: (!name.is_empty()).then(|| emoji_ref_with(name, custom)),
        clear,
        end_label: match clear {
            ClearAfter::At(end) => end_label(end, now, tz, clock),
            c => c.label().into(),
        },
        pause,
    }
}

fn at_in(t: i64, tz: Tz) -> DateTime<Tz> {
    Utc.timestamp_opt(t, 0)
        .single()
        .unwrap_or_default()
        .with_timezone(&tz)
}

/// "Today at 15:15", "Friday at 15:15", "Dec 24 at 15:15".
fn end_label(end: i64, now: i64, tz: Tz, clock: HourClock) -> String {
    let (end, now) = (at_in(end, tz), at_in(now, tz));
    let day = if end.date_naive() == now.date_naive() {
        "Today".to_string()
    } else if (end.date_naive() - now.date_naive()).num_days() < 7 {
        end.format("%A").to_string()
    } else {
        crate::day_chip::short_date(end.date_naive())
    };
    format!("{day} at {}", clock.padded(end.hour(), end.minute()))
}

fn until_label(end: i64, now: i64, tz: Tz, clock: HourClock) -> String {
    let (end, now) = (at_in(end, tz), at_in(now, tz));
    if end.date_naive() == now.date_naive() {
        format!("Until {}", clock.padded(end.hour(), end.minute()))
    } else if (end.date_naive() - now.date_naive()).num_days() < 7 {
        format!("Until {}", end.format("%A"))
    } else {
        format!("Until {}", crate::day_chip::short_date(end.date_naive()))
    }
}

/// What `users.profile.set` takes for a status: the text cut to [`MAX_TEXT`], the emoji as
/// `:name:`, and the web client's `:speech_balloon:` for a text without an emoji.
pub(crate) fn wire(text: &str, emoji: &str) -> (String, String) {
    let text: String = text.trim().chars().take(MAX_TEXT).collect();
    let mut emoji = crate::mrkdwn::emoji_code(emoji);
    if emoji.is_empty() && !text.is_empty() {
        emoji = ":speech_balloon:".into();
    }
    (text, emoji)
}
