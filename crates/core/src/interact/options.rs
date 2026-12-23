//! The open menu as core keeps it: its search, the options found and the picks not sent yet.
//! Nothing here depends on where the control is, so a dialog's menu works the same.

use super::control::{UNKNOWN_CONVERSATION, UNKNOWN_USER};
use super::menu::{MenuGroup, MenuKey, MenuQuery, MenuRow, MenuState, OpenMenu, Picked, RowLead};
use super::uses::same_choice;
use super::{Choice, ControlId, Field, Found, Held, OptionKey, Stamp, option};
use crate::mrkdwn::{NameLookup, Span, TextStyle};
use crate::rows::content::{label, text_spans};
use slack_api::AppRef;
use slack_store::{
    ElementOptionRecord, ElementRecord, MessageRecord, OptionGroupRecord, SelectRecord,
    SelectSourceRecord, UserRecord,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// How far a request for options is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fetch {
    Done,
    Waiting,
    Failed,
}

/// The control a menu opens on, wherever it is.
pub(crate) struct Target {
    pub stamp: Stamp,
    pub element: ElementRecord,
    pub held: Held,
    pub app: AppRef,
    /// The message, for a legacy search.
    pub rec: Option<MessageRecord>,
}

/// A person, channel or conversation to list.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct IdRow {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub lead: RowLead,
}

/// What the rows of a [`Menu`] were built from; another key builds them again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuViewKey {
    pub rev: u64,
    pub users: u64,
    pub names: u64,
    pub display: u64,
    pub channels: (u64, bool, bool),
}

/// The menu opened last. Closed, it still holds the options a use on its way may name.
#[derive(Debug)]
pub(crate) struct Menu {
    pub id: ControlId,
    pub stamp: Stamp,
    element: ElementRecord,
    pub open: bool,
    /// The control's choice when the menu opened.
    base: Option<Choice>,
    /// The call with `base` failed ([`Held::unsent`]).
    unsent: bool,
    /// A pick was made or taken away.
    touched: bool,
    /// The close waits for the control's confirm.
    asking: bool,
    picks: Vec<MenuKey>,
    pub query: MenuQuery,
    /// The number of the last search: an answer to another one is late.
    pub seq: u64,
    pub fetch: Fetch,
    found: Found,
    /// People Slack found for `query`.
    pub people: Vec<UserRecord>,
    /// What each id listed so far is called.
    labels: BTreeMap<String, String>,
    /// Bumped by each change here.
    pub rev: u64,
    pub view: Option<(MenuViewKey, Arc<OpenMenu>)>,
}

/// Whether two options are the same one: a later search gives them other keys.
fn same_option(a: &ElementOptionRecord, b: &ElementOptionRecord) -> bool {
    a.raw == b.raw || a.value.is_some() && a.value == b.value
}

/// The keys or ids of `choice`.
fn keys(choice: Option<&Choice>) -> Vec<MenuKey> {
    match choice {
        Some(Choice::Options(l)) => l.iter().copied().map(MenuKey::Option).collect(),
        Some(Choice::Users(l) | Choice::Conversations(l) | Choice::Channels(l)) => {
            l.iter().cloned().map(MenuKey::Id).collect()
        }
        _ => Vec::new(),
    }
}

/// Drops the searches of `found` that `keys` does not name.
fn prune<'a>(found: &mut Found, keys: impl Iterator<Item = &'a OptionKey>, also: Option<u64>) {
    let used: Vec<u64> = keys
        .filter_map(|k| match k {
            OptionKey::Found { query, .. } => Some(*query),
            _ => None,
        })
        .chain(also)
        .collect();
    found.retain(|q, _| used.contains(q));
}

impl Menu {
    /// `None` when the control is no menu.
    pub fn new(id: ControlId, t: Target) -> Option<Self> {
        if !matches!(t.element, ElementRecord::Select(_)) {
            return None;
        }
        let base = t
            .held
            .choice
            .or_else(|| Field::Element(&t.element).initial());
        Some(Self {
            id,
            stamp: t.stamp,
            open: true,
            unsent: t.held.unsent,
            touched: false,
            asking: false,
            picks: keys(base.as_ref()),
            base,
            element: t.element,
            query: MenuQuery::default(),
            seq: 0,
            fetch: Fetch::Done,
            found: t.held.found,
            people: Vec::new(),
            labels: t.held.labels,
            rev: 0,
            view: None,
        })
    }

