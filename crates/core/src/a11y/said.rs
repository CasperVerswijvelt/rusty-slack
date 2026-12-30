//! What is said after something the person did changed the screen: a box emptied, a list
//! filtered, a file sent. Politely, once, and never beside a toast of the same.

use super::{plural, spoken_emoji};
use crate::uploads::PendingFileRow;
use crate::view::FileRow;
use crate::view_sidebar::{Show, Sort};
use crate::views::{UnreadFilter, UnreadSort};

/// "Save as draft" emptied the box.
pub const DRAFT_SAVED: &str = "Draft saved";
/// A saved draft replaced what the box held.
pub const DRAFT_OPENED: &str = "Draft opened";

/// A person added to or removed from a new message.
pub fn recipient_said(name: &str, added: bool) -> String {
    let did = if added { "added" } else { "removed" };
    format!("{name} {did}")
}

/// The destination picked in a dialog that moves the focus on.
pub fn chosen_said(name: &str) -> String {
    format!("{name} chosen")
}

/// A top item of the sidebar was hidden.
pub fn moved_to_more_said(label: &str) -> String {
    format!("{label} moved to More")
}

/// The filter of the sidebar, or of a section, was chosen.
pub fn show_said(show: Show) -> &'static str {
    match show {
        Show::All => "Showing all conversations",
        Show::Unreads => "Showing unreads only",
        Show::Mentions => "Showing mentions only",
        Show::Active => "Showing active conversations only",
    }
}

/// The sort of the sidebar, or of a section, was chosen.
pub fn sort_said(sort: Sort) -> &'static str {
    match sort {
        Sort::Alphabetical => "Sorted alphabetically",
        Sort::Recent => "Sorted by recent activity",
    }
}

pub fn muted_said(hidden: bool) -> &'static str {
    match hidden {
        true => "Muted conversations hidden",
        false => "Muted conversations shown",
    }
}

pub fn unreads_sort_said(sort: UnreadSort) -> String {
    format!("Sort: {}", sort.label())
}

pub fn unreads_filter_said(filter: UnreadFilter) -> String {
    format!("Filter: {}", filter.label())
}

/// The button that holds an emoji; `name` is "" without one.
pub fn emoji_button_label(name: &str) -> String {
    match name {
        "" => "Choose an emoji".into(),
        name => format!("Emoji: {}, change", spoken_emoji(name)),
    }
}

/// What a counter's number means: "12 characters left", "3 characters too many".
pub fn chars_left_label(left: i64) -> String {
    let n = u32::try_from(left.unsigned_abs()).unwrap_or(u32::MAX);
    let what = plural(n, "character", "characters");
    match left < 0 {
        true => format!("{what} too many"),
        false => format!("{what} left"),
    }
}

/// From this many left a field that cuts its text says so.
const NEAR_LIMIT: usize = 10;

/// How far towards its limit a field's text has been said to be, so that not every key is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LimitSaid(u8);

impl LimitSaid {
    /// `len` characters are typed of `max`: said on coming near the limit, and on reaching it.
    pub fn typed(&mut self, len: usize, max: usize) -> Option<String> {
        let left = max.saturating_sub(len);
        let level = match left {
            0 => 2,
            n if n <= NEAR_LIMIT => 1,
            _ => 0,
        };
        let further = level > self.0;
        self.0 = level;
        further.then(|| chars_left_label(left as i64))
    }
}

/// A send with `count` files went.
pub fn files_sent_said(count: usize) -> &'static str {
    match count {
        1 => "File sent",
        _ => "Files sent",
    }
}

/// The toast of a failed upload, its reason with it.
pub fn upload_failed_words(title: &str, why: &str) -> String {
    format!("Couldn't upload {title}. {why}")
}

/// The name of `file` in the names of its buttons: "report.pdf, 2 of 3" when its message holds
/// several files of that name.
pub fn file_said_name(files: &[FileRow], file: &FileRow) -> String {
    let named = files.iter().map(|f| (&f.id, f.name.as_str()));
    numbered(named, &file.id, &file.name)
}

/// As [`file_said_name`], among the files waiting to be sent.
pub fn pending_said_name(files: &[PendingFileRow], file: &PendingFileRow) -> String {
    let named = files.iter().map(|f| (&f.local_id, f.title.as_str()));
    numbered(named, &file.local_id, &file.title)
}

fn numbered<'a, I: PartialEq + 'a>(
    files: impl Iterator<Item = (&'a I, &'a str)>,
    id: &I,
    name: &str,
) -> String {
    let same: Vec<&I> = files.filter(|f| f.1 == name).map(|f| f.0).collect();
    match same.iter().position(|i| *i == id) {
        Some(at) if same.len() > 1 => format!("{name}, {} of {}", at + 1, same.len()),
        _ => name.to_string(),
    }
}

/// Why the link dialog's Save is disabled, told once the address was submitted or its field
/// left (`done`): a host still being typed is not wrong. Nothing for an empty field.
pub fn link_problem(address: &str, done: bool) -> Option<&'static str> {
    let typed = address.trim();
    let wrong = done && !typed.is_empty() && crate::link_url(typed).is_none();
    wrong.then_some("Enter a web address, such as example.com.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_say_one_short_sentence_each() {
        assert_eq!(recipient_said("Ana", true), "Ana added");
        assert_eq!(recipient_said("Ana", false), "Ana removed");
        assert_eq!(chosen_said("general"), "general chosen");
        assert_eq!(moved_to_more_said("Threads"), "Threads moved to More");
        assert_eq!(show_said(Show::Unreads), "Showing unreads only");
        assert_eq!(sort_said(Sort::Recent), "Sorted by recent activity");
        assert_eq!(muted_said(true), "Muted conversations hidden");
        assert_eq!(unreads_sort_said(UnreadSort::Newest), "Sort: Newest first");
        assert_eq!(
            unreads_filter_said(UnreadFilter::Mentions),
            "Filter: Mentions"
        );
        assert_eq!(files_sent_said(1), "File sent");
        assert_eq!(files_sent_said(2), "Files sent");
        assert_eq!(
            upload_failed_words("a.pdf", "Can't reach Slack."),
            "Couldn't upload a.pdf. Can't reach Slack."
        );
    }

    #[test]
    fn an_emoji_button_names_the_emoji_it_holds() {
        assert_eq!(emoji_button_label(""), "Choose an emoji");
        assert_eq!(emoji_button_label("palm_tree"), "Emoji: palm tree, change");
    }

    #[test]
    fn a_limit_is_said_near_it_and_at_it_only() {
        assert_eq!(chars_left_label(1), "1 character left");
        assert_eq!(chars_left_label(-3), "3 characters too many");
        let mut said = LimitSaid::default();
        assert_eq!(said.typed(89, 100), None);
        assert_eq!(said.typed(90, 100).as_deref(), Some("10 characters left"));
        assert_eq!(said.typed(91, 100), None);
        assert_eq!(said.typed(130, 100).as_deref(), Some("0 characters left"));
        assert_eq!(said.typed(100, 100), None);
        assert_eq!(said.typed(20, 100), None);
        assert_eq!(said.typed(95, 100).as_deref(), Some("5 characters left"));
    }

    #[test]
    fn a_link_problem_waits_until_the_address_is_submitted_or_left() {
        for typing in ["wikipedia.", "not an address", "exa"] {
            assert_eq!(link_problem(typing, false), None, "{typing:?}");
            assert!(link_problem(typing, true).is_some(), "{typing:?}");
        }
        assert_eq!(link_problem("example.com", true), None);
        assert_eq!(link_problem("  ", true), None);
    }
}
