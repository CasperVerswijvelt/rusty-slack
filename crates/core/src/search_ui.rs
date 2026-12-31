//! What the search field decides for the UI: the text Cmd+F prefills for the open conversation,
//! and the hints under the field while typing.

use crate::autocomplete::{AcData, AcPerson};
use crate::jump::{JumpItem, JumpKind, jump_results};
use crate::media::MediaKey;
use crate::search::{date, during};
use crate::sync::{ConvView, ViewState};
use chrono::NaiveDate;
use std::sync::Arc;
use values::values;

mod values;

/// Hints a dropdown lists at most.
pub const HINT_LIMIT: usize = MODIFIERS.len();

/// Modifiers the field offers: name and what follows it.
const MODIFIERS: [(&str, &str); 9] = [
    ("in:", "a channel or conversation"),
    ("from:", "a person"),
    ("before:", "a date"),
    ("after:", "a date"),
    ("has:", "link, file, reaction or pin"),
    ("with:", "a person in a thread or DM"),
    ("is:", "thread or saved"),
    ("on:", "a date"),
    ("during:", "a week, month or year"),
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
    /// A person's direct message; empty for the other hints.
    pub id: String,
    /// What the line shows: `from:`, `from:@Ann Lee`, `in:#general`.
    pub label: String,
    /// A word on what the hint is for; empty for people and channels.
    pub detail: String,
    /// The whole field text after the hint is picked.
    pub insert: String,
    /// Where the caret goes in `insert`: after the hint, before the rest of the field.
    pub caret: usize,
    /// A person's picture and, without one, the tile's text; empty for the other hints.
    pub avatar: Option<MediaKey>,
    pub tile: String,
}

impl ConvView {
    /// The list of a jumped window shows its end (`at_end`) with newer messages on Slack: the
    /// channel and its last loaded ts to load newer for, unless that page was `asked` already.
    pub fn wants_newer(&self, at_end: bool, asked: Option<&str>) -> Option<(String, String)> {
        let last = self.messages.last()?.ts.as_str();
        if !(at_end && self.has_newer) || asked == Some(last) {
            return None;
        }
        Some((self.selected.clone()?, last.to_owned()))
    }
}

impl ViewState {
    /// What Cmd+F puts in the field: `in:#channel ` or `in:@person ` for the open conversation,
    /// empty when there is none or it is a group DM.
    pub fn search_prefill(&self) -> String {
        let Some(id) = self.selected.as_deref() else {
            return String::new();
        };
        let item = self.jump_items().into_iter().find(|i| i.id == id);
        item.map_or_else(String::new, |i| prefill_of(&i))
    }
}

/// The `in:` filter that scopes a search to `item`; empty for a group DM.
pub(crate) fn prefill_of(item: &JumpItem) -> String {
    match item.kind {
        JumpKind::Channel | JumpKind::PrivateChannel => format!("in:#{} ", item.label),
        JumpKind::Dm => format!("in:@{} ", quoted(written(item))),
        JumpKind::GroupDm => String::new(),
    }
}

/// The text for a direct message's person ([`JumpItem::search_name`]), else the shown name.
fn written(item: &JumpItem) -> &str {
    match item.search_name.as_str() {
        "" => &item.label,
        name => name,
    }
}

/// `name`, in quotes when it holds a space.
pub(crate) fn quoted(name: &str) -> String {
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

/// The word the caret (byte `caret`) is in, up to the caret.
pub(crate) fn word_at_caret(text: &str, caret: usize) -> &str {
    &text[last_token_start(&text[..caret])..caret]
}

/// Whether `text` holds a filter with a value: a word like `from:@Ann`, `-in:#general` or
/// `has:link`. Quoted names count as one word.
pub(crate) fn has_filter(text: &str) -> bool {
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let start = at + (rest.len() - rest.trim_start().len());
        if start >= text.len() {
            break;
        }
        let end = token_end(text, start);
        let word = &text[start..end];
        if let Some((name, value)) = word.split_once(':') {
            let name = name.strip_prefix('-').unwrap_or(name).to_lowercase();
            let known = MODIFIERS
                .iter()
                .any(|(m, _)| m.trim_end_matches(':') == name);
            if known && !value.trim_matches('"').is_empty() {
                return true;
            }
        }
        at = end.max(start + 1);
    }
    false
}

