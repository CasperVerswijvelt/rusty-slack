//! Search queries: parsing the field's text, the query sent to Slack, result highlights and
//! a local matcher for demo search.

use chrono::{DateTime, Datelike, Days, Months, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use std::ops::Range;

/// Slack's highlight markers around a matched word in a search result.
const MARK_START: char = '\u{E000}';
const MARK_END: char = '\u{E001}';

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchQuery {
    pub terms: Vec<Term>,
    pub filters: Vec<Filter>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Term {
    Word { text: String, negate: bool },
    Phrase { text: String, negate: bool },
}

/// First day of the range, and the day after its last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRange {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    /// Channel name without `#`, or `@name` for a DM.
    In {
        name: String,
        negate: bool,
    },
    /// User name without `@`.
    From {
        name: String,
        negate: bool,
    },
    /// A person, by name without `@`: threads and direct messages with them.
    With {
        name: String,
    },
    Before(NaiveDate),
    After(NaiveDate),
    On(NaiveDate),
    During(DateRange),
    /// Lowercase: link, file, reaction, pin.
    Has(String),
    IsThread,
    IsSaved,
}

/// Parses `q` with "today" read in the system zone.
pub fn parse(q: &str) -> SearchQuery {
    parse_at(
        q,
        Utc::now().with_timezone(&crate::system_tz()).date_naive(),
    )
}

/// Parses `q`; `today` anchors `today`, `yesterday`, a `during:` month without a year and
/// periods such as `during:"this week"`.
pub fn parse_at(q: &str, today: NaiveDate) -> SearchQuery {
    let mut out = SearchQuery::default();
    for span in token_spans(q) {
        let raw = &q[span];
        let (negate, body) = match raw.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => (true, rest),
            _ => (false, raw),
        };
        if let Some(phrase) = body.strip_prefix('"') {
            let text = phrase.trim_end_matches('"').trim();
            if !text.is_empty() {
                out.terms.push(Term::Phrase {
                    text: text.into(),
                    negate,
                });
            }
            continue;
        }
        if let Some((key, value)) = body.split_once(':') {
            let value = value.trim_matches('"');
            let key = key.to_lowercase();
            // Quotes may follow the sigil: `from:@"Ann Lee"`.
            let after = |sigil| value.strip_prefix(sigil).map(|v| v.trim_matches('"'));
            let name = |sigil| after(sigil).unwrap_or(value).to_string();
            // `in:@name` is a DM target and keeps its sigil.
            let in_name = match after('@') {
                Some(user) => format!("@{user}"),
                // You, as `from:me`; `in:#me` stays a channel.
                None if value.eq_ignore_ascii_case("me") => format!("@{value}"),
                None => name('#'),
            };
            let filter = match key.as_str() {
                _ if value.is_empty() => None,
                "in" => Some(Filter::In {
                    name: in_name,
                    negate,
                }),
                "from" => Some(Filter::From {
                    name: name('@'),
                    negate,
                }),
                // Only `in:` and `from:` negate: `-before:x` stays a word.
                _ if negate
                    && matches!(key.as_str(), "with" | "before" | "after" | "on" | "during") =>
                {
                    out.terms.push(Term::Word {
                        text: raw.into(),
                        negate: false,
                    });
                    continue;
                }
                "with" => Some(Filter::With { name: name('@') }),
                "before" => date(value, today).map(Filter::Before),
                "after" => date(value, today).map(Filter::After),
                "on" => date(value, today).map(Filter::On),
                "during" => during(value, today).map(Filter::During),
                "has" if !negate => Some(Filter::Has(value.to_lowercase())),
                "is" if !negate && value.eq_ignore_ascii_case("thread") => Some(Filter::IsThread),
                "is" if !negate && value.eq_ignore_ascii_case("saved") => Some(Filter::IsSaved),
                _ => None,
            };
            if let Some(f) = filter {
                out.filters.push(f);
                continue;
            }
            out.terms.push(Term::Word {
                text: body.into(),
                negate,
            });
            continue;
        }
        out.terms.push(Term::Word {
            text: body.into(),
            negate,
        });
    }
    out
}

