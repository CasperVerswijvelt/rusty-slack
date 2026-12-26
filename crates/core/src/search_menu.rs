//! The menu under the search field: rows ready to draw, each with its action and the row that
//! starts selected. The jump window's matcher ranks the conversations ([`jump_results`]).

use crate::autocomplete::AcData;
use crate::jump::{JUMP_LIMIT, JumpItem, JumpKind, jump_results};
use crate::search_ui::{
    HintKind, SearchHint, has_filter, names_in_full, prefill_of, search_hints, word_at_caret,
};
use crate::sync::ViewState;
use chrono::NaiveDate;

/// The modifiers the empty field has height for, the first it lists: `in:`, `from:`, `before:`,
/// `after:` and `has:`, the last one cut halfway when more follow.
const USUAL_MODIFIERS: usize = 5;

/// Recent searches the empty field shows.
pub const SHOWN_SEARCHES: usize = 3;
/// Recent conversations the empty field shows: with the searches and the modifiers the whole
/// menu fits a 800 pt window.
pub const SHOWN_CONVERSATIONS: usize = 4;

/// How the menu opened: Cmd+K preselects a conversation, a click on the bar the first row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuOpen {
    Shortcut,
    Click,
}

/// What a modifier row draws as its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuModifier {
    From,
    In,
    Has,
    Date,
    With,
    /// `is:` and `is:thread`.
    Thread,
    /// `is:saved`.
    Saved,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MenuLead {
    Search,
    SearchInConversation,
    /// A recent search.
    Recent,
    Modifier(MenuModifier),
    /// A person, channel or group: its avatar, tile or count mark. A group has `members`.
    Conversation(JumpItem),
}

/// What Enter or a click on the row does.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    /// Put the text in the field and search it.
    Search(String),
    /// The same, with the open conversation's `in:` filter already in the text.
    SearchInConversation(String),
    /// Open the conversation (id).
    Open(String),
    /// Replace the word at the caret as the hint says.
    Complete(SearchHint),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuRow {
    /// Stable per row, for scrolling it into view.
    pub key: String,
    pub lead: MenuLead,
    /// Muted text before the label (`from:@`).
    pub pre: String,
    pub label: String,
    /// Chars of `label` to draw bold.
    pub hits: Vec<usize>,
    /// Muted text after a dot: a real name, a day, what a modifier takes.
    pub tail: String,
    pub action: MenuAction,
}