/// Where the word of `text` that starts at `start` ends: before the next space outside quotes.
fn token_end(text: &str, start: usize) -> usize {
    let mut open = false;
    for (i, c) in text[start..].char_indices() {
        match c {
            '"' => open = !open,
            c if c.is_whitespace() && !open => return start + i,
            _ => {}
        }
    }
    text.len()
}

/// Whether the word the caret (byte `caret`) is in is a filter whose value is complete: `me`
/// after `from:` or `with:`, a `has:` or `is:` value, a date or period, or the whole name of a sidebar entry (`items`), of a loaded
/// user or channel, or of any user the disk cache held at launch (`known`). It needs no
/// completion, so Enter can search.
pub(crate) fn names_in_full(text: &str, caret: usize, items: &[JumpItem], known: &AcData) -> bool {
    let start = last_token_start(&text[..caret]);
    let word = &text[start..token_end(text, start).max(caret)];
    let Some((name, value)) = word.split_once(':') else {
        return false;
    };
    let mark = value.chars().next().filter(|c| matches!(c, '@' | '#'));
    let value = value[mark.map_or(0, char::len_utf8)..]
        .trim_matches('"')
        .to_lowercase();
    if value.is_empty() {
        return false;
    }
    let is = |n: &str| n.chars().flat_map(char::to_lowercase).eq(value.chars());
    let listed = |person: bool| {
        items.iter().any(|i| {
            i.kind != JumpKind::GroupDm
                && (i.kind == JumpKind::Dm) == person
                && (is(&i.label) || is(written(i)))
        })
    };
    let named = |p: &Arc<AcPerson>| is(&p.name) || is(&p.handle) || is(&p.real_name);
    let person = || {
        mark != Some('#')
            && (listed(true)
                || known.people.iter().any(named)
                || known.former_people.iter().any(named)
                || known.cached_names.contains(&value))
    };
    let channel =
        || mark != Some('@') && (listed(false) || known.channels.iter().any(|c| is(&c.name)));
    match name.to_lowercase().as_str() {
        "from" | "-from" | "with" => (value == "me" && mark != Some('#')) || person(),
        "in" | "-in" => person() || channel(),
        "has" => mark.is_none() && HAS_VALUES.contains(&value.as_str()),
        "is" => mark.is_none() && matches!(value.as_str(), "thread" | "saved"),
        // Whether a value reads as a date does not depend on the day.
        "before" | "after" | "on" => date(&value, NaiveDate::default()).is_some(),
        "during" => during(&value, NaiveDate::default()).is_some(),
        _ => false,
    }
}

/// The hints for the field holding `text` with its caret at byte `caret`, for the word at the
/// caret. Picking one replaces only that word. `items` are the conversations people and
/// channels are taken from, `today` what the offered dates count from.
pub fn search_hints(
    text: &str,
    caret: usize,
    items: &[JumpItem],
    today: NaiveDate,
) -> Vec<SearchHint> {
    let caret = text.floor_char_boundary(caret.min(text.len()));
    let start = last_token_start(&text[..caret]);
    let end = token_end(text, start).max(caret);
    let (head, token, tail) = (&text[..start], &text[start..end], &text[end..]);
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
            "with" if neg.is_empty() => people(head, neg, "with", value, items, &mut out),
            "in" => {
                if !value.starts_with('@') {
                    channels(head, neg, value, items, &mut out);
                }
                if !value.starts_with('#') {
                    people(head, neg, "in", value, items, &mut out);
                }
            }
            _ if neg.is_empty() => {
                for (v, detail) in values(&name, value, today) {
                    out.push(hint(
                        HintKind::Modifier,
                        format!("{name}:{v}"),
                        &detail,
                        format!("{head}{name}:{} ", quoted(&v)),
                    ));
                }
            }
            _ => {}
        }
    } else {
        let lower = token.to_lowercase();
        for (name, detail) in MODIFIERS.iter().filter(|(n, _)| n.starts_with(&lower)) {
            out.push(hint(
                HintKind::Modifier,
                (*name).into(),
                detail,
                format!("{head}{name}"),
            ));
        }
        if !token.is_empty() {
            people(head, "", "from", token, items, &mut out);
            channels(head, "", token, items, &mut out);
        }
    }
    out.truncate(HINT_LIMIT);
    for h in &mut out {
        h.caret = h.insert.len();
        // The hint's own trailing space stands in for the one that follows the word.
        let rest = if h.insert.ends_with(' ') {
            tail.strip_prefix(' ').unwrap_or(tail)
        } else {
            tail
        };
        h.insert.push_str(rest);
    }
    out
}