/// The byte ranges of the whitespace separated tokens; whitespace inside double quotes stays
/// in the token, so an unclosed quote runs to the end.
pub(crate) fn token_spans(q: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    let mut quoted = false;
    for (i, c) in q.char_indices() {
        if c == '"' {
            quoted = !quoted;
        }
        if c.is_whitespace() && !quoted {
            out.extend(start.take().map(|s| s..i));
        } else if start.is_none() {
            start = Some(i);
        }
    }
    out.extend(start.map(|s| s..q.len()));
    out
}

pub(crate) fn date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    match s.to_lowercase().as_str() {
        "today" => Some(today),
        "yesterday" => today.checked_sub_days(Days::new(1)),
        other => NaiveDate::parse_from_str(other, "%Y-%m-%d").ok(),
    }
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// "this week" (from Monday), "last month" and the like.
fn period(s: &str, today: NaiveDate) -> Option<DateRange> {
    let (which, unit) = s.split_once(' ')?;
    let back = match which {
        "this" => 0,
        "last" => 1,
        _ => return None,
    };
    let (start, len) = match unit {
        "week" => {
            let monday = today.checked_sub_days(Days::new(
                u64::from(today.weekday().num_days_from_monday()) + 7 * back,
            ))?;
            return Some(DateRange {
                start: monday,
                end: monday.checked_add_days(Days::new(7))?,
            });
        }
        "month" => (today.with_day(1)?, Months::new(1)),
        "year" => (today.with_ordinal(1)?, Months::new(12)),
        _ => return None,
    };
    let start = start.checked_sub_months(Months::new(len.as_u32() * back as u32))?;
    Some(DateRange {
        start,
        end: start.checked_add_months(len)?,
    })
}

pub(crate) fn during(s: &str, today: NaiveDate) -> Option<DateRange> {
    let s = s.to_lowercase();
    if let Some(range) = period(&s, today) {
        return Some(range);
    }
    let month = |y: i32, m: u32| {
        let start = NaiveDate::from_ymd_opt(y, m, 1)?;
        let end = if m == 12 {
            NaiveDate::from_ymd_opt(y + 1, 1, 1)?
        } else {
            NaiveDate::from_ymd_opt(y, m + 1, 1)?
        };
        Some(DateRange { start, end })
    };
    if s.len() == 4
        && let Ok(y) = s.parse::<i32>()
    {
        return Some(DateRange {
            start: NaiveDate::from_ymd_opt(y, 1, 1)?,
            end: NaiveDate::from_ymd_opt(y + 1, 1, 1)?,
        });
    }
    if let Some((y, m)) = s.split_once('-')
        && let (Ok(y), Ok(m)) = (y.parse::<i32>(), m.parse::<u32>())
        && y.to_string().len() == 4
    {
        return month(y, m);
    }
    let idx = MONTHS
        .iter()
        .position(|n| s.len() >= 3 && n.starts_with(s.as_str()))? as u32
        + 1;
    // Without a year: the latest such month that has begun.
    let year = if idx <= today.month() {
        today.year()
    } else {
        today.year() - 1
    };
    month(year, idx)
}

/// The query text for `search.messages`. `resolve_user` maps a typed name to a user id.
pub fn api_query(q: &SearchQuery, resolve_user: &dyn Fn(&str) -> Option<String>) -> String {
    let neg = |n: &bool| if *n { "-" } else { "" };
    let day = |d: &NaiveDate| d.format("%Y-%m-%d");
    let mut parts: Vec<String> = Vec::new();
    for f in &q.filters {
        parts.push(match f {
            Filter::In { name, negate } => match name.strip_prefix('@') {
                Some(user) => match resolve_user(user) {
                    Some(id) => format!("{}in:<@{id}>", neg(negate)),
                    None if user.contains(char::is_whitespace) => {
                        format!("{}in:@\"{user}\"", neg(negate))
                    }
                    None => format!("{}in:{name}", neg(negate)),
                },
                None => format!("{}in:#{name}", neg(negate)),
            },
            Filter::From { name, negate } => match resolve_user(name) {
                Some(id) => format!("{}from:<@{id}>", neg(negate)),
                None if name.contains(char::is_whitespace) => {
                    format!("{}from:\"{name}\"", neg(negate))
                }
                None => format!("{}from:@{name}", neg(negate)),
            },
            Filter::With { name } => match resolve_user(name) {
                Some(id) => format!("with:<@{id}>"),
                None if name.contains(char::is_whitespace) => format!("with:\"{name}\""),
                None => format!("with:@{name}"),
            },
            Filter::Before(d) => format!("before:{}", day(d)),
            Filter::After(d) => format!("after:{}", day(d)),
            Filter::On(d) => format!("on:{}", day(d)),
            // Both bounds are exclusive on Slack's side.
            Filter::During(r) => format!(
                "after:{} before:{}",
                day(&r.start.checked_sub_days(Days::new(1)).unwrap_or(r.start)),
                day(&r.end)
            ),
            Filter::Has(v) => format!("has:{v}"),
            Filter::IsThread => "is:thread".into(),
            Filter::IsSaved => "is:saved".into(),
        });
    }
    for t in &q.terms {
        parts.push(match t {
            Term::Word { text, negate } => format!("{}{text}", neg(negate)),
            Term::Phrase { text, negate } => format!("{}\"{text}\"", neg(negate)),
        });
    }
    parts.join(" ")
}

