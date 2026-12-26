//! The search page's filters. The query text is the one source of truth: chips are read from
//! it, and a change edits only that modifier's tokens (`edit.rs`). What the pickers list is in
//! `options.rs`.

use crate::day_chip::short_date_from;
use crate::display::NameForm;
use crate::model::{Model, Users};
use crate::search::{DateRange, Filter, parse_at};
use crate::search_state::Pins;
use crate::search_tabs::SearchTab;
use chrono::{Datelike, Days, Months, NaiveDate};
use slack_store::{ConversationRecord, UserRecord};

mod edit;
mod options;
#[cfg(test)]
mod tests;

pub use edit::set_filter;
pub(crate) use options::answer_people;
pub use options::{DmPerson, PeopleOptions, PersonOption, PickOption};
pub(crate) use options::{people_list, person_option};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    From,
    In,
    Date,
    Has,
    /// `with:`, which has no chip.
    With,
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
    /// `is:saved`.
    Saved,
}

impl HasKind {
    const ALL: [(HasKind, &str); 6] = [
        (HasKind::Link, "Link"),
        (HasKind::File, "File"),
        (HasKind::Reaction, "Reaction"),
        (HasKind::Pin, "Pin"),
        (HasKind::Thread, "In a thread"),
        (HasKind::Saved, "Saved"),
    ];

    fn filter(self) -> Filter {
        match self {
            HasKind::Link => Filter::Has("link".into()),
            HasKind::File => Filter::Has("file".into()),
            HasKind::Reaction => Filter::Has("reaction".into()),
            HasKind::Pin => Filter::Has("pin".into()),
            HasKind::Thread => Filter::IsThread,
            HasKind::Saved => Filter::IsSaved,
        }
    }

    fn token(self) -> &'static str {
        match self {
            HasKind::Link => "has:link",
            HasKind::File => "has:file",
            HasKind::Reaction => "has:reaction",
            HasKind::Pin => "has:pin",
            HasKind::Thread => "is:thread",
            HasKind::Saved => "is:saved",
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

    /// The latest day the calendar offers for this choice: nothing is after today.
    pub fn latest_day(self, today: NaiveDate) -> NaiveDate {
        match self {
            DateChoice::After(_) => today.pred_opt().unwrap_or(today),
            _ => today,
        }
    }
}

/// What a chip change does to the query text. It says the result wanted, not a toggle: the
/// text it applies to may be a draft that differs from the query the controls show. `names`
/// are every way the query may name one person or place, as the parser reads it (any case).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterEdit {
    /// The positive tokens of the kind become this one, at the place of the first; a negation
    /// of one of the `names` goes too.
    Pick(FilterKind, String, Vec<String>),
    /// Drops the positive tokens naming one of these.
    Remove(FilterKind, Vec<String>),
    /// Drops every token of the kind, negated ones too.
    Clear(FilterKind),
    ClearAll,
    Date(DateChoice),
    SetHas(HasKind, bool),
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

/// What names the people of a query. The one resolver: the query sent to Slack, the chips
/// and the pickers' checked rows all read it.
pub(crate) struct Known<'a> {
    pub users: &'a Users,
    pub convs: &'a [ConversationRecord],
    pub form: NameForm,
    pub me: Option<&'a str>,
    /// The cached users not necessarily loaded; empty until a picker read them.
    pub cached: &'a [UserRecord],
    /// What names meant in the open search.
    pub pins: Option<&'a Pins>,
}

