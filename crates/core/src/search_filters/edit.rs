//! Changes to the query text: only the tokens of the changed filter move, every other byte
//! stays.

use super::{FilterEdit, FilterKind};
use crate::search::{Filter, parse_at, token_spans};
use chrono::NaiveDate;
use std::ops::Range;

/// A token of the query that is a filter. Words, quoted text and a modifier without a value
/// are none.
pub(super) struct Token {
    pub span: Range<usize>,
    pub kind: FilterKind,
    pub negate: bool,
    pub filter: Filter,
}

/// The filter tokens of `query`, each read on its own by the parser.
pub(super) fn filter_tokens(query: &str) -> Vec<Token> {
    token_spans(query)
        .into_iter()
        .filter_map(|span| {
            // Which filter a token is does not depend on the day.
            let filter = parse_at(&query[span.clone()], NaiveDate::default())
                .filters
                .pop()?;
            let (kind, negate) = match &filter {
                Filter::From { negate, .. } => (FilterKind::From, *negate),
                Filter::In { negate, .. } => (FilterKind::In, *negate),
                Filter::Has(_) | Filter::IsThread | Filter::IsSaved => (FilterKind::Has, false),
                Filter::With { .. } => (FilterKind::With, false),
                _ => (FilterKind::Date, false),
            };
            Some(Token {
                span,
                kind,
                negate,
                filter,
            })
        })
        .collect()
}

/// `query` after `edit`; `today` anchors the date presets.
pub fn set_filter(query: &str, edit: FilterEdit, today: NaiveDate) -> String {
    let tokens = filter_tokens(query);
    let spans = |keep: &dyn Fn(&Token) -> bool| -> Vec<Range<usize>> {
        let kept = tokens.iter().filter(|t| keep(t));
        kept.map(|t| t.span.clone()).collect()
    };
    match edit {
        FilterEdit::Pick(kind, token, names) => {
            let out = remove(
                query,
                &spans(&|t| t.kind == kind && t.negate && named(t, &names)),
            );
            let positive = filter_tokens(&out)
                .into_iter()
                .filter(|t| t.kind == kind && !t.negate);
            replace(&out, positive.map(|t| t.span).collect(), &token)
        }
        FilterEdit::Remove(kind, names) => remove(
            query,
            &spans(&|t| t.kind == kind && !t.negate && named(t, &names)),
        ),
        FilterEdit::Clear(kind) => remove(query, &spans(&|t| t.kind == kind)),
        FilterEdit::ClearAll => remove(query, &spans(&|_| true)),
        FilterEdit::Date(choice) => match choice.filter(today) {
            Some(f) => {
                let token = match f {
                    Filter::On(d) => format!("on:{d}"),
                    Filter::Before(d) => format!("before:{d}"),
                    Filter::After(d) => format!("after:{d}"),
                    _ => return query.into(),
                };
                replace(query, spans(&|t| t.kind == FilterKind::Date), &token)
            }
            None => remove(query, &spans(&|t| t.kind == FilterKind::Date)),
        },
        FilterEdit::SetHas(has, on) => {
            let set = spans(&|t| t.filter == has.filter());
            match on {
                false => remove(query, &set),
                true if set.is_empty() => append(query, has.token()),
                true => query.into(),
            }
        }
    }
}

/// Whether `t` names one of `names`, any case.
pub(super) fn named(t: &Token, names: &[String]) -> bool {
    match &t.filter {
        Filter::From { name, .. } | Filter::In { name, .. } => {
            names.iter().any(|n| n.eq_ignore_ascii_case(name))
        }
        _ => false,
    }
}

/// `token` in place of the first of `spans`, the others removed; appended without one.
fn replace(query: &str, spans: Vec<Range<usize>>, token: &str) -> String {
    match spans.split_first() {
        Some((first, rest)) => {
            // The rest comes later, so `first` still points at its token.
            let mut out = remove(query, rest);
            out.replace_range(first.clone(), token);
            out
        }
        None => append(query, token),
    }
}

/// `query` without `spans` (ascending), each with one space beside it.
fn remove(query: &str, spans: &[Range<usize>]) -> String {
    let mut out = query.to_string();
    for span in spans.iter().rev() {
        let (mut start, mut end) = (span.start, span.end);
        if let Some(c) = out[..start]
            .chars()
            .next_back()
            .filter(|c| c.is_whitespace())
        {
            start -= c.len_utf8();
        } else if let Some(c) = out[end..].chars().next().filter(|c| c.is_whitespace()) {
            end += c.len_utf8();
        }
        out.replace_range(start..end, "");
    }
    out
}

/// `token` at the end, or before a part whose quote never closes, which would swallow it.
fn append(query: &str, token: &str) -> String {
    if query.matches('"').count() % 2 == 1
        && let Some(open) = token_spans(query).pop()
    {
        let (head, tail) = query.split_at(open.start);
        return format!("{head}{token} {tail}");
    }
    let space = if query.is_empty() || query.ends_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    format!("{query}{space}{token}")
}
