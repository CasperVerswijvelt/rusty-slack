//! Slack's date token, `<!date^ts^format^link|fallback>`, in your own zone and clock
//! (docs.slack.dev, "Formatting message text").

use crate::display::HourClock;
use crate::mrkdwn::{NameLookup, Span, TextStyle, unescape};
use crate::search_state::ordinal;
use chrono::{DateTime, Datelike, Months, TimeZone, Timelike};
use chrono_tz::Tz;

/// What a date is written with when it has no usable format and no fallback.
const PLAIN: &str = "{date} at {time}";

/// The span of the token `ts^format^link`, what follows `!date^`. `fallback` shows when the
/// time cannot be read or the format asks for something unknown.
pub(crate) fn span(
    token: &str,
    fallback: Option<&str>,
    names: &impl NameLookup,
    style: TextStyle,
) -> Span {
    let mut parts = token.splitn(3, '^');
    let ts = parts.next().unwrap_or_default();
    let format = parts.next().unwrap_or_default();
    let link = parts.next().map(unescape).filter(|l| !l.is_empty());
    let when = When::new(ts, names.zone(), names.now(), names.clock());
    let text = words(when, format, fallback);
    match link.filter(|url| crate::richtext::link_scheme_allowed(url)) {
        Some(url) => Span::Link {
            url,
            text: unescape(&text),
            style,
        },
        // Still escaped: the text it joins is unescaped as a whole.
        None => Span::Text { text, style },
    }
}

/// The words of a date: `format` filled in, else `fallback`, else the plain time.
fn words(when: Option<When>, format: &str, fallback: Option<&str>) -> String {
    let written = |format| when.as_ref().and_then(|w| w.write(format));
    written(format)
        .filter(|_| !format.is_empty())
        .or_else(|| fallback.map(str::to_string))
        .or_else(|| written(PLAIN))
        .unwrap_or_else(|| "unknown date".into())
}

/// The words of a `rich_text` `date` element, on one line; `None` for another element, or
/// one with neither a time nor a fallback.
pub(crate) fn element_words(
    element: &serde_json::Value,
    tz: Tz,
    now: i64,
    clock: HourClock,
) -> Option<String> {
    let field = |name: &str| element.get(name).and_then(serde_json::Value::as_str);
    if field("type") != Some("date") {
        return None;
    }
    let ts = element.get("timestamp").and_then(serde_json::Value::as_i64);
    let fallback = field("fallback").filter(|f| !f.trim().is_empty());
    let when = ts.and_then(|ts| When::new(&ts.to_string(), tz, now, clock));
    if when.is_none() && fallback.is_none() {
        return None;
    }
    let words = words(when, field("format").unwrap_or_default(), fallback);
    let words = words.replace(['\r', '\n'], " ");
    (!words.trim().is_empty()).then_some(words)
}

struct When {
    at: DateTime<Tz>,
    now: DateTime<Tz>,
    clock: HourClock,
}

impl When {
    fn new(ts: &str, tz: Tz, now: i64, clock: HourClock) -> Option<When> {
        let local = |secs| tz.timestamp_opt(secs, 0).single();
        Some(When {
            at: local(ts.parse().ok()?)?,
            now: local(now)?,
            clock,
        })
    }

    /// `format` with its tokens filled in; `None` when one is unknown.
    fn write(&self, format: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = format;
        while let Some(open) = rest.find('{') {
            let Some(len) = rest[open..].find('}') else {
                break;
            };
            out.push_str(&rest[..open]);
            out.push_str(&self.token(&rest[open + 1..open + len])?);
            rest = &rest[open + len + 1..];
        }
        out.push_str(rest);
        Some(out)
    }