fn hint(kind: HintKind, label: String, detail: &str, insert: String) -> SearchHint {
    SearchHint {
        kind,
        id: String::new(),
        label,
        detail: detail.into(),
        insert,
        caret: 0,
        avatar: None,
        tile: String::new(),
    }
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
        let name = quoted(written(&r.item));
        let mut h = hint(
            HintKind::Person,
            format!("{neg}{modifier}:@{}", r.item.label),
            "",
            format!("{head}{neg}{modifier}:@{name} "),
        );
        h.id = r.item.id.clone();
        h.avatar = r.item.avatar.clone();
        h.tile = r.item.tile.clone();
        out.push(h);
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
        out.push(hint(
            HintKind::Channel,
            format!("{neg}in:#{}", r.item.label),
            "",
            format!("{head}{neg}in:#{} ", r.item.label),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConvView;
    use crate::autocomplete::{AcChannel, AcData, AcPerson};
    use crate::view::{ChannelKind, ChannelRow, SidebarSection};

    /// The hints with the caret at the end of the field.
    fn hints(text: &str, items: &[JumpItem]) -> Vec<SearchHint> {
        search_hints(text, text.len(), items, today())
    }

    fn today() -> chrono::NaiveDate {
        chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()
    }

    fn row(id: &str, name: &str, kind: ChannelKind) -> ChannelRow {
        ChannelRow {
            id: id.into(),
            peer: None,
            name: name.into(),
            kind,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: false,
            last_activity: None,
            member_count: 0,
            muted: false,
            presence: None,
            out_of_sight: false,
            starred: false,
            a11y_label: String::new(),
            status: None,
            general: false,
            second_name: String::new(),
            search_name: String::new(),
            last_message: String::new(),
            aliases: Vec::new(),
            home: crate::SectionKind::Channels,
            vip: false,
            vip_can_change: false,
            lifted_from: None,
        }
    }

    fn view(selected: &str) -> ViewState {
        ViewState {
            sections: vec![SidebarSection {
                title: "All".into(),
                rows: vec![
                    row("C1", "general", ChannelKind::Channel),
                    row("D1", "Ann Lee", ChannelKind::Im),
                    row("D2", "bob", ChannelKind::Im),
                    row("G1", "ann, bob", ChannelKind::Mpim),
                    row("C2", "random", ChannelKind::Channel),
                ],
                id: "channels".into(),
                kind: crate::SectionKind::Channels,
                collapsed: false,
                show: None,
                effective_show: Default::default(),
                can_rename: false,
                can_delete: false,
                emoji: None,
                sort: None,
                effective_sort: Default::default(),
                can_move_up: false,
                can_move_down: false,
            }],
            open: ConvView {
                selected: Some(selected.into()),
                ..Default::default()
            },
            ..ViewState::default()
        }
    }

    #[test]
    fn wants_newer_asks_once_per_page() {
        let msg = |ts: &str| crate::view::MessageRow {
            ts: ts.into(),
            only_emoji: false,
            author: String::new(),
            time_label: String::new(),
            dated_time: None,
            full_time: String::new(),
            date_label: String::new(),
            day: None,
            show_header: true,
            spans: vec![],
            edited: false,
            reply_count: 0,
            repliers: Vec::new(),
            last_reply: None,
            reactions: vec![],
            avatar: None,
            avatar_emoji: None,
            app: false,
            files: vec![],
            notes: Vec::new(),
            me: false,
            is_own: false,
            countable: false,
            edit_text: None,
            edit_doc: None,
            broadcast: false,
            root_preview: None,
            thread_ts: None,
            new_divider: false,
            membership: None,
            run: None,
            send_state: crate::SendState::Sent,
            local_id: None,
            saved: false,
            reminder: false,
            attachments: vec![],
            blocks: vec![],
            pinned_by: None,
            author_status: None,
            author_id: None,
            theme: None,
            keyword_hits: vec![],
        };
        let mut v = view("C1");
        v.has_newer = true;
        v.messages = vec![msg("1.0").into(), msg("2.0").into()];
        let want = Some(("C1".to_string(), "2.0".to_string()));
        assert_eq!(v.wants_newer(true, None), want);
        assert_eq!(v.wants_newer(false, None), None, "not at the end");
        assert_eq!(v.wants_newer(true, Some("2.0")), None, "page asked");
        assert_eq!(v.wants_newer(true, Some("1.0")), want, "a new page");
        v.has_newer = false;
        assert_eq!(v.wants_newer(true, None), None);
        v.has_newer = true;
        v.messages.clear();
        assert_eq!(v.wants_newer(true, None), None);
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
        let h = hints("", &[]);
        let labels: Vec<_> = h.iter().map(|h| h.label.as_str()).collect();
        let all = [
            "in:", "from:", "before:", "after:", "has:", "with:", "is:", "on:", "during:",
        ];
        assert_eq!(labels, all);
        assert_eq!(h[1].insert, "from:");
    }

    #[test]
    fn a_modifier_replaces_only_the_last_word() {
        let h = hints("lunch in:#general fr", &[]);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].insert, "lunch in:#general from:");
        // After a space the next word starts empty: all modifiers again, text kept.
        let h = hints("lunch ", &[]);
        assert_eq!(h[0].insert, "lunch in:");
    }

    #[test]
    fn from_lists_people_and_in_lists_channels() {
        let items = view("C1").jump_items();
        let h = hints("from:a", &items);
        assert_eq!(h[0].label, "from:@Ann Lee");
        assert_eq!(h[0].insert, "from:@\"Ann Lee\" ");
        assert!(h.iter().all(|h| h.kind == HintKind::Person));
        let h = hints("x in:ran", &items);
        assert_eq!(h[0].label, "in:#random");
        assert_eq!(h[0].insert, "x in:#random ");
        let h = hints("-from:b", &items);
        assert_eq!(h[0].insert, "-from:@bob ");
        // A quoted name with a space still matches.
        let h = hints("from:\"Ann L", &items);
        assert_eq!(h[0].insert, "from:@\"Ann Lee\" ");
    }

    #[test]
    fn a_plain_word_offers_people_and_channels() {
        let items = view("C1").jump_items();
        let h = hints("ran", &items);
        assert!(h.iter().any(|h| h.insert == "in:#random "));
        let h = hints("bo", &items);
        assert!(h.iter().any(|h| h.insert == "from:@bob "));
        // Nothing matches: no hints.
        assert!(hints("zzzz", &items).is_empty());
    }

    #[test]
    fn has_lists_its_values() {
        let h = hints("has:", &[]);
        assert_eq!(h.len(), 4);
        let h = hints("has:re", &[]);
        assert_eq!(h[0].insert, "has:reaction ");
        assert!(hints("-is:", &[]).is_empty());
        assert!(hints("-with:a", &view("C1").jump_items()).is_empty());
    }

    /// Label, what the line says and what picking it puts in the field.
    fn rows(text: &str) -> Vec<(String, String, String)> {
        let h = hints(text, &view("C1").jump_items());
        h.into_iter()
            .map(|h| (h.label, h.detail, h.insert))
            .collect()
    }

    fn line(label: &str, detail: &str, insert: &str) -> (String, String, String) {
        (label.into(), detail.into(), insert.into())
    }

    #[test]
    fn with_lists_people() {
        let h = rows("x with:a");
        assert_eq!(h[0], line("with:@Ann Lee", "", "x with:@\"Ann Lee\" "));
    }

    #[test]
    fn is_lists_thread_and_saved() {
        assert_eq!(
            rows("is:"),
            [
                line("is:thread", "replies in threads", "is:thread "),
                line("is:saved", "your saved items", "is:saved "),
            ]
        );
        assert_eq!(rows("is:s").len(), 1);
    }

    #[test]
    fn date_modifiers_offer_days_with_what_they_mean() {
        for m in ["before", "after", "on"] {
            let at = |v: &str, d: &str| line(&format!("{m}:{v}"), d, &format!("{m}:{v} "));
            assert_eq!(
                rows(&format!("{m}:")),
                [
                    at("today", "Dec 24"),
                    at("yesterday", "Dec 23"),
                    at("2026-12-17", "A week ago"),
                    at("2026-11-24", "A month ago"),
                ]
            );
        }
        assert_eq!(rows("on:Tod"), [line("on:today", "Dec 24", "on:today ")]);
        // A day typed by hand is never offered another.
        for text in ["on:2", "on:2026-1", "on:2026-12-24", "before:2026-12"] {
            assert!(rows(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn during_offers_periods() {
        let q = |v: &str, d: &str| {
            let text = format!("during:\"{v}\"");
            line(&format!("during:{v}"), d, &format!("{text} "))
        };
        assert_eq!(
            rows("during:"),
            [
                q("this week", "Dec 21 to Dec 27"),
                q("this month", "December 2026"),
                q("last month", "November 2026"),
                q("this year", "2026"),
                q("last year", "2025"),
            ]
        );
        assert_eq!(rows("during:\"this m"), [q("this month", "December 2026")]);
        for text in ["during:aug", "during:2026"] {
            assert!(rows(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_complete_value_is_full() {
        let v = cached();
        for text in [
            "with:me",
            "with:@Bob",
            "is:thread",
            "is:saved",
            "on:today",
            "before:yesterday",
            "after:2026-12-24",
            "during:\"this week\"",
            "during:august",
            "during:2026",
        ] {
            assert!(full(&v, text), "{text}");
            assert!(has_filter(text), "{text}");
        }
        for text in ["with:@Bo", "is:thr", "on:tod", "during:\"this", "-is:saved"] {
            assert!(!full(&v, text), "{text}");
        }
    }

    #[test]
    fn hints_use_word_at_caret() {
        // The caret inside the first word: only that word is replaced, the rest stays.
        let h = search_hints("fr in:#general", 2, &[], today());
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].insert, "from: in:#general");
        assert_eq!(h[0].caret, 5);
        // A caret in the middle of a middle word.
        let items = view("C1").jump_items();
        let h = search_hints("x in:ran tail", 7, &items, today());
        assert_eq!(h[0].insert, "x in:#random tail");
        assert_eq!(h[0].caret, "x in:#random ".len());
        // A caret in a later word does not look at the earlier ones.
        let h = search_hints("from:bob has:", "from:bob has:".len(), &[], today());
        assert!(h.iter().all(|h| h.label.starts_with("has:")));
    }
    /// Whether the value of `text`'s last word is complete.
    fn full(v: &ViewState, text: &str) -> bool {
        names_in_full(text, text.len(), &v.jump_items(), &v.autocomplete)
    }

    /// DMs with James and Bobby, a channel #devops; Bob, Carol and #dev are only cached.
    fn cached() -> ViewState {
        let mut v = view("C1");
        v.sections[0].rows = vec![
            row("D1", "James", ChannelKind::Im),
            row("D2", "Bobby", ChannelKind::Im),
            row("C3", "devops", ChannelKind::Channel),
        ];
        let person = |id: &str, name: &str, real: &str, handle: &str| AcPerson {
            id: id.into(),
            name: name.into(),
            real_name: real.into(),
            handle: handle.into(),
            ..AcPerson::default()
        };
        v.autocomplete = std::sync::Arc::new(AcData {
            people: Arc::new(vec![person("U1", "Bob", "Robert Ray", "bray").into()]),
            former_people: Arc::new(vec![person("U2", "Jam", "Jam Old", "jold").into()]),
            channels: vec![AcChannel {
                name: "dev".into(),
                ..AcChannel::default()
            }],
            ..AcData::default()
        });
        v
    }

    #[test]
    fn me_is_a_full_name_for_from() {
        let v = cached();
        for text in ["from:me", "from:@me", "-from:Me"] {
            assert!(full(&v, text), "{text}");
        }
        // Not where Slack wants a conversation.
        for text in ["in:#me", "in:me", "from:#me"] {
            assert!(!full(&v, text), "{text}");
        }
    }

    #[test]
    fn a_name_known_in_the_cache_is_full() {
        let v = cached();
        for text in [
            "from:@Bob",
            "from:bray",
            "from:@\"robert ray\"",
            "from:@jam",
            "from:jold",
            "in:@Bob",
            "in:#Dev",
            "in:dev",
        ] {
            assert!(full(&v, text), "{text}");
        }
        // A part of a name, or a name of the other sort, is completed.
        for text in ["from:@Bo", "in:#de", "from:dev", "in:@dev", "in:#Bob"] {
            assert!(!full(&v, text), "{text}");
        }
    }

    #[test]
    fn enter_keeps_a_complete_name_over_a_longer_one() {
        let v = cached();
        for text in ["from:me", "from:@me", "from:@Bob"] {
            let menu = v.search_menu(text, text.len(), crate::MenuOpen::Click, today());
            let first = menu.rows().next().expect("a row");
            assert_eq!(first.key, "show", "{text}");
        }
    }
}
