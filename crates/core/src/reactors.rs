//! Who reacted, as a reaction pill's tooltip names them.

use crate::mrkdwn::NameLookup;
use slack_store::ReactionRecord;

/// The most people a tooltip names, besides you; the rest are "others".
pub(crate) const NAMED_MAX: usize = 50;

/// "Ana, Ben, and you" in the order they reacted, `me` as "you"; "You (click to remove)" when
/// only you did. People whose name is not known yet are counted ("Ana and 1 other"); the bool
/// says there are some.
pub(crate) fn reactors(
    r: &ReactionRecord,
    me: Option<&str>,
    names: &impl NameLookup,
) -> (String, bool) {
    let mut who: Vec<String> = Vec::new();
    let mut unnamed = false;
    for (i, id) in r.users.iter().enumerate() {
        if me == Some(id) {
            who.push(if who.is_empty() { "You" } else { "you" }.into());
        } else if i < NAMED_MAX {
            match names.user(id) {
                Some(name) => who.push(name),
                None => unnamed = true,
            }
        }
    }
    let count = (r.count as usize).max(r.users.len());
    let others = count - who.len();
    if count == 1 && who == ["You"] {
        return ("You (click to remove)".into(), false);
    }
    if others > 0 {
        who.push(match (who.is_empty(), others) {
            (true, 1) => "1 person".into(),
            (true, n) => format!("{n} people"),
            // As Slack: over the limit the rest has no number.
            _ if count > NAMED_MAX => "others".into(),
            (false, 1) => "1 other".into(),
            (false, n) => format!("{n} others"),
        });
    }
    let who = match who.as_slice() {
        [a, b] => format!("{a} and {b}"),
        [first @ .., last] if !first.is_empty() => format!("{}, and {last}", first.join(", ")),
        _ => who.concat(),
    };
    (who, unnamed)
}