impl<'a> Known<'a> {
    pub fn of(m: &'a Model) -> Known<'a> {
        Known {
            users: &m.users,
            convs: &m.convs,
            form: m.display.names,
            me: m.self_id.as_deref(),
            cached: m.channels.known.as_ref().map_or(&[][..], |k| &k.1[..]),
            pins: m.search.as_ref().map(|s| s.pins()),
        }
    }

    /// The user `value` (without `@`) means: what it meant before in this search (maybe
    /// nobody), else a
    /// loaded user by name or id, else the one cached user by that name, else you for "me".
    pub fn id(&self, value: &str) -> Option<String> {
        if let Some(meant) = self.pins.and_then(|p| p.get(&value.to_ascii_lowercase())) {
            return meant.clone();
        }
        self.users
            .find_by_name(value)
            .or_else(|| self.by_id(value))
            .or_else(|| self.cached_named(value))
            .or_else(|| {
                let me = value.eq_ignore_ascii_case("me");
                self.me.filter(|_| me).map(Into::into)
            })
    }

    /// `text` when it has the form of a Slack user id and is that of a known user or of a
    /// direct message's person, loaded or not.
    fn by_id(&self, text: &str) -> Option<String> {
        let form = text.len() > 1
            && text.starts_with(['U', 'W'])
            && text
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
        let known = || {
            self.users.contains_key(text)
                || self.cached.iter().any(|u| u.id == text)
                || self
                    .convs
                    .iter()
                    .any(|c| c.dm_peer.as_deref() == Some(text))
        };
        (form && known()).then(|| text.to_string())
    }

    /// The only cached user with that handle, else with that display or real name. A loaded
    /// record is newer than the cached list, so it names them.
    fn cached_named(&self, name: &str) -> Option<String> {
        let only = |named: &dyn Fn(&UserRecord) -> bool| {
            let now = self
                .cached
                .iter()
                .map(|u| self.users.get(&u.id).unwrap_or(u));
            let mut found = now.filter(|u| named(u));
            let first = found.next()?;
            found.next().is_none().then(|| first.id.clone())
        };
        only(&|u| u.name.eq_ignore_ascii_case(name)).or_else(|| {
            only(&|u| {
                u.display_name.eq_ignore_ascii_case(name) || u.real_name.eq_ignore_ascii_case(name)
            })
        })
    }

    /// Whether `name` (without `@`) is still one of the names of user `id`: their id, handle,
    /// display or real name, or "me" for you.
    pub fn carries(&self, id: &str, name: &str) -> bool {
        let is = |n: &str| n.eq_ignore_ascii_case(name);
        is(id)
            || (is("me") && self.me == Some(id))
            || self
                .user(id)
                .is_some_and(|u| is(&u.name) || is(&u.display_name) || is(&u.real_name))
    }

    pub fn user(&self, id: &str) -> Option<&'a UserRecord> {
        self.users
            .get(id)
            .or_else(|| self.cached.iter().find(|u| u.id == id))
    }

    /// The shown name for a typed `value`; itself when it names nobody known.
    fn person(&self, value: &str) -> String {
        let id = self.id(value);
        let me = value.eq_ignore_ascii_case("me");
        if me && id.as_deref() == self.me {
            return "Me".into();
        }
        match id.and_then(|id| self.user(&id)) {
            Some(u) => self.form.of(u).to_string(),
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
        // Without a word there is no list to narrow.
        SearchTab::Channels if query.trim().is_empty() => return Vec::new(),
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
            Filter::IsSaved => Some("Saved"),
            _ => None,
        })
        .collect();
    let has_choices = HasKind::ALL.map(|(kind, label)| FilterChoice {
        label,
        checked: filters.contains(&kind.filter()),
        edit: FilterEdit::SetHas(kind, !filters.contains(&kind.filter())),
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

/// A preset's name only when the date is exactly its own as of `today`; `after:` with
/// `before:` is the range between them, both ends inside.
fn date_label(dates: &[&Filter], today: NaiveDate) -> Option<String> {
    if let [Filter::After(a), Filter::Before(b)] | [Filter::Before(b), Filter::After(a)] = dates
        && let (Some(first), Some(last)) = (a.succ_opt(), b.pred_opt())
    {
        // No day in between: the two bounds as they are.
        if first > last {
            return Some(format!(
                "After {}, before {}",
                short_date_from(*a, today),
                short_date_from(*b, today)
            ));
        }
        return Some(if first == last {
            short_date_from(first, today)
        } else {
            format!(
                "{} to {}",
                short_date_from(first, today),
                short_date_from(last, today)
            )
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
            Filter::On(d) => format!("On {}", short_date_from(*d, today)),
            Filter::Before(d) => format!("Before {}", short_date_from(*d, today)),
            Filter::After(d) => format!("After {}", short_date_from(*d, today)),
            Filter::During(r) => during_label(r, today),
            _ => String::new(),
        }
    };
    (!dates.is_empty()).then(|| dates.iter().map(one).collect::<Vec<_>>().join(", "))
}

/// A calendar month or year by its name, else the first and last day.
pub(crate) fn during_label(r: &DateRange, today: NaiveDate) -> String {
    let whole = |n: u32| r.start.checked_add_months(Months::new(n)) == Some(r.end);
    if r.start.day() == 1 && whole(1) {
        r.start.format("%B %Y").to_string()
    } else if r.start.ordinal() == 1 && whole(12) {
        r.start.year().to_string()
    } else {
        let last = r.end.pred_opt().unwrap_or(r.end);
        format!(
            "{} to {}",
            short_date_from(r.start, today),
            short_date_from(last, today)
        )
    }
}
