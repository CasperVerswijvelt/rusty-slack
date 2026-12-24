//! The search page's filters. The query text is the one source of truth: chips are read from
//! it, and a change edits only that modifier's tokens (`edit.rs`). What the pickers list is in
//! `options.rs`.

use crate::display::NameForm;
use crate::model::Users;
use crate::search::{DateRange, Filter, parse_at};
use crate::search_tabs::SearchTab;
use chrono::{Datelike, Days, NaiveDate};
use slack_store::ConversationRecord;

mod edit;
mod options;
#[cfg(test)]
mod tests;

pub use edit::set_filter;
pub(crate) use options::answer_people;
pub use options::{PeopleOptions, PickOption};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    From,
    In,
    Date,
    Has,
    /// The Channels tab's toggle: [`crate::Command::SearchOnlyMine`], not query text.
    OnlyMine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HasKind {
    Link,
    File,
    Reaction,
    Pin,
    /// `is:thread`.
    Thread,
}

impl HasKind {
    const ALL: [(HasKind, &str); 5] = [
        (HasKind::Link, "Link"),
        (HasKind::File, "File"),
        (HasKind::Reaction, "Reaction"),
        (HasKind::Pin, "Pin"),
        (HasKind::Thread, "In a thread"),
    ];

    fn filter(self) -> Filter {
        match self {
            HasKind::Link => Filter::Has("link".into()),
            HasKind::File => Filter::Has("file".into()),
            HasKind::Reaction => Filter::Has("reaction".into()),
            HasKind::Pin => Filter::Has("pin".into()),
            HasKind::Thread => Filter::IsThread,
        }
    }

    fn token(self) -> &'static str {
        match self {
            HasKind::Link => "has:link",
            HasKind::File => "has:file",
            HasKind::Reaction => "has:reaction",
            HasKind::Pin => "has:pin",
            HasKind::Thread => "is:thread",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateChoice {
    Any,
    Today,
    Yesterday,
    /// This many days, today included.
    LastDays(u32),
    On(NaiveDate),
    Before(NaiveDate),
    After(NaiveDate),
}

/// The presets the Date menu lists; "On", "Before" and "After" take a day.
const PRESETS: [(DateChoice, &str); 6] = [
    (DateChoice::Any, "Any time"),
    (DateChoice::Today, "Today"),
    (DateChoice::Yesterday, "Yesterday"),
    (DateChoice::LastDays(7), "Last 7 days"),
    (DateChoice::LastDays(30), "Last 30 days"),
    (DateChoice::LastDays(90), "Last 3 months"),
];

impl DateChoice {
    /// The filter it writes; `None` for any time.
    fn filter(self, today: NaiveDate) -> Option<Filter> {
        let back = |n: u32| today.checked_sub_days(Days::new(n.into()));
        match self {
            DateChoice::Any => None,
            DateChoice::Today => Some(Filter::On(today)),
            DateChoice::Yesterday => back(1).map(Filter::On),
            // `after:` leaves its own day out.
            DateChoice::LastDays(n) => back(n).map(Filter::After),
            DateChoice::On(d) => Some(Filter::On(d)),
            DateChoice::Before(d) => Some(Filter::Before(d)),
            DateChoice::After(d) => Some(Filter::After(d)),
        }
    }
}

/// What a chip change does to the query text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterEdit {
    /// The positive tokens of the kind become this one, at the place of the first.
    Pick(FilterKind, String),
    /// Drops one of two or more typed values, by its token.
    Remove(FilterKind, String),
    /// Drops every token of the kind, negated ones too.
    Clear(FilterKind),
    ClearAll,
    Date(DateChoice),
    ToggleHas(HasKind),
}

/// A line of the Has or Date menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterChoice {
    pub label: &'static str,
    pub checked: bool,
    pub edit: FilterEdit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterChip {
    pub kind: FilterKind,
    pub label: &'static str,
    /// What is set, as shown: "Ana", "#general, #random", "Not Ana".
    pub value: Option<String>,
    pub active: bool,
    /// The Has and Date menus; From and In list [`PickOption`]s instead.
    pub choices: Vec<FilterChoice>,
}

/// What names the people of a query.
pub(crate) struct Known<'a> {
    pub users: &'a Users,
    pub convs: &'a [ConversationRecord],
    pub form: NameForm,
    pub me: Option<&'a str>,
}

impl Known<'_> {
    /// The user `value` means, as the query sent to Slack resolves it.
    fn id(&self, value: &str) -> Option<String> {
        self.users.find_by_name(value).or_else(|| {
            let known = self.users.contains_key(value)
                || self
                    .convs
                    .iter()
                    .any(|c| c.dm_peer.as_deref() == Some(value));
            known.then(|| value.to_string())
        })
    }

    /// The shown name for a typed `value`; itself when it names nobody known.
    fn person(&self, value: &str) -> String {
        let user = self.id(value).and_then(|id| self.users.get(&id));
        match user {
            Some(u) => self.form.of(u).to_string(),
            None if value.eq_ignore_ascii_case("me") => "Me".into(),
            None => value.to_string(),
        }
    }
}