    /// Closes the menu. With `send`, the use its picks make: `None` when the control has them
    /// already, and for a menu that was closed before or takes one pick. One that asks first and
    /// nobody was asked (`confirmed`) stays open, [`OpenMenu::asking`].
    pub fn close(&mut self, send: bool, confirmed: bool) -> Option<(ControlId, Stamp, Choice)> {
        if !self.open {
            return None;
        }
        let choice = (send && self.select().multi)
            .then(|| self.choice(&self.picks))
            .filter(|choice| self.changed(choice));
        let asks = self.element.info().is_some_and(|i| i.confirm.is_some());
        if choice.is_some() && asks && !confirmed {
            self.asking = true;
            self.rev += 1;
            return None;
        }
        self.open = false;
        choice.map(|choice| (self.id.clone(), self.stamp, choice))
    }

    /// Whether `choice`, made of the picks, is one to send.
    fn changed(&self, choice: &Choice) -> bool {
        self.unsent && self.touched || !same_choice(self.base.as_ref(), Some(choice))
    }

    pub fn select(&self) -> &SelectRecord {
        match &self.element {
            ElementRecord::Select(s) => s,
            _ => unreachable!("only a select has a menu"),
        }
    }

    /// The typed characters still missing for a search, as the whole number it takes.
    pub fn too_short(&self) -> Option<u32> {
        match self.select().source {
            SelectSourceRecord::External {
                min_query_length: min,
            } => {
                let typed = self.query.0.trim().chars().count();
                (typed < min as usize).then_some(min)
            }
            _ => None,
        }
    }

    /// The app's options for search `seq`; `None` when it did not answer.
    pub fn answered(&mut self, options: Option<Vec<OptionGroupRecord>>) {
        self.rev += 1;
        self.fetch = match options {
            Some(groups) => {
                self.found.insert(self.seq, groups);
                let named = keys(self.base.as_ref());
                let named = self.picks.iter().chain(&named).filter_map(|k| match k {
                    MenuKey::Option(k) => Some(k),
                    MenuKey::Id(_) => None,
                });
                prune(&mut self.found, named, Some(self.seq));
                Fetch::Done
            }
            None => Fetch::Failed,
        };
    }

    /// `key`, or the key the same option already has as the choice or a pick.
    fn known(&self, key: OptionKey) -> OptionKey {
        let get = |k| option(&self.element, k, &self.found);
        // The app's own options keep their places.
        let (OptionKey::Found { .. }, Some(o)) = (key, get(key)) else {
            return key;
        };
        let base = keys(self.base.as_ref());
        self.picks
            .iter()
            .chain(&base)
            .filter_map(|k| match k {
                MenuKey::Option(k) => Some(*k),
                MenuKey::Id(_) => None,
            })
            .find(|k| get(*k).is_some_and(|p| same_option(p, o)))
            .unwrap_or(key)
    }

    fn room(&self) -> bool {
        let max = self.select().max_selected;
        max.is_none_or(|max| self.picks.len() < max as usize)
    }

    /// Adds `key` to the picks, or takes it away.
    pub fn toggle(&mut self, key: MenuKey) {
        if !self.select().multi {
            return;
        }
        let key = match key {
            MenuKey::Option(k) => MenuKey::Option(self.known(k)),
            id => id,
        };
        if let Some(i) = self.picks.iter().position(|p| *p == key) {
            self.picks.remove(i);
        } else {
            let there = match &key {
                MenuKey::Option(k) => option(&self.element, *k, &self.found).is_some(),
                MenuKey::Id(id) => self.labels.contains_key(id),
            };
            if !there || !self.room() {
                return;
            }
            self.picks.push(key);
        }
        self.touched = true;
        self.rev += 1;
    }

    /// `keys` as a choice of this menu.
    fn choice(&self, keys: &[MenuKey]) -> Choice {
        use SelectSourceRecord as S;
        if keys.is_empty() {
            return Choice::Cleared;
        }
        let ids = || {
            let ids = keys.iter().filter_map(|k| match k {
                MenuKey::Id(id) => Some(id.clone()),
                MenuKey::Option(_) => None,
            });
            ids.collect()
        };
        match self.select().source {
            S::Static | S::External { .. } => Choice::Options(
                keys.iter()
                    .filter_map(|k| match k {
                        MenuKey::Option(k) => Some(*k),
                        MenuKey::Id(_) => None,
                    })
                    .collect(),
            ),
            S::Users => Choice::Users(ids()),
            S::Conversations { .. } => Choice::Conversations(ids()),
            S::Channels => Choice::Channels(ids()),
        }
    }

    /// Hands `held`, which has its new choice, what that choice needs from this menu.
    pub fn hand_over(&self, held: &mut Held) {
        held.found.extend(self.found.clone());
        held.labels.extend(self.labels.clone());
    }

