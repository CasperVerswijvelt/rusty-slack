//! The controls of app messages as cached: plain copies of the API crate's elements. The raw
//! JSON of a control is kept, so it can be used after a restart.

use serde::{Deserialize, Serialize};

use crate::BlockTextRecord;

/// What an app gets back when a control is used. It can be the app's own secret, so `Debug`
/// never prints it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementValue(pub String);

impl std::fmt::Debug for ElementValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// The dialog an app asks for before a control acts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmRecord {
    pub title: Option<String>,
    pub text: Option<BlockTextRecord>,
    pub confirm: Option<String>,
    pub deny: Option<String>,
    pub style: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementOptionRecord {
    pub text: BlockTextRecord,
    pub description: Option<BlockTextRecord>,
    pub value: Option<ElementValue>,
    pub url: Option<String>,
    /// The option as received, as JSON, without Slack's file token.
    pub raw: ElementValue,
}

/// Options under a heading, or all options of a menu without groups (no `label`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionGroupRecord {
    pub label: Option<BlockTextRecord>,
    pub options: Vec<ElementOptionRecord>,
}

/// What names a control of a legacy attachment `actions` list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LegacyIdsRecord {
    pub callback_id: Option<String>,
    pub attachment_id: i64,
    pub id: Option<String>,
    pub name: Option<String>,
}

/// What every control has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlRecord {
    pub action_id: Option<String>,
    /// The `block_id` of the block it is in.
    pub block_id: Option<String>,
    pub confirm: Option<Box<ConfirmRecord>>,
    /// Set on a legacy attachment action.
    pub legacy: Option<Box<LegacyIdsRecord>>,
    /// The element as received, as JSON, without Slack's file token. `None` on a link button.
    pub raw: Option<ElementValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonRecord {
    pub info: ControlRecord,
    pub text: BlockTextRecord,
    pub value: Option<ElementValue>,
    pub url: Option<String>,
    /// `primary` or `danger`.
    pub style: Option<String>,
}

/// Which conversations a conversations menu lists.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationFilterRecord {
    /// `im`, `mpim`, `private`, `public`; empty for all.
    pub include: Vec<String>,
    pub exclude_external: bool,
    pub exclude_bots: bool,
}

/// Where a menu's options come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelectSourceRecord {
    Static,
    External {
        min_query_length: u32,
    },
    Users,
    Conversations {
        filter: Option<ConversationFilterRecord>,
    },
    Channels,
}

/// Choices of a menu: options, or the ids of users, conversations or channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PicksRecord {
    Options(Vec<ElementOptionRecord>),
    Ids(Vec<String>),
}

/// A menu of one (`multi` false) or more choices, of any source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectRecord {
    pub info: ControlRecord,
    pub multi: bool,
    pub max_selected: Option<u32>,
    pub source: SelectSourceRecord,
    pub placeholder: Option<BlockTextRecord>,
    /// Empty unless the source is static.
    pub groups: Vec<OptionGroupRecord>,
    pub initial: PicksRecord,
}

impl SelectRecord {
    /// Slack's `type`.
    pub fn wire_type(&self) -> &'static str {
        use SelectSourceRecord as S;
        match (&self.source, self.multi) {
            _ if self.info.legacy.is_some() => "select",
            (S::Static, false) => "static_select",
            (S::Static, true) => "multi_static_select",
            (S::External { .. }, false) => "external_select",
            (S::External { .. }, true) => "multi_external_select",
            (S::Users, false) => "users_select",
            (S::Users, true) => "multi_users_select",
            (S::Conversations { .. }, false) => "conversations_select",
            (S::Conversations { .. }, true) => "multi_conversations_select",
            (S::Channels, false) => "channels_select",
            (S::Channels, true) => "multi_channels_select",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverflowRecord {
    pub info: ControlRecord,
    pub options: Vec<ElementOptionRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PickerKindRecord {
    Date,
    Time,
    DateTime,
}

impl PickerKindRecord {
    /// Slack's `type`.
    pub fn wire_type(self) -> &'static str {
        match self {
            Self::Date => "datepicker",
            Self::Time => "timepicker",
            Self::DateTime => "datetimepicker",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickerRecord {
    pub info: ControlRecord,
    pub kind: PickerKindRecord,
    pub placeholder: Option<BlockTextRecord>,
    /// `YYYY-MM-DD`, `HH:mm` or unix seconds.
    pub initial: Option<String>,
}

/// Checkboxes, or radio buttons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoicesRecord {
    pub info: ControlRecord,
    pub radio: bool,
    pub options: Vec<ElementOptionRecord>,
    pub initial: Vec<ElementOptionRecord>,
}

impl ChoicesRecord {
    /// Slack's `type`.
    pub fn wire_type(&self) -> &'static str {
        if self.radio {
            "radio_buttons"
        } else {
            "checkboxes"
        }
    }
}

/// An interactive element of an `actions` block, a section's accessory or a legacy action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElementRecord {
    Button(ButtonRecord),
    Select(Box<SelectRecord>),
    Overflow(OverflowRecord),
    Picker(PickerRecord),
    Choices(ChoicesRecord),
    Unsupported { label: BlockTextRecord },
}

impl ElementRecord {
    /// `None` for an unsupported element.
    pub fn info(&self) -> Option<&ControlRecord> {
        Some(match self {
            Self::Button(e) => &e.info,
            Self::Select(e) => &e.info,
            Self::Overflow(e) => &e.info,
            Self::Picker(e) => &e.info,
            Self::Choices(e) => &e.info,
            Self::Unsupported { .. } => return None,
        })
    }
}
