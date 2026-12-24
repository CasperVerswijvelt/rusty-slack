//! Search queries: parsing the field's text, the query sent to Slack, result highlights and
//! a local matcher for demo search.

use chrono::{DateTime, Datelike, Days, NaiveDate, TimeZone, Utc};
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
    Before(NaiveDate),
    After(NaiveDate),
    On(NaiveDate),
    During(DateRange),
    /// Lowercase: link, file, reaction, pin.
    Has(String),
    IsThread,
}

/// Parses `q` with "today" read in the system zone.
pub fn parse(q: &str) -> SearchQuery {
    parse_at(
        q,
        Utc::now().with_timezone(&crate::system_tz()).date_naive(),
    )
}

/// Parses `q`; `today` anchors `today`, `yesterday` and a `during:` month without a year.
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
                _ if negate && matches!(key.as_str(), "before" | "after" | "on" | "during") => {
                    out.terms.push(Term::Word {
                        text: raw.into(),
                        negate: false,
                    });
                    continue;
                }
                "before" => date(value, today).map(Filter::Before),
                "after" => date(value, today).map(Filter::After),
                "on" => date(value, today).map(Filter::On),
                "during" => during(value, today).map(Filter::During),
                "has" if !negate => Some(Filter::Has(value.to_lowercase())),
                "is" if !negate && value.eq_ignore_ascii_case("thread") => Some(Filter::IsThread),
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

fn date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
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