    /// The menu to draw. `ids` and `fetch`: the people, channels or conversations that fit the
    /// query, and whether more are on their way; not read for options.
    pub fn draw(&mut self, ids: Vec<IdRow>, fetch: Fetch, names: &impl NameLookup) -> OpenMenu {
        self.labels
            .extend(ids.iter().map(|r| (r.id.clone(), r.label.clone())));
        let s = self.select();
        let groups = match s.source {
            SelectSourceRecord::Static => {
                let q = self.query.0.trim().to_lowercase();
                self.option_groups(&s.groups, OptionKey::Own, &q, names)
            }
            SelectSourceRecord::External { .. } => {
                let query = self.seq;
                let found = self.found.get(&query).map_or(&[][..], |g| g);
                let key = |index| OptionKey::Found { query, index };
                self.option_groups(found, key, "", names)
            }
            _ => vec![MenuGroup {
                heading: None,
                rows: ids.into_iter().map(|r| self.id_row(r)).collect(),
            }],
        };
        let groups: Vec<_> = groups.into_iter().filter(|g| !g.rows.is_empty()).collect();
        let state = match (self.too_short(), fetch) {
            (Some(min), _) => MenuState::TooShort(min),
            _ if !groups.is_empty() => MenuState::Ready(groups),
            (_, Fetch::Waiting) => MenuState::Loading,
            (_, Fetch::Failed) => MenuState::Failed,
            (_, Fetch::Done) => MenuState::Empty,
        };
        let picks: &[MenuKey] = if s.multi { &self.picks } else { &[] };
        let choice = self.choice(picks);
        let max = s.max_selected.filter(|_| s.multi);
        let note = max.filter(|max| picks.len() >= *max as usize).map(|max| {
            let s = if max == 1 { "" } else { "s" };
            format!("Up to {max} choice{s}")
        });
        OpenMenu {
            id: self.id.clone(),
            stamp: self.stamp,
            multi: s.multi,
            query: self.query.clone(),
            state,
            picked: picks
                .iter()
                .map(|key| Picked {
                    key: key.clone(),
                    label: self.pick_label(key, names),
                })
                .collect(),
            changed: s.multi && self.changed(&choice),
            choice,
            asking: self.asking,
            note,
        }
    }

    fn pick_label(&self, key: &MenuKey, names: &impl NameLookup) -> String {
        match key {
            MenuKey::Option(k) => option(&self.element, *k, &self.found)
                .map_or_else(String::new, |o| label(&o.text, names)),
            MenuKey::Id(id) => {
                let (name, unknown) = match self.select().source {
                    SelectSourceRecord::Users => (names.user(id), UNKNOWN_USER),
                    _ => (names.conversation(id), UNKNOWN_CONVERSATION),
                };
                let label = self.labels.get(id).cloned().or(name);
                label.unwrap_or_else(|| unknown.into())
            }
        }
    }

    fn row(&self, key: MenuKey, label: Vec<Span>) -> MenuRow {
        let selected = self.picks.contains(&key);
        MenuRow {
            selected,
            enabled: !self.select().multi || selected || self.room(),
            choice: self.choice(std::slice::from_ref(&key)),
            key,
            label,
            description: None,
            lead: None,
        }
    }

    fn id_row(&self, r: IdRow) -> MenuRow {
        let plain = |text| {
            vec![Span::Text {
                text,
                style: TextStyle::default(),
            }]
        };
        MenuRow {
            description: r.detail.map(plain),
            lead: Some(r.lead),
            ..self.row(MenuKey::Id(r.id), plain(r.label))
        }
    }

    /// The options whose text holds `query`, in the app's order.
    fn option_groups(
        &self,
        groups: &[OptionGroupRecord],
        key: impl Fn(usize) -> OptionKey,
        query: &str,
        names: &impl NameLookup,
    ) -> Vec<MenuGroup> {
        let mut keys = (0..).map(key);
        groups
            .iter()
            .map(|g| MenuGroup {
                heading: g.label.as_ref().map(|t| label(t, names)),
                rows: g
                    .options
                    .iter()
                    .zip(&mut keys)
                    .filter(|(o, _)| {
                        query.is_empty() || label(&o.text, names).to_lowercase().contains(query)
                    })
                    .map(|(o, k)| MenuRow {
                        description: o.description.as_ref().map(|t| text_spans(t, names)),
                        ..self.row(MenuKey::Option(self.known(k)), text_spans(&o.text, names))
                    })
                    .collect(),
            })
            .collect()
    }
}

impl Held {
    /// Drops what the choice does not name.
    pub(crate) fn tidy(&mut self) {
        let named = keys(self.choice.as_ref());
        let options = named.iter().filter_map(|k| match k {
            MenuKey::Option(k) => Some(k),
            MenuKey::Id(_) => None,
        });
        prune(&mut self.found, options, None);
        self.labels
            .retain(|id, _| named.contains(&MenuKey::Id(id.clone())));
    }
}
