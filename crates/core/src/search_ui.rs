//! What the search field decides for the UI: the text Cmd+F prefills for the open conversation,
//! and the hints under the field while typing.

use crate::jump::{JumpItem, JumpKind, jump_results};
use crate::sync::ViewState;

/// Hints a dropdown lists at most.
pub const HINT_LIMIT: usize = 8;

/// Modifiers the field offers: name and what follows it.
const MODIFIERS: [(&str, &str); 5] = [
    ("in:", "a channel or conversation"),
    ("from:", "a person"),
    ("before:", "a date"),
    ("after:", "a date"),
    ("has:", "link, file, reaction or pin"),
];

/// Values `has:` takes that are checked locally.
const HAS_VALUES: [&str; 4] = ["link", "file", "reaction", "pin"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintKind {
    Modifier,
    Person,
    Channel,
}

/// One line of the dropdown.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHint {
    pub kind: HintKind,
    /// What the line shows: `from:`, `from:@Ann Lee`, `in:#general`.
    pub label: String,
    /// A word on what the hint is for; empty for people and channels.
    pub detail: String,
    /// The whole field text after the hint is picked.
    pub insert: String,
}

impl ViewState {
    /// What Cmd+F puts in the field: `in:#channel ` or `in:@person ` for the open conversation,
    /// empty when there is none or it is a group DM.
    pub fn search_prefill(&self) -> String {
        let Some(id) = self.selected.as_deref() else {
            return String::new();
        };
        let item = self.jump_items().into_iter().find(|i| i.id == id);
        match item {
            Some(i) => match i.kind {
                JumpKind::Channel | JumpKind::PrivateChannel => format!("in:#{} ", i.label),
                JumpKind::Dm => format!("in:@{} ", quoted(&i.label)),
                JumpKind::GroupDm => String::new(),
            },
            None => String::new(),
        }
    }
}

/// `name`, in quotes when it holds a space.
fn quoted(name: &str) -> String {
    if name.contains(char::is_whitespace) {
        format!("\"{name}\"")
    } else {
        name.to_string()
    }
}

/// Where the last word of `text` starts: after the last space outside quotes.
fn last_token_start(text: &str) -> usize {
    let mut start = 0;
    let mut open = false;
    for (i, c) in text.char_indices() {
        match c {
            '"' => open = !open,
            c if c.is_whitespace() && !open => start = i + c.len_utf8(),
            _ => {}
        }
    }
    start
}

/// The hints for the field holding `text`, for the word being typed (the last one). `items` are
/// the conversations people and channels are taken from.
pub fn search_hints(text: &str, items: &[JumpItem]) -> Vec<SearchHint> {
    let start = last_token_start(text);
    let (head, token) = text.split_at(start);
    let mut out = Vec::new();
    if let Some((name, value)) = token.split_once(':') {
        let (neg, name) = match name.strip_prefix('-') {
            Some(n) => ("-", n),
            None => ("", name),
        };
        let name = name.to_lowercase();
        let value = value.trim_matches('"');
        match name.as_str() {
            "from" => people(head, neg, "from", value, items, &mut out),
            "in" => {
                if !value.starts_with('@') {
                    channels(head, neg, value, items, &mut out);
                }
                if !value.starts_with('#') {
                    people(head, neg, "in", value, items, &mut out);
                }
            }
            "has" if neg.is_empty() => {
                for v in HAS_VALUES
                    .iter()
                    .filter(|v| v.starts_with(&value.to_lowercase()))
                {
                    out.push(SearchHint {
                        kind: HintKind::Modifier,
                        label: format!("has:{v}"),
                        detail: String::new(),
                        insert: format!("{head}has:{v} "),
                    });
                }
            }
            _ => {}
        }
    } else {
        let lower = token.to_lowercase();
        for (name, detail) in MODIFIERS.iter().filter(|(n, _)| n.starts_with(&lower)) {
            out.push(SearchHint {
                kind: HintKind::Modifier,
                label: (*name).into(),
                detail: (*detail).into(),
                insert: format!("{head}{name}"),
            });
        }
        if !token.is_empty() {
            people(head, "", "from", token, items, &mut out);
            channels(head, "", token, items, &mut out);
        }
    }
    out.truncate(HINT_LIMIT);
    out
}

/// People (direct messages) matching `value`, as `<modifier>:@name`.
fn people(
    head: &str,
    neg: &str,
    modifier: &str,
    value: &str,
    items: &[JumpItem],
    out: &mut Vec<SearchHint>,
) {
    let value = value.trim_start_matches('@').trim_matches('"');
    let dms: Vec<JumpItem> = items
        .iter()
        .filter(|i| i.kind == JumpKind::Dm)
        .cloned()
        .collect();
    for r in jump_results(value, &dms, &[], 4) {
        let name = quoted(&r.item.label);
        out.push(SearchHint {
            kind: HintKind::Person,
            label: format!("{neg}{modifier}:@{}", r.item.label),
            detail: String::new(),
            insert: format!("{head}{neg}{modifier}:@{name} "),
        });
    }
}