/// The words and phrases `q` looks for, without modifiers and negated terms: the query of a
/// search that has no operators.
pub(crate) fn plain_words(q: &SearchQuery) -> String {
    let words = q.terms.iter().filter_map(|t| match t {
        Term::Word { text, negate } | Term::Phrase { text, negate } => {
            (!negate).then_some(text.as_str())
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// `text` without Slack's highlight markers, and the byte ranges they enclosed.
pub fn highlight(text: &str) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    let mut ranges = Vec::new();
    let mut open = None;
    for c in text.chars() {
        match c {
            MARK_START => open = Some(out.len()),
            MARK_END => {
                if let Some(start) = open.take()
                    && start < out.len()
                {
                    ranges.push(start..out.len());
                }
            }
            c => out.push(c),
        }
    }
    (out, ranges)
}

/// A message as the local matcher sees it.
pub struct LocalMsg<'a> {
    pub text: &'a str,
    pub channel_name: &'a str,
    /// The other person when the message is in a DM.
    pub dm_partner: Option<&'a str>,
    pub author_name: &'a str,
    pub author_id: &'a str,
    pub ts: &'a str,
    pub in_thread: bool,
    pub has_reaction: bool,
    pub has_file: bool,
    pub has_link: bool,
    pub pinned: bool,
    pub saved: bool,
    /// The names and ids of the people in the thread or direct message the message is in.
    pub with: &'a [String],
}

/// Whether `m` satisfies every term and filter of `q`. Used by demo search; the day of
/// `m.ts` is read in `tz`.
pub fn matches_local(q: &SearchQuery, m: &LocalMsg, tz: Tz) -> bool {
    let text = m.text.to_lowercase();
    let terms = q.terms.iter().all(|t| match t {
        Term::Word { text: w, negate } | Term::Phrase { text: w, negate } => {
            text.contains(&w.to_lowercase()) != *negate
        }
    });
    let day = || -> Option<NaiveDate> {
        let secs: i64 = m.ts.split('.').next()?.parse().ok()?;
        let dt: DateTime<Tz> = tz.timestamp_opt(secs, 0).single()?;
        Some(dt.date_naive())
    };
    terms
        && q.filters.iter().all(|f| match f {
            Filter::In { name, negate } => {
                let hit = match name.strip_prefix('@') {
                    Some(user) => m.dm_partner.is_some_and(|p| p.eq_ignore_ascii_case(user)),
                    None => m.channel_name.eq_ignore_ascii_case(name),
                };
                hit != *negate
            }
            Filter::From { name, negate } => {
                (m.author_name.eq_ignore_ascii_case(name) || m.author_id == name) != *negate
            }
            Filter::With { name } => m.with.iter().any(|w| w.eq_ignore_ascii_case(name)),
            Filter::Before(d) => day().is_some_and(|x| x < *d),
            Filter::After(d) => day().is_some_and(|x| x > *d),
            Filter::On(d) => day().is_some_and(|x| x == *d),
            Filter::During(r) => day().is_some_and(|x| r.start <= x && x < r.end),
            Filter::Has(v) => match v.as_str() {
                "link" => m.has_link,
                "file" => m.has_file,
                "reaction" => m.has_reaction,
                "pin" => m.pinned,
                _ => false,
            },
            Filter::IsThread => m.in_thread,
            Filter::IsSaved => m.saved,
        })
}

#[cfg(test)]
mod tests;
