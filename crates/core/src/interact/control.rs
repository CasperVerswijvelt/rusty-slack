//! A control of an app's message or dialog, ready to draw.

use super::uses::same_choice;
use super::{Choice, ControlId, Field, Held, OptionKey, Stamp, option, time};
use crate::mrkdwn::{NameLookup, Span};
use crate::rows::content::{ControlStyle, label, link_target, text_spans};
use chrono_tz::Tz;
use slack_store::{
    ConfirmRecord, ElementOptionRecord, ElementRecord, OptionGroupRecord, PickerKindRecord,
    SelectSourceRecord,
};

/// Shown for a chosen id without a name.
pub(super) const UNKNOWN_USER: &str = "Unknown user";
pub(super) const UNKNOWN_CONVERSATION: &str = "Unknown conversation";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Button,
    Menu {
        multi: bool,
        /// The most choices a multi menu takes.
        max: Option<u32>,
        /// Set when its options are searched for: the typed characters a search needs. Else
        /// they are in [`Control::groups`]. Both open with
        /// [`crate::Command::SearchControlOptions`].
        search: Option<u32>,
    },
    Overflow,
    Date,
    Time,
    DateTime,
    Checkboxes,
    Radios,
    /// Only shown, never enabled.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionRow {
    pub key: OptionKey,
    pub text: Vec<Span>,
    /// The text as one plain line, for screen readers.
    pub name: String,
    pub description: Option<Vec<Span>>,
    /// The URL an overflow item opens instead of telling the app.
    pub link: Option<String>,
    pub enabled: bool,
}

/// Options under a heading, or all of a control without groups.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionGroup {
    pub heading: Option<String>,
    pub options: Vec<OptionRow>,
}

/// The current choice of a control.
#[derive(Debug, Clone, PartialEq)]
pub struct Selected {
    /// One per chosen entry.
    pub texts: Vec<String>,
    pub choice: Choice,
}

/// What to ask before a choice is sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirm {
    pub title: Option<String>,
    pub text: Vec<Span>,
    pub confirm: String,
    pub deny: String,
    pub danger: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    /// `None` when it cannot be used here: it is disabled, but for its links.
    pub id: Option<ControlId>,
    /// Goes along with a use of it.
    pub stamp: Option<Stamp>,
    pub kind: Kind,
    pub style: ControlStyle,
    /// A button's text, else what stands there without a choice.
    pub label: String,
    pub selected: Option<Selected>,
    /// The app did not get `selected`: the call failed.
    pub unsent: bool,
    pub groups: Vec<OptionGroup>,
    pub confirm: Option<Confirm>,
    /// The URL a button opens instead of telling the app.
    pub link: Option<String>,
    /// A use of a control of the same message or dialog is on its way.
    pub busy: bool,
    pub enabled: bool,
}

impl Control {
    /// Whether option `key` is chosen.
    pub fn is_chosen(&self, key: OptionKey) -> bool {
        matches!(&self.selected, Some(Selected { choice: Choice::Options(l), .. }) if l.contains(&key))
    }

    /// What stands on it: its choice on one line, else its label.
    pub fn shown(&self) -> String {
        match &self.selected {
            Some(s) if !s.texts.is_empty() => s.texts.join(", "),
            _ => self.label.clone(),
        }
    }

    /// Whether `choice` goes to the app: the one it has already changes nothing.
    pub fn sends(&self, choice: &Choice) -> bool {
        matches!(self.kind, Kind::Button | Kind::Overflow)
            || self.unsent
            || !same_choice(self.selected.as_ref().map(|s| &s.choice), Some(choice))
    }

    /// The choice a press on option `key` of checkboxes or radios makes: the box flips, the
    /// radio takes over.
    pub fn pressed(&self, key: OptionKey) -> Choice {
        let mut list = match &self.selected {
            Some(Selected {
                choice: Choice::Options(l),
                ..
            }) if self.kind != Kind::Radios => l.clone(),
            _ => Vec::new(),
        };
        match list.iter().position(|k| *k == key) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(key),
        }
        Choice::Options(list)
    }
}

/// `e` as it stands with what is held of it.
pub(crate) fn control(
    id: Option<ControlId>,
    e: &ElementRecord,
    held: Option<&Held>,
    busy: bool,
    names: &impl NameLookup,
    tz: Tz,
) -> Control {
    let usable = id.is_some() && e.info().is_some_and(|i| i.raw.is_some());
    let kind = kind(e);
    let mut style = ControlStyle::Default;
    let mut link = None;
    let mut groups = Vec::new();
    let text = match e {
        ElementRecord::Button(b) => {
            style = match b.style.as_deref() {
                Some("primary") => ControlStyle::Primary,
                Some("danger") => ControlStyle::Danger,
                _ => ControlStyle::Default,
            };
            link = b.url.as_deref().and_then(link_target);
            label(&b.text, names)
        }
        ElementRecord::Select(s) => {
            groups = option_groups(&s.groups, OptionKey::Own, usable, names);
            match &s.placeholder {
                Some(p) => label(p, names),
                None if s.multi => "Choose options".into(),
                None => "Choose an option".into(),
            }
        }
        ElementRecord::Picker(p) => match (&p.placeholder, p.kind) {
            (Some(p), _) => label(p, names),
            (None, PickerKindRecord::Date) => "Choose a date".into(),
            (None, PickerKindRecord::Time) => "Choose a time".into(),
            (None, PickerKindRecord::DateTime) => "Choose a date and time".into(),
        },
        ElementRecord::Overflow(o) => {
            let mut group = flat(&o.options, usable, names);
            for (row, o) in group.options.iter_mut().zip(&o.options) {
                row.link = o.url.as_deref().and_then(link_target);
                row.enabled = match o.url {
                    Some(_) => row.link.is_some(),
                    None => usable && o.value.is_some(),
                };
            }
            groups = vec![group];
            "More actions".into()
        }
        ElementRecord::Choices(c) => {
            groups = vec![flat(&c.options, usable, names)];
            // The name of the group. A list of blocks gives it the text above, when there is one.
            if c.radio { "Options" } else { "Choices" }.into()
        }
        ElementRecord::Unsupported { label: text } => label(text, names),
    };
    let enabled = !busy
        && match kind {
            Kind::Overflow => groups.iter().flat_map(|g| &g.options).any(|o| o.enabled),
            // One without options has nothing to open.
            Kind::Menu { search: None, .. } => {
                usable && groups.iter().any(|g| !g.options.is_empty())
            }
            _ => usable || link.is_some(),
        };
    Control {
        id,
        stamp: Stamp::of(e),
        kind,
        style,
        label: text,
        selected: selected(e, held, names, tz),
        unsent: held.is_some_and(|h| h.unsent),
        groups,
        confirm: e
            .info()
            .and_then(|i| i.confirm.as_deref())
            .map(|c| confirm(c, names)),
        link,
        busy,
        enabled,
    }
}