/// Channels matching `value`, as `in:#name`.
fn channels(head: &str, neg: &str, value: &str, items: &[JumpItem], out: &mut Vec<SearchHint>) {
    let value = value.trim_start_matches('#');
    let chans: Vec<JumpItem> = items
        .iter()
        .filter(|i| matches!(i.kind, JumpKind::Channel | JumpKind::PrivateChannel))
        .cloned()
        .collect();
    for r in jump_results(value, &chans, &[], 4) {
        out.push(SearchHint {
            kind: HintKind::Channel,
            label: format!("{neg}in:#{}", r.item.label),
            detail: String::new(),
            insert: format!("{head}{neg}in:#{} ", r.item.label),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{ChannelKind, ChannelRow, SidebarSection};

    fn row(id: &str, name: &str, kind: ChannelKind) -> ChannelRow {
        ChannelRow {
            id: id.into(),
            name: name.into(),
            kind,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: false,
            member_count: 0,
            muted: false,
            presence: None,
        }
    }

    fn view(selected: &str) -> ViewState {
        ViewState {
            selected: Some(selected.into()),
            sections: vec![SidebarSection {
                title: "All".into(),
                rows: vec![
                    row("C1", "general", ChannelKind::Channel),
                    row("D1", "Ann Lee", ChannelKind::Im),
                    row("D2", "bob", ChannelKind::Im),
                    row("G1", "ann, bob", ChannelKind::Mpim),
                    row("C2", "random", ChannelKind::Channel),
                ],
            }],
            ..ViewState::default()
        }
    }

    #[test]
    fn prefill_names_the_open_conversation() {
        assert_eq!(view("C1").search_prefill(), "in:#general ");
        assert_eq!(view("D1").search_prefill(), "in:@\"Ann Lee\" ");
        assert_eq!(view("D2").search_prefill(), "in:@bob ");
        assert_eq!(view("G1").search_prefill(), "");
        assert_eq!(view("nope").search_prefill(), "");
        assert_eq!(ViewState::default().search_prefill(), "");
    }

    #[test]
    fn empty_field_lists_the_modifiers() {
        let h = search_hints("", &[]);
        let labels: Vec<_> = h.iter().map(|h| h.label.as_str()).collect();
        assert_eq!(labels, ["in:", "from:", "before:", "after:", "has:"]);
        assert_eq!(h[1].insert, "from:");
    }

    #[test]
    fn a_modifier_replaces_only_the_last_word() {
        let h = search_hints("lunch in:#general fr", &[]);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].insert, "lunch in:#general from:");
        // After a space the next word starts empty: all modifiers again, text kept.
        let h = search_hints("lunch ", &[]);
        assert_eq!(h[0].insert, "lunch in:");
    }

    #[test]
    fn from_lists_people_and_in_lists_channels() {
        let items = view("C1").jump_items();
        let h = search_hints("from:a", &items);
        assert_eq!(h[0].label, "from:@Ann Lee");
        assert_eq!(h[0].insert, "from:@\"Ann Lee\" ");
        assert!(h.iter().all(|h| h.kind == HintKind::Person));
        let h = search_hints("x in:ran", &items);
        assert_eq!(h[0].label, "in:#random");
        assert_eq!(h[0].insert, "x in:#random ");
        let h = search_hints("-from:b", &items);
        assert_eq!(h[0].insert, "-from:@bob ");
        // A quoted name with a space still matches.
        let h = search_hints("from:\"Ann L", &items);
        assert_eq!(h[0].insert, "from:@\"Ann Lee\" ");
    }

    #[test]
    fn a_plain_word_offers_people_and_channels() {
        let items = view("C1").jump_items();
        let h = search_hints("ran", &items);
        assert!(h.iter().any(|h| h.insert == "in:#random "));
        let h = search_hints("bo", &items);
        assert!(h.iter().any(|h| h.insert == "from:@bob "));
        // Nothing matches: no hints.
        assert!(search_hints("zzzz", &items).is_empty());
    }

    #[test]
    fn has_lists_its_values() {
        let h = search_hints("has:", &[]);
        assert_eq!(h.len(), 4);
        let h = search_hints("has:re", &[]);
        assert_eq!(h[0].insert, "has:reaction ");
        assert!(search_hints("before:2024", &[]).is_empty());
    }
}