/// Rows are the bulk of a menu: boxing each would only add allocations.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum MenuItem {
    Heading(&'static str),
    Divider,
    Row(MenuRow),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchMenu {
    pub items: Vec<MenuItem>,
    /// The row that starts selected, counting rows only.
    pub selected: usize,
    /// The menu is as tall as its first items, this many, the last one halved when more
    /// follow, and scrolls to the rest. `None`: as tall as all of them.
    pub in_view: Option<usize>,
}

impl SearchMenu {
    pub fn rows(&self) -> impl Iterator<Item = &MenuRow> {
        self.items.iter().filter_map(|i| match i {
            MenuItem::Row(r) => Some(r),
            _ => None,
        })
    }
}

impl ViewState {
    /// The menu for the field holding `text` with its caret at byte `caret`. The text is
    /// private: never log it.
    /// `today` is what the offered dates count from.
    pub fn search_menu(
        &self,
        text: &str,
        caret: usize,
        open: MenuOpen,
        today: NaiveDate,
    ) -> SearchMenu {
        let items = self.jump_items();
        let current = self
            .selected
            .as_deref()
            .and_then(|id| items.iter().find(|i| i.id == id));
        search_menu(
            &items,
            &self.recents,
            &self.searches,
            current,
            text,
            caret,
            open,
            &self.autocomplete,
            today,
        )
    }
}

/// The menu over `items`, with `current` the open conversation, `searches` the recent ones
/// (newest first), `recents` the opened conversations and `known` what the cache holds.
#[allow(clippy::too_many_arguments)]
pub fn search_menu(
    items: &[JumpItem],
    recents: &[String],
    searches: &[String],
    current: Option<&JumpItem>,
    text: &str,
    caret: usize,
    open: MenuOpen,
    known: &AcData,
    today: NaiveDate,
) -> SearchMenu {
    let query = text.trim();
    let mut out: Vec<MenuItem> = Vec::new();
    let mut best: Option<String> = None;
    if query.is_empty() {
        let shown: Vec<&String> = searches.iter().take(SHOWN_SEARCHES).collect();
        if !shown.is_empty() {
            out.push(MenuItem::Heading("Recent searches"));
        }
        out.extend(shown.into_iter().map(|q| {
            MenuItem::Row(MenuRow {
                key: format!("recent-search-{q}"),
                lead: MenuLead::Recent,
                pre: String::new(),
                label: q.clone(),
                hits: Vec::new(),
                tail: String::new(),
                action: MenuAction::Search(q.clone()),
            })
        }));
        let convs = jump_results("", items, recents, SHOWN_CONVERSATIONS);
        if !convs.is_empty() {
            out.push(MenuItem::Heading("Recent conversations"));
        }
        best = convs.first().map(|r| r.item.id.clone());
        out.extend(
            convs
                .into_iter()
                .map(|r| MenuItem::Row(conv_row(r.item, r.matched))),
        );
        out.push(MenuItem::Heading("Narrow your search"));
        let hints = search_hints("", 0, items, today);
        let folded = hints.len().saturating_sub(USUAL_MODIFIERS);
        out.extend(
            hints
                .into_iter()
                .map(|h| MenuItem::Row(hint_row(h, "", items))),
        );
        let in_view = Some(out.len() - folded);
        return SearchMenu {
            in_view,
            ..finish(out, best, open)
        };
    }
    let caret = text.floor_char_boundary(caret.min(text.len()));
    let token = word_at_caret(text, caret);
    if let Some((_, value)) = token.split_once(':') {
        let hints = search_hints(text, caret, items, today);
        if !hints.is_empty() {
            // A name typed in full searches on Enter; longer names stay on offer under it.
            if names_in_full(text, caret, items, known) {
                out.push(MenuItem::Row(search_row(
                    "show",
                    MenuLead::Search,
                    "Show results for: ",
                    query,
                    MenuAction::Search(query.to_string()),
                )));
                out.push(MenuItem::Divider);
            }
            out.extend(
                hints
                    .into_iter()
                    .map(|h| MenuItem::Row(hint_row(h, value, items))),
            );
            return finish(out, None, open);
        }
    }
    out.push(MenuItem::Row(search_row(
        "show",
        MenuLead::Search,
        "Show results for: ",
        query,
        MenuAction::Search(query.to_string()),
    )));
    if let Some(c) = current {
        let scope = prefill_of(c);
        if !scope.is_empty() {
            let place = match c.kind {
                JumpKind::Channel | JumpKind::PrivateChannel => "channel",
                _ => "conversation",
            };
            out.push(MenuItem::Row(search_row(
                "show-scoped",
                MenuLead::SearchInConversation,
                &format!("Show results in this {place} for: "),
                query,
                MenuAction::SearchInConversation(format!("{scope}{query}")),
            )));
        }
    }
    // What the conversations match: the word at the caret when the text has filters.
    let q = if text.contains(':') { token } else { query };
    if !q.trim().is_empty() {
        let ranked = jump_results(q, items, recents, JUMP_LIMIT);
        // With a filter in the text Enter searches, as the text says what is wanted.
        if !has_filter(text) {
            best = ranked.first().map(|r| r.item.id.clone());
        }
        // The jump window's rows, grouped: people, channels, groups. Rank order inside.
        let group = |k: JumpKind| match k {
            JumpKind::Dm => 0,
            JumpKind::Channel | JumpKind::PrivateChannel => 1,
            JumpKind::GroupDm => 2,
        };
        let mut rows: Vec<_> = ranked.into_iter().collect();
        rows.sort_by_key(|r| group(r.item.kind));
        if !rows.is_empty() {
            out.push(MenuItem::Divider);
            out.extend(
                rows.into_iter()
                    .map(|r| MenuItem::Row(conv_row(r.item, r.matched))),
            );
        }
        let mods: Vec<MenuRow> = search_hints(text, caret, items, today)
            .into_iter()
            .filter(|h| h.kind == HintKind::Modifier)
            .take(2)
            .map(|h| hint_row(h, q, items))
            .collect();
        if !mods.is_empty() {
            out.push(MenuItem::Divider);
            out.extend(mods.into_iter().map(MenuItem::Row));
        }
    }
    finish(out, best, open)
}

/// Sets the start selection: the first row for a click; for the shortcut the row opening
/// conversation `best`, else the first row.
fn finish(items: Vec<MenuItem>, best: Option<String>, open: MenuOpen) -> SearchMenu {
    let at = |id: &str| {
        items
            .iter()
            .filter_map(|i| match i {
                MenuItem::Row(r) => Some(r),
                _ => None,
            })
            .position(|r| r.action == MenuAction::Open(id.to_string()))
    };
    let selected = match (open, &best) {
        (MenuOpen::Shortcut, Some(id)) => at(id).unwrap_or(0),
        _ => 0,
    };
    SearchMenu {
        items,
        selected,
        in_view: None,
    }
}

fn search_row(key: &str, lead: MenuLead, prefix: &str, query: &str, action: MenuAction) -> MenuRow {
    let start = prefix.chars().count();
    MenuRow {
        key: key.into(),
        lead,
        pre: String::new(),
        label: format!("{prefix}{query}"),
        hits: (start..start + query.chars().count()).collect(),
        tail: String::new(),
        action,
    }
}

fn conv_row(item: JumpItem, hits: Vec<usize>) -> MenuRow {
    let tail = match item.kind {
        JumpKind::Dm => item.second_name.clone(),
        JumpKind::GroupDm => item.last_message.clone(),
        _ => String::new(),
    };
    let tail = if tail == item.label {
        String::new()
    } else {
        tail
    };
    MenuRow {
        key: format!("conv-{}", item.id),
        pre: String::new(),
        label: item.label.clone(),
        hits,
        tail,
        action: MenuAction::Open(item.id.clone()),
        lead: MenuLead::Conversation(item),
    }
}

/// A completion row: `from:@Ann` is `from:@` then `Ann`; `value` is what was typed after the
/// colon, bold in the name.
fn hint_row(h: SearchHint, value: &str, items: &[JumpItem]) -> MenuRow {
    let (pre, label) = match h.label.split_once(':') {
        Some((m, rest)) if !rest.is_empty() => {
            let mark = if rest.starts_with(['@', '#']) {
                &rest[..1]
            } else {
                ""
            };
            (
                format!("{m}:{mark}"),
                rest.trim_start_matches(['@', '#']).to_string(),
            )
        }
        _ => (String::new(), h.label.clone()),
    };
    let kind = match h.kind {
        HintKind::Person => Some(JumpKind::Dm),
        HintKind::Channel => Some(JumpKind::Channel),
        HintKind::Modifier => None,
    };
    let found = kind.and_then(|k| {
        items.iter().find(|i| {
            i.label == label
                && (h.id.is_empty() || i.id == h.id)
                && match k {
                    JumpKind::Dm => i.kind == JumpKind::Dm,
                    _ => matches!(i.kind, JumpKind::Channel | JumpKind::PrivateChannel),
                }
        })
    });
    let value = value.trim_matches('"').trim_start_matches(['@', '#']);
    let hits = match found {
        Some(i) if !value.is_empty() => jump_results(value, std::slice::from_ref(i), &[], 1)
            .pop()
            .map(|r| r.matched)
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let (lead, tail) = match found {
        Some(i) => {
            let real = if i.second_name == i.label {
                String::new()
            } else {
                i.second_name.clone()
            };
            (MenuLead::Conversation(i.clone()), real)
        }
        None => {
            let name = h.label.trim_start_matches('-');
            let m = match name.split(':').next().unwrap_or("") {
                "from" => MenuModifier::From,
                "with" => MenuModifier::With,
                "is" if name == "is:saved" => MenuModifier::Saved,
                "is" => MenuModifier::Thread,
                "in" => MenuModifier::In,
                "has" => MenuModifier::Has,
                _ => MenuModifier::Date,
            };
            (MenuLead::Modifier(m), h.detail.clone())
        }
    };
    MenuRow {
        key: format!("hint-{}{}", h.label, h.id),
        lead,
        pre,
        label,
        hits,
        tail,
        action: MenuAction::Complete(h),
    }
}

#[cfg(test)]
mod tests;