    fn token(&self, name: &str) -> Option<String> {
        let (h, m, s) = (self.at.hour(), self.at.minute(), self.at.second());
        Some(match name {
            "date_num" => self.at.format("%Y-%m-%d").to_string(),
            "date" => self.day("%B "),
            "date_short" => self.short(),
            "date_long" => self.day("%A, %B "),
            "date_pretty" => self.near().unwrap_or_else(|| self.day("%B ")),
            "date_short_pretty" => self.near().unwrap_or_else(|| self.short()),
            "date_long_pretty" => self.near().unwrap_or_else(|| self.day("%A, %B ")),
            "time" => self.clock.padded(h, m),
            "time_secs" => self.clock.with_seconds(h, m, s),
            "ago" => ago(self.now.timestamp() - self.at.timestamp()),
            _ => return None,
        })
    }

    /// "Tuesday, February 18th, 2014", `head` being what comes before the day of the month.
    fn day(&self, head: &str) -> String {
        let d = self.at.day();
        let text = format!("{}{d}{}", self.at.format(head), ordinal(d));
        self.with_year(text)
    }

    /// "Feb 18, 2014".
    fn short(&self) -> String {
        self.with_year(crate::day_chip::short_date(self.at.date_naive()))
    }

    /// The year is left out within six months of now.
    fn with_year(&self, day: String) -> String {
        let (at, today) = (self.at.date_naive(), self.now.date_naive());
        let half = Months::new(6);
        let near = today.checked_sub_months(half).is_some_and(|d| d < at)
            && today.checked_add_months(half).is_some_and(|d| at < d);
        if near {
            day
        } else {
            format!("{day}, {}", self.at.year())
        }
    }

    fn near(&self) -> Option<String> {
        let days = self.at.date_naive() - self.now.date_naive();
        Some(match days.num_days() {
            -1 => "yesterday".into(),
            0 => "today".into(),
            1 => "tomorrow".into(),
            _ => return None,
        })
    }
}

