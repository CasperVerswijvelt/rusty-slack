//! The open menu of a control, ready to draw: one shape for an app's own options, options the
//! app is asked for, people, channels and conversations.

use super::{Choice, ControlId, OptionKey, Stamp};
use crate::jump::JumpKind;
use crate::media::MediaKey;
use crate::mrkdwn::Span;
use std::fmt;

/// What is typed in a menu's search field. Never logged.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct MenuQuery(pub String);

impl fmt::Debug for MenuQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl<T: Into<String>> From<T> for MenuQuery {
    fn from(s: T) -> Self {
        Self(s.into())
    }
}

/// Names a row of a menu.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum MenuKey {
    Option(OptionKey),
    /// A user, channel or conversation.
    Id(String),
}

/// A pick that is not sent yet is never logged.
impl fmt::Debug for MenuKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// What stands before a person, channel or conversation, as in a forward target.
#[derive(Debug, Clone, PartialEq)]
pub struct RowLead {
    /// `Dm` for a person.
    pub kind: JumpKind,
    pub avatar: Option<MediaKey>,
    /// The avatar tile's text when there is no picture.
    pub tile: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuRow {
    pub key: MenuKey,
    pub label: Vec<Span>,
    pub description: Option<Vec<Span>>,
    /// `None` for an app's option.
    pub lead: Option<RowLead>,
    /// The current choice, or in a multi menu one of the picks so far.
    pub selected: bool,
    /// False once a multi menu has all the picks it takes, but for those.
    pub enabled: bool,
    /// What a menu of one sends for this row, in [`crate::Command::UseControl`].
    pub choice: Choice,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuGroup {
    pub heading: Option<String>,
    pub rows: Vec<MenuRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MenuState {
    Loading,
    /// At least one row.
    Ready(Vec<MenuGroup>),
    /// Nothing fits the query.
    Empty,
    /// The app answers from this many typed characters on.
    TooShort(u32),
    /// Asked again by the same search.
    Failed,
}

/// One pick of a multi menu, for its chip.
#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    pub key: MenuKey,
    pub label: String,
}

/// The menu [`crate::Command::SearchControlOptions`] opened.
#[derive(Clone, PartialEq)]
pub struct OpenMenu {
    pub id: ControlId,
    /// Of the element the menu shows: goes along with the use.
    pub stamp: Stamp,
    pub multi: bool,
    /// The query `state` belongs to.
    pub query: MenuQuery,
    pub state: MenuState,
    /// A multi menu's picks so far, also those the query hides. Empty for a menu of one.
    pub picked: Vec<Picked>,
    /// A multi menu's picks as the choice to send when it closes.
    pub choice: Choice,
    /// `choice` differs from what the control has: only then there is something to send.
    pub changed: bool,
    /// Closed by the user with picks to send of a control with a confirm: ask, then close it
    /// again with `confirmed`, or without its picks.
    pub asking: bool,
    /// Says why no more can be picked.
    pub note: Option<String>,
}

/// Leaves out what was typed and picked.
impl fmt::Debug for OpenMenu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenMenu")
            .field("id", &self.id)
            .field("multi", &self.multi)
            .finish_non_exhaustive()
    }
}