fn kind(e: &ElementRecord) -> Kind {
    match e {
        ElementRecord::Button(_) => Kind::Button,
        ElementRecord::Select(s) => Kind::Menu {
            multi: s.multi,
            max: s.max_selected,
            search: match s.source {
                SelectSourceRecord::Static => None,
                SelectSourceRecord::External { min_query_length } => Some(min_query_length),
                _ => Some(0),
            },
        },
        ElementRecord::Overflow(_) => Kind::Overflow,
        ElementRecord::Picker(p) => match p.kind {
            PickerKindRecord::Date => Kind::Date,
            PickerKindRecord::Time => Kind::Time,
            PickerKindRecord::DateTime => Kind::DateTime,
        },
        ElementRecord::Choices(c) if c.radio => Kind::Radios,
        ElementRecord::Choices(_) => Kind::Checkboxes,
        ElementRecord::Unsupported { .. } => Kind::Unsupported,
    }
}

/// `groups` ready to draw; `key` names an option by its position across them.
pub(crate) fn option_groups(
    groups: &[OptionGroupRecord],
    key: impl Fn(usize) -> OptionKey,
    enabled: bool,
    names: &impl NameLookup,
) -> Vec<OptionGroup> {
    let mut keys = (0..).map(key);
    groups
        .iter()
        .map(|g| OptionGroup {
            heading: g.label.as_ref().map(|t| label(t, names)),
            options: g
                .options
                .iter()
                .zip(&mut keys)
                .map(|(o, key)| option_row(o, key, enabled, names))
                .collect(),
        })
        .collect()
}

fn flat(options: &[ElementOptionRecord], enabled: bool, names: &impl NameLookup) -> OptionGroup {
    OptionGroup {
        heading: None,
        options: options
            .iter()
            .enumerate()
            .map(|(i, o)| option_row(o, OptionKey::Own(i), enabled, names))
            .collect(),
    }
}

fn option_row(
    o: &ElementOptionRecord,
    key: OptionKey,
    enabled: bool,
    names: &impl NameLookup,
) -> OptionRow {
    OptionRow {
        key,
        text: text_spans(&o.text, names),
        name: label(&o.text, names),
        description: o.description.as_ref().map(|t| text_spans(t, names)),
        link: None,
        enabled,
    }
}

fn selected(
    e: &ElementRecord,
    held: Option<&Held>,
    names: &impl NameLookup,
    tz: Tz,
) -> Option<Selected> {
    let none = Held::default();
    let held = held.unwrap_or(&none);
    let choice = held
        .choice
        .clone()
        .or_else(|| Field::Element(e).initial())?;
    // The menu's label where the name is not known, as of a channel you are not in.
    let named = |ids: &[String], name: &dyn Fn(&str) -> Option<String>, unknown: &str| {
        let one = |id: &String| name(id).or_else(|| held.labels.get(id).cloned());
        ids.iter()
            .map(|id| one(id).unwrap_or_else(|| unknown.into()))
            .collect()
    };
    let texts: Vec<String> = match &choice {
        Choice::Options(keys) => keys
            .iter()
            .filter_map(|k| Some(label(&option(e, *k, &held.found)?.text, names)))
            .collect(),
        Choice::Users(ids) => named(ids, &|id| names.user(id), UNKNOWN_USER),
        Choice::Conversations(ids) | Choice::Channels(ids) => {
            named(ids, &|id| names.conversation(id), UNKNOWN_CONVERSATION)
        }
        Choice::Date(d) => vec![time::date_text(*d, tz)],
        Choice::Time(t) => vec![time::time_text(*t, names.clock())],
        Choice::DateTime(t) => vec![time::date_time_text(*t, tz, names.clock())],
        Choice::Press | Choice::Text(_) | Choice::Cleared => return None,
    };
    (!texts.is_empty()).then_some(Selected { texts, choice })
}

fn confirm(c: &ConfirmRecord, names: &impl NameLookup) -> Confirm {
    Confirm {
        title: c.title.clone(),
        text: c
            .text
            .as_ref()
            .map(|t| text_spans(t, names))
            .unwrap_or_default(),
        // Slack's own labels when the app gives none.
        confirm: c.confirm.clone().unwrap_or_else(|| "Okay".into()),
        deny: c.deny.clone().unwrap_or_else(|| "Cancel".into()),
        danger: c.style.as_deref() == Some("danger"),
    }
}
