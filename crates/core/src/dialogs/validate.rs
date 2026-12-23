//! The checks of a form before it is sent.

use super::input::{Body, HeldInputs, Input, InputKind};
use crate::interact::Choice;
use slack_api::TextInputKind;
use slack_store::ElementRecord;
use std::cmp::Ordering;
use std::collections::BTreeMap;

pub(super) const UNSUPPORTED: &str = "This field can't be filled in here.";
/// On top of a form that cannot be sent from here.
pub(super) const BLOCKED: &str =
    "This form has a required field that can't be filled in here. Use Slack to send it.";
const REQUIRED: &str = "Fill this in";

/// A required field that is not supported: the form cannot be sent.
pub(super) fn blocked(body: &Body) -> bool {
    body.inputs()
        .any(|i| !i.optional && matches!(i.kind, InputKind::Unsupported))
}

/// What is wrong, by block id.
pub(super) fn check(body: &Body, held: &HeldInputs) -> BTreeMap<String, String> {
    body.inputs()
        .filter_map(|i| Some((i.block_id.clone(), check_input(i, i.choice(held).as_ref())?)))
        .collect()
}

fn check_input(input: &Input, choice: Option<&Choice>) -> Option<String> {
    if filled(choice) == 0 {
        return match input.kind {
            _ if input.optional => None,
            InputKind::Unsupported => Some(UNSUPPORTED.into()),
            _ => Some(REQUIRED.into()),
        };
    }
    match (&input.kind, choice?) {
        (InputKind::Text { limits, .. }, Choice::Text(t)) => check_text(limits, t.trim()),
        (InputKind::Element(ElementRecord::Select(s)), _) => {
            let max = s
                .max_selected
                .filter(|max| filled(choice) > *max as usize)?;
            Some(format!("Choose at most {max}"))
        }
        _ => None,
    }
}

/// How many things are chosen; 1 for a text, 0 for nothing.
pub(super) fn filled(choice: Option<&Choice>) -> usize {
    match choice {
        None | Some(Choice::Cleared) => 0,
        Some(Choice::Text(t)) => usize::from(!t.trim().is_empty()),
        Some(Choice::Options(list)) => list.len(),
        Some(Choice::Users(l) | Choice::Conversations(l) | Choice::Channels(l)) => l.len(),
        Some(Choice::Press | Choice::Date(_) | Choice::Time(_) | Choice::DateTime(_)) => 1,
    }
}

/// `t` is what gets sent: trimmed and not empty.
fn check_text(limits: &TextInputKind, t: &str) -> Option<String> {
    let characters = |n: u32| format!("{n} character{}", if n == 1 { "" } else { "s" });
    match limits {
        TextInputKind::Plain {
            min_length,
            max_length,
            ..
        } => {
            let n = t.chars().count();
            if let Some(min) = min_length.filter(|min| n < *min as usize) {
                return Some(format!("Use at least {}", characters(min)));
            }
            let max = max_length.filter(|max| n > *max as usize)?;
            Some(format!("Use at most {}", characters(max)))
        }
        TextInputKind::Number { decimal, min, max } => {
            let Some(n) = Decimal::parse(t) else {
                return Some(match decimal {
                    true => "Enter a number, such as 12 or 1.5".into(),
                    false => "Enter a whole number".into(),
                });
            };
            if !decimal && t.contains('.') {
                return Some("Enter a whole number".into());
            }
            let past = |limit: &Option<String>, side| {
                let limit = limit.as_deref()?.trim();
                (n.compare(&Decimal::parse(limit)?) == side).then(|| limit.to_string())
            };
            past(min, Ordering::Less)
                .map(|min| format!("Enter {min} or more"))
                .or_else(|| past(max, Ordering::Greater).map(|max| format!("Enter {max} or less")))
        }
        TextInputKind::Email => {
            (!is_email(t)).then(|| "Enter an email address, such as ana@example.com".into())
        }
        TextInputKind::Url => {
            (!is_url(t)).then(|| "Enter a full link, such as https://example.com".into())
        }
    }
}

fn is_email(t: &str) -> bool {
    let Some((name, host)) = t.rsplit_once('@') else {
        return false;
    };
    !name.is_empty()
        && !t.contains(char::is_whitespace)
        && !name.contains('@')
        && host.contains('.')
        && host.split('.').all(|part| !part.is_empty())
}

fn is_url(t: &str) -> bool {
    !t.contains(char::is_whitespace)
        && ["http://", "https://"]
            .iter()
            .any(|s| t.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)))
        && url::Url::parse(t).is_ok_and(|u| u.has_host())
}

/// A decimal number of any length, compared exactly.
struct Decimal<'a> {
    negative: bool,
    /// Without leading zeros.
    whole: &'a str,
    /// Without trailing zeros.
    fraction: &'a str,
}

impl<'a> Decimal<'a> {
    /// `12`, `-3` or `1.5`.
    fn parse(t: &'a str) -> Option<Self> {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let (negative, t) = match t.strip_prefix('-') {
            Some(t) => (true, t),
            None => (false, t),
        };
        let (whole, fraction) = match t.split_once('.') {
            Some((whole, fraction)) if digits(fraction) => (whole, fraction),
            Some(_) => return None,
            None => (t, ""),
        };
        if !digits(whole) {
            return None;
        }
        let whole = whole.trim_start_matches('0');
        let fraction = fraction.trim_end_matches('0');
        Some(Self {
            negative: negative && !(whole.is_empty() && fraction.is_empty()),
            whole,
            fraction,
        })
    }

    fn compare(&self, other: &Self) -> Ordering {
        let size = |d: &Self| (d.whole.len(), d.whole.to_string(), d.fraction.to_string());
        match (self.negative, other.negative) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => size(self).cmp(&size(other)),
            (true, true) => size(other).cmp(&size(self)),
        }
    }
}