fn during(s: &str, today: NaiveDate) -> Option<DateRange> {
    let s = s.to_lowercase();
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
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn word(t: &str, negate: bool) -> Term {
        Term::Word {
            text: t.into(),
            negate,
        }
    }
    fn q(s: &str) -> SearchQuery {
        parse_at(s, d(2026, 5, 10))
    }

    #[test]
    fn parse_modifiers_and_terms() {
        let r = q("hello in:#general from:@ann has:link is:thread world");
        assert_eq!(r.terms, vec![word("hello", false), word("world", false)]);
        assert_eq!(
            r.filters,
            vec![
                Filter::In {
                    name: "general".into(),
                    negate: false
                },
                Filter::From {
                    name: "ann".into(),
                    negate: false
                },
                Filter::Has("link".into()),
                Filter::IsThread,
            ]
        );
        let r = q("-in:#random -from:\"Ann Lee\" -before:2024-01-01");
        assert_eq!(
            r.filters,
            vec![
                Filter::In {
                    name: "random".into(),
                    negate: true
                },
                Filter::From {
                    name: "Ann Lee".into(),
                    negate: true
                },
            ]
        );
        assert_eq!(r.terms, vec![word("-before:2024-01-01", false)]);
    }

    #[test]
    fn parse_quoted_phrase_and_negation() {
        let r = q("\"hello world\" -spam -\"bad phrase\" ok");
        assert_eq!(
            r.terms,
            vec![
                Term::Phrase {
                    text: "hello world".into(),
                    negate: false
                },
                word("spam", true),
                Term::Phrase {
                    text: "bad phrase".into(),
                    negate: true
                },
                word("ok", false),
            ]
        );
        assert_eq!(q("-").terms, vec![word("-", false)]);
    }

    #[test]
    fn parse_dates_and_during() {
        let r = q("before:2024-03-01 after:yesterday on:today");
        assert_eq!(
            r.filters,
            vec![
                Filter::Before(d(2024, 3, 1)),
                Filter::After(d(2026, 5, 9)),
                Filter::On(d(2026, 5, 10)),
            ]
        );
        let during = |s: &str| match q(&format!("during:{s}")).filters.as_slice() {
            [Filter::During(r)] => Some((r.start, r.end)),
            _ => None,
        };
        assert_eq!(during("2024"), Some((d(2024, 1, 1), d(2025, 1, 1))));
        assert_eq!(during("2024-12"), Some((d(2024, 12, 1), d(2025, 1, 1))));
        assert_eq!(during("march"), Some((d(2026, 3, 1), d(2026, 4, 1))));
        assert_eq!(during("May"), Some((d(2026, 5, 1), d(2026, 6, 1))));
        assert_eq!(during("december"), Some((d(2025, 12, 1), d(2026, 1, 1))));
        assert_eq!(during("nonsense"), None);
    }

    #[test]
    fn unknown_modifier_stays_word() {
        let r = q("foo:bar before:soon in: has: is:done");
        assert!(r.filters.is_empty());
        assert_eq!(
            r.terms,
            vec![
                word("foo:bar", false),
                word("before:soon", false),
                word("in:", false),
                word("has:", false),
                word("is:done", false),
            ]
        );
    }

    #[test]
    fn api_query_resolves_from_to_user_id() {
        let resolve = |n: &str| (n == "ann").then(|| "U1".to_string());
        let r = q(
            "hi \"a b\" -x from:@ann -from:\"Bob B\" in:#dev during:2024-03 has:file is:thread on:2024-01-02",
        );
        assert_eq!(
            api_query(&r, &resolve),
            "from:<@U1> -from:\"Bob B\" in:#dev after:2024-02-29 before:2024-04-01 has:file is:thread on:2024-01-02 hi \"a b\" -x"
        );
        assert_eq!(api_query(&q("from:@zed"), &resolve), "from:@zed");
    }

    #[test]
    fn in_at_name_targets_a_dm() {
        let resolve = |n: &str| (n == "ann").then(|| "U1".to_string());
        let r = q("in:@ann -in:@zed in:#dev");
        assert_eq!(
            r.filters[0],
            Filter::In {
                name: "@ann".into(),
                negate: false
            }
        );
        assert_eq!(api_query(&r, &resolve), "in:<@U1> -in:@zed in:#dev");
        let base = LocalMsg {
            text: "x",
            channel_name: "D1",
            dm_partner: Some("Ann"),
            author_name: "Ann",
            author_id: "U1",
            ts: "1709335800.000100",
            in_thread: false,
            has_reaction: false,
            has_file: false,
            has_link: false,
            pinned: false,
        };
        let tz = chrono_tz::Europe::Brussels;
        assert!(matches_local(&q("in:@ann"), &base, tz));
        assert!(!matches_local(&q("in:@bob"), &base, tz));
        assert!(matches_local(&q("-in:@bob"), &base, tz));
        assert!(!matches_local(&q("in:#ann"), &base, tz));
    }

    #[test]
    fn quoted_name_after_sigil() {
        let r = q("in:@\"Ann Lee\" -from:@\"Bob B\" x");
        assert_eq!(
            r.filters,
            vec![
                Filter::In {
                    name: "@Ann Lee".into(),
                    negate: false
                },
                Filter::From {
                    name: "Bob B".into(),
                    negate: true
                },
            ]
        );
        let resolve = |n: &str| (n == "Ann Lee").then(|| "U1".to_string());
        assert_eq!(api_query(&r, &resolve), "in:<@U1> -from:\"Bob B\" x");
        assert_eq!(
            api_query(&r, &|_| None),
            "in:@\"Ann Lee\" -from:\"Bob B\" x"
        );
    }

    #[test]
    fn unknown_modifier_keeps_quoted_value() {
        let r = q("label:\"a b\" -foo:\"x y\"");
        assert_eq!(
            r.terms,
            vec![word("label:\"a b\"", false), word("foo:\"x y\"", true)]
        );
        assert_eq!(api_query(&r, &|_| None), "label:\"a b\" -foo:\"x y\"");
    }

    #[test]
    fn highlight_strips_markers_into_ranges() {
        let (t, r) = highlight("a \u{E000}foo\u{E001} b \u{E000}é\u{E001}\u{E000}x");
        assert_eq!(t, "a foo b éx");
        assert_eq!(r, vec![2..5, 8..10]);
        assert_eq!(&t[r[0].clone()], "foo");
        assert_eq!(highlight("plain"), ("plain".into(), vec![]));
    }

    #[test]
    fn matches_local_applies_each_filter() {
        let tz = chrono_tz::Europe::Brussels;
        // 2024-03-01 23:30 UTC is 00:30 on 03-02 in Brussels.
        let ts = "1709335800.000100";
        let base = LocalMsg {
            text: "Deploy the Thing",
            channel_name: "dev",
            dm_partner: None,
            author_name: "Ann",
            author_id: "U1",
            ts,
            in_thread: true,
            has_reaction: true,
            has_file: false,
            has_link: false,
            pinned: false,
        };
        let ok = |s: &str| matches_local(&q(s), &base, tz);
        assert!(ok(""));
        assert!(ok("deploy \"the thing\" -nope"));
        assert!(!ok("deploy -thing"));
        assert!(!ok("\"thing deploy\""));
        assert!(ok("in:#DEV") && !ok("in:#ops") && ok("-in:#ops") && !ok("-in:#dev"));
        assert!(ok("from:@ann") && ok("from:U1") && !ok("from:@bob") && ok("-from:@bob"));
        assert!(ok("on:2024-03-02") && !ok("on:2024-03-01"));
        assert!(ok("before:2024-03-03") && !ok("before:2024-03-02"));
        assert!(ok("after:2024-03-01") && !ok("after:2024-03-02"));
        assert!(ok("during:2024-03") && !ok("during:2024-02"));
        assert!(ok("has:reaction") && !ok("has:file") && !ok("has:link") && !ok("has:pin"));
        assert!(ok("is:thread"));
        let plain = LocalMsg {
            in_thread: false,
            has_file: true,
            pinned: true,
            ..base
        };
        assert!(!matches_local(&q("is:thread"), &plain, tz));
        assert!(matches_local(&q("has:file has:pin"), &plain, tz));
    }
}
