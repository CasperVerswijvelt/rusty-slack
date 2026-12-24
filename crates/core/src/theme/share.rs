//! Theme strings, as Slack's users copy and paste them (`docs/reference/slack-themes.md`).

use std::fmt;

use crate::mrkdwn::Span;
use crate::rows::content::{BlockRow, ContextItem};
use crate::settings::Rgb;

/// The colours of a theme string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedTheme {
    /// Navigation, selected, presence, badge.
    pub colors: [Rgb; 4],
    /// Written as the old eight or ten colours.
    pub old_form: bool,
}

impl SharedTheme {
    /// Four colours as they are. Of the old eight or ten: column background, active item,
    /// active presence and mention badge.
    fn of(colors: &[Rgb]) -> Option<Self> {
        let (colors, old_form) = match *colors {
            [a, b, c, d] => ([a, b, c, d], false),
            [a, _, b, _, _, _, c, d] | [a, _, b, _, _, _, c, d, _, _] => ([a, b, c, d], true),
            _ => return None,
        };
        Some(SharedTheme { colors, old_form })
    }
}

/// Why a pasted string is no theme. Displays as the message the user reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeStringError {
    Empty,
    /// The start of the piece that is no colour.
    BadColor(String),
    WrongCount(usize),
}

/// How much of a bad piece the message quotes.
const QUOTED: usize = 20;

impl fmt::Display for ThemeStringError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "Paste a theme first."),
            Self::BadColor(piece) => write!(
                f,
                "\"{piece}\" is not a colour. Use six digits, like #611F69."
            ),
            Self::WrongCount(n) => write!(
                f,
                "A theme has 4 colours (8 or 10 in the old form), this has {n}."
            ),
        }
    }
}

impl std::error::Error for ThemeStringError {}

/// `#611F69,#1164A3,#007A5A,#E01E5A`.
pub fn theme_string(colors: [Rgb; 4]) -> String {
    colors.map(|c| c.to_hex().to_uppercase()).join(",")
}

/// Colours separated by commas or white space, each with or without `#`.
pub fn parse_theme(text: &str) -> Result<SharedTheme, ThemeStringError> {
    let colors = text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|piece| !piece.is_empty())
        .map(|piece| {
            Rgb::from_hex(piece)
                .ok_or_else(|| ThemeStringError::BadColor(piece.chars().take(QUOTED).collect()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if colors.is_empty() {
        return Err(ThemeStringError::Empty);
    }
    SharedTheme::of(&colors).ok_or(ThemeStringError::WrongCount(colors.len()))
}

/// The `#rrggbb` at byte `at`, and the byte after it.
fn color_at(text: &str, at: usize) -> Option<(Rgb, usize)> {
    let piece = text.get(at..at + 7)?;
    if !piece.starts_with('#') {
        return None;
    }
    Some((Rgb::from_hex(piece)?, at + 7))
}

/// The colour after a comma, with optional spaces around it, from byte `at`.
fn next_color(text: &str, at: usize) -> Option<(Rgb, usize)> {
    let rest = text[at..].trim_start_matches(' ').strip_prefix(',')?;
    color_at(text, text.len() - rest.trim_start_matches(' ').len())
}

/// A comma and another `#` item, of any length, beside the list at `start..end`.
fn list_goes_on(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].trim_end_matches(' ').strip_suffix(',');
    let before = before.and_then(|rest| {
        let rest = rest.trim_end_matches(' ');
        rest.rsplit(|c: char| c == ',' || c.is_whitespace()).next()
    });
    let after = text[end..].trim_start_matches(' ').strip_prefix(',');
    before.is_some_and(|item| item.starts_with('#'))
        || after.is_some_and(|rest| rest.trim_start_matches(' ').starts_with('#'))
}

/// The first theme written in a message: a whole list of `#` colours separated by commas, not
/// glued to a letter, digit or further colour.
pub fn theme_in_text(text: &str) -> Option<SharedTheme> {
    let mut done = 0;
    for (start, _) in text.match_indices('#') {
        // A list is read once, so the end of a longer one is no theme of its own.
        if start < done {
            continue;
        }
        let Some((first, mut end)) = color_at(text, start) else {
            continue;
        };
        let mut colors = vec![first];
        while let Some((c, after)) = next_color(text, end) {
            colors.push(c);
            end = after;
        }
        done = end;
        let glued = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        if glued(text[..start].chars().next_back())
            || glued(text[end..].chars().next())
            || color_at(text, end).is_some()
            || list_goes_on(text, start, end)
        {
            continue;
        }
        if let Some(theme) = SharedTheme::of(&colors) {
            return Some(theme);
        }
    }
    None
}

/// The theme a message offers: the first one in its text, else in its blocks' text. Code is
/// not read.
pub(crate) fn theme_in_message(spans: &[Span], blocks: &[BlockRow]) -> Option<SharedTheme> {
    let in_blocks = blocks.iter().flat_map(|b| -> Vec<&Span> {
        match b {
            BlockRow::Section { spans, fields, .. } => {
                spans.iter().chain(fields.iter().flatten()).collect()
            }
            BlockRow::Header(spans) => spans.iter().collect(),
            BlockRow::Context(items) => items
                .iter()
                .filter_map(|i| match i {
                    ContextItem::Text(spans) => Some(spans),
                    ContextItem::Image { .. } => None,
                })
                .flatten()
                .collect(),
            _ => Vec::new(),
        }
    });
    spans.iter().chain(in_blocks).find_map(|s| match s {
        Span::Text { text, style } if !style.code => theme_in_text(text),
        _ => None,
    })
}