/// The chips of `tab` for `query`, the dates read and named as of `today`.
pub(crate) fn chips(
    query: &str,
    tab: SearchTab,
    only_mine: bool,
    known: &Known,
    today: NaiveDate,
) -> Vec<FilterChip> {
    let chip = |kind, label, value: Option<String>, choices| FilterChip {
        kind,
        label,
        active: value.is_some(),
        value,
        choices,
    };
    match tab {
        SearchTab::People => return Vec::new(),
        SearchTab::Channels => {
            return vec![FilterChip {
                kind: FilterKind::OnlyMine,
                label: "Only my channels",
                value: None,
                active: only_mine,
                choices: Vec::new(),
            }];
        }
        SearchTab::Messages | SearchTab::Files => {}
    }
    let filters = parse_at(query, today).filters;
    let (mut from, mut not_from, mut places, mut not_places) = (vec![], vec![], vec![], vec![]);
    for f in &filters {
        match f {
            Filter::From { name, negate } => {
                let list = if *negate { &mut not_from } else { &mut from };
                list.push(known.person(name));
            }
            Filter::In { name, negate } => {
                let list = if *negate {
                    &mut not_places
                } else {
                    &mut places
                };
                list.push(match name.strip_prefix('@') {
                    Some(user) => known.person(user),
                    None => format!("#{name}"),
                });
            }
            _ => {}
        }
    }
    let joined = |set: Vec<String>, not: Vec<String>| match (set.is_empty(), not.is_empty()) {
        (false, _) => Some(set.join(", ")),
        (true, false) => Some(format!("Not {}", not.join(", "))),
        (true, true) => None,
    };
    let dates: Vec<&Filter> = filters.iter().filter(|f| is_date(f)).collect();
    let date_choices = PRESETS.map(|(choice, label)| FilterChoice {
        label,
        checked: match choice.filter(today) {
            Some(f) => dates == [&f],
            None => dates.is_empty(),
        },
        edit: FilterEdit::Date(choice),
    });
    let has: Vec<&str> = filters
        .iter()
        .filter_map(|f| match f {
            Filter::Has(v) => Some(
                HasKind::ALL
                    .iter()
                    .find(|k| k.0.filter() == *f)
                    .map_or(v.as_str(), |k| k.1),
            ),
            Filter::IsThread => Some("In a thread"),
            _ => None,
        })
        .collect();
    let has_choices = HasKind::ALL.map(|(kind, label)| FilterChoice {
        label,
        checked: filters.contains(&kind.filter()),
        edit: FilterEdit::ToggleHas(kind),
    });
    let mut out = vec![
        chip(FilterKind::From, "From", joined(from, not_from), Vec::new()),
        chip(FilterKind::In, "In", joined(places, not_places), Vec::new()),
        chip(
            FilterKind::Date,
            "Date",
            date_label(&dates, today),
            date_choices.into(),
        ),
    ];
    // Files only show it when set, so results are never narrowed unseen.
    if tab == SearchTab::Messages || !has.is_empty() {
        let value = (!has.is_empty()).then(|| has.join(", "));
        out.push(chip(FilterKind::Has, "Has", value, has_choices.into()));
    }
    out
}

fn is_date(f: &Filter) -> bool {
    matches!(
        f,
        Filter::Before(_) | Filter::After(_) | Filter::On(_) | Filter::During(_)
    )
}

/// "17 Dec", with the year when it is not `today`'s.
fn day(d: NaiveDate, today: NaiveDate) -> String {
    if d.year() == today.year() {
        d.format("%-d %b").to_string()
    } else {
        d.format("%-d %b %Y").to_string()
    }
}

/// A preset's name only when the date is exactly its own as of `today`; `after:` with
/// `before:` is the range between them, both ends inside.
fn date_label(dates: &[&Filter], today: NaiveDate) -> Option<String> {
    if let [Filter::After(a), Filter::Before(b)] | [Filter::Before(b), Filter::After(a)] = dates
        && let (Some(first), Some(last)) = (a.succ_opt(), b.pred_opt())
    {
        return Some(if first == last {
            day(first, today)
        } else {
            format!("{} to {}", day(first, today), day(last, today))
        });
    }
    let one = |f: &&Filter| {
        let preset = PRESETS
            .iter()
            .find(|p| p.0.filter(today).as_ref() == Some(*f));
        if let Some((_, label)) = preset {
            return label.to_string();
        }
        match f {
            Filter::On(d) => format!("On {}", day(*d, today)),
            Filter::Before(d) => format!("Before {}", day(*d, today)),
            Filter::After(d) => format!("After {}", day(*d, today)),
            Filter::During(r) => during_label(r),
            _ => String::new(),
        }
    };
    (!dates.is_empty()).then(|| dates.iter().map(one).collect::<Vec<_>>().join(", "))
}

/// `during:` covers a year or a month.
fn during_label(r: &DateRange) -> String {
    if r.end.year() > r.start.year() && r.start.month() == 1 {
        r.start.year().to_string()
    } else {
        r.start.format("%B %Y").to_string()
    }
}