/// "3 minutes ago", "in 2 days"; `secs` is how long ago.
fn ago(secs: i64) -> String {
    let past = secs >= 0;
    let secs = secs.unsigned_abs();
    let (n, unit) = match secs {
        0..60 => (0, ""),
        60..3600 => (secs / 60, "minute"),
        3600..86_400 => (secs / 3600, "hour"),
        86_400..2_592_000 => (secs / 86_400, "day"),
        2_592_000..31_536_000 => (secs / 2_592_000, "month"),
        _ => (secs / 31_536_000, "year"),
    };
    let amount = match n {
        0 => "less than a minute".into(),
        1 => format!("1 {unit}"),
        n => format!("{n} {unit}s"),
    };
    if past {
        format!("{amount} ago")
    } else {
        format!("in {amount}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mrkdwn::parse_mrkdwn;

    /// 2014-02-18 06:39:45 in Brussels, seen at `now`.
    const TS: i64 = 1_392_701_985;

    struct Seen {
        now: i64,
        clock: HourClock,
    }

    impl NameLookup for Seen {
        fn user(&self, _: &str) -> Option<String> {
            None
        }
        fn channel(&self, _: &str) -> Option<String> {
            None
        }
        fn zone(&self) -> Tz {
            chrono_tz::Europe::Brussels
        }
        fn now(&self) -> i64 {
            self.now
        }
        fn clock(&self) -> HourClock {
            self.clock
        }
    }

    const YEARS_LATER: i64 = TS + 4 * 365 * 86_400;

    fn read(format: &str, now: i64, clock: HourClock) -> String {
        let text = format!("<!date^{TS}^{format}|back up>");
        match &parse_mrkdwn(&text, &Seen { now, clock })[..] {
            [Span::Text { text, .. }] => text.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn each_token_in_a_zone() {
        for (format, want) in [
            ("{date_num}", "2014-02-18"),
            ("{date}", "February 18th, 2014"),
            ("{date_short}", "Feb 18, 2014"),
            ("{date_long}", "Tuesday, February 18th, 2014"),
            ("{date_pretty}", "February 18th, 2014"),
            ("{date_short_pretty}", "Feb 18, 2014"),
            ("{date_long_pretty}", "Tuesday, February 18th, 2014"),
            ("{time}", "06:39"),
            ("{time_secs}", "06:39:45"),
            ("{ago}", "4 years ago"),
            (
                "Posted {date_num} at {time} &amp; on",
                "Posted 2014-02-18 at 06:39 & on",
            ),
            ("an { alone", "an { alone"),
        ] {
            let got = read(format, YEARS_LATER, HourClock::TwentyFour);
            assert_eq!(got, want, "{format}");
        }
        assert_eq!(read("{time}", TS, HourClock::Twelve), "6:39 AM");
        assert_eq!(read("{time_secs}", TS, HourClock::Twelve), "6:39:45 AM");
    }

    #[test]
    fn the_year_goes_within_six_months_and_near_days_have_words() {
        let day = 86_400;
        let at = |format, now| read(format, now, HourClock::TwentyFour);
        assert_eq!(at("{date}", TS + 100 * day), "February 18th");
        assert_eq!(at("{date_short}", TS - 100 * day), "Feb 18");
        assert_eq!(at("{date}", TS + 200 * day), "February 18th, 2014");
        for format in ["{date_pretty}", "{date_short_pretty}", "{date_long_pretty}"] {
            assert_eq!(at(format, TS), "today", "{format}");
            assert_eq!(at(format, TS + day), "yesterday", "{format}");
            assert_eq!(at(format, TS - day), "tomorrow", "{format}");
        }
        assert_eq!(at("{date_pretty}", TS + 2 * day), "February 18th");
    }

    #[test]
    fn ago_counts_in_the_largest_unit() {
        for (secs, want) in [
            (5, "less than a minute ago"),
            (60, "1 minute ago"),
            (3 * 60, "3 minutes ago"),
            (4 * 3600, "4 hours ago"),
            (2 * 86_400, "2 days ago"),
            (65 * 86_400, "2 months ago"),
            (-120, "in 2 minutes"),
        ] {
            assert_eq!(ago(secs), want, "{secs}");
        }
    }

    #[test]
    fn what_cannot_be_written_shows_the_fallback_or_the_plain_time() {
        let names = Seen {
            now: YEARS_LATER,
            clock: HourClock::TwentyFour,
        };
        let shown = |raw: &str| match &parse_mrkdwn(raw, &names)[..] {
            [Span::Text { text, .. }] => text.clone(),
            other => panic!("{raw}: {other:?}"),
        };
        let plain = "February 18th, 2014 at 06:39";
        assert_eq!(shown(&format!("<!date^{TS}^{{moon}}|a &lt; b>")), "a < b");
        assert_eq!(shown("<!date^soon^{date}|later>"), "later");
        assert_eq!(shown("<!date^99999999999999^{date}|later>"), "later");
        assert_eq!(shown(&format!("<!date^{TS}^{{moon}}>")), plain);
        assert_eq!(shown(&format!("<!date^{TS}>")), plain);
        assert_eq!(shown("<!date^soon^{date}>"), "unknown date");
        assert_eq!(
            shown(&format!("on <!date^{TS}^{{date_num}}> ok")),
            "on 2014-02-18 ok"
        );
    }

    #[test]
    fn a_date_with_a_link_is_a_link() {
        let names = Seen {
            now: YEARS_LATER,
            clock: HourClock::TwentyFour,
        };
        let link = format!("<!date^{TS}^{{date_num}}^https://e.com/?a=1&amp;b=2|x>");
        assert_eq!(
            parse_mrkdwn(&link, &names),
            [Span::Link {
                url: "https://e.com/?a=1&b=2".into(),
                text: "2014-02-18".into(),
                style: TextStyle::default(),
            }]
        );
        let unsafe_link = format!("<!date^{TS}^{{date_num}}^javascript:alert(1)|x>");
        assert!(matches!(
            &parse_mrkdwn(&unsafe_link, &names)[..],
            [Span::Text { .. }]
        ));
    }
}
