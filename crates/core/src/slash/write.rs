//! The arguments of the commands that write: who or what they name. A name that could mean two
//! is never picked from.

use crate::richtext::{Doc, DocBlock, Inline};

/// Where `/msg` goes, as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum To {
    User(String),
    Channel(String),
    /// `@` and the text after it: the name and the message.
    Person(String),
    /// `#name`, lowercase, without the `#`.
    Named(String),
}

/// The target at the start of `args`, and the message after it. A typed person keeps the name
/// in the message until [`match_names`] says how long it is.
pub(crate) fn target(args: &Doc) -> Option<(To, Doc)> {
    let DocBlock::Paragraph(line) = args.blocks.first()? else {
        return None;
    };
    let (to, used) = match line.first()? {
        Inline::User(id, _) => (To::User(id.clone()), None),
        Inline::Channel(id, _) => (To::Channel(id.clone()), None),
        Inline::Text { text, .. } if text.starts_with('@') && text.len() > 1 => {
            (To::Person(text[1..].into()), Some(1))
        }
        Inline::Text { text, .. } if text.starts_with('#') => {
            let end = text.find(char::is_whitespace).unwrap_or(text.len());
            if end == 1 {
                return None;
            }
            (To::Named(text[1..end].to_lowercase()), Some(end))
        }
        _ => return None,
    };
    Some((to, strip(args, used)))
}

/// `doc` without its first inline, or without the first `bytes` of that text, and without the
/// spaces that were between.
pub(crate) fn strip(doc: &Doc, bytes: Option<usize>) -> Doc {
    let mut doc = doc.clone();
    let Some(DocBlock::Paragraph(line)) = doc.blocks.first_mut() else {
        return doc;
    };
    match (bytes, line.first_mut()) {
        (Some(n), Some(Inline::Text { text, .. })) => {
            text.drain(..n.min(text.len()));
        }
        (None, Some(_)) => {
            line.remove(0);
        }
        _ => {}
    }
    while let Some(Inline::Text { text, .. }) = line.first_mut() {
        let rest = text.trim_start();
        if rest.is_empty() {
            line.remove(0);
            continue;
        }
        *text = rest.into();
        break;
    }
    if line.is_empty() {
        doc.blocks.remove(0);
    }
    doc
}

/// Who `text` starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Matched {
    No,
    /// Their id, and how many bytes of `text` are their name.
    One(String, usize),
    Several,
}

/// The one person whose name `text` starts with, as whole words and in any case. `people` are
/// (id, one of their names); one person may come once per name.
pub(crate) fn match_names<'a>(
    text: &str,
    people: impl Iterator<Item = (&'a str, &'a str)>,
) -> Matched {
    let mut found: Option<(&str, usize)> = None;
    for (id, name) in people {
        let Some(len) = starts_with_name(text, name) else {
            continue;
        };
        match &mut found {
            Some((other, _)) if *other != id => return Matched::Several,
            Some((_, longest)) => *longest = len.max(*longest),
            None => found = Some((id, len)),
        }
    }
    match found {
        Some((id, len)) => Matched::One(id.into(), len),
        None => Matched::No,
    }
}

fn starts_with_name(text: &str, name: &str) -> Option<usize> {
    let count = name.chars().count();
    if count == 0 {
        return None;
    }
    let end = match text.char_indices().nth(count) {
        Some((at, next)) if next.is_whitespace() => at,
        Some(_) => return None,
        None if text.chars().count() == count => text.len(),
        None => return None,
    };
    (text[..end].to_lowercase() == name.to_lowercase()).then_some(end)
}

/// The id when `doc` is one mention and spaces.
pub(crate) fn only_mention(doc: &Doc) -> Option<&str> {
    let [DocBlock::Paragraph(line)] = doc.blocks.as_slice() else {
        return None;
    };
    let mut found = None;
    for inline in line {
        match inline {
            Inline::User(id, _) if found.is_none() => found = Some(id.as_str()),
            Inline::Text { text, .. } if text.trim().is_empty() => {}
            _ => return None,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Inline {
        Inline::Text {
            text: t.into(),
            style: Default::default(),
        }
    }

    fn doc(line: Vec<Inline>) -> Doc {
        Doc {
            blocks: vec![DocBlock::Paragraph(line)],
        }
    }

    #[test]
    fn the_target_is_what_comes_first_and_the_rest_is_the_message() {
        let pill = Inline::User("U1".into(), Default::default());
        assert_eq!(
            target(&doc(vec![pill.clone(), text(" hi there")])),
            Some((To::User("U1".into()), doc(vec![text("hi there")])))
        );
        assert_eq!(
            target(&doc(vec![text("#General  hi")])),
            Some((To::Named("general".into()), doc(vec![text("hi")])))
        );
        assert_eq!(
            target(&doc(vec![text("@Ann Archer hi")])),
            Some((
                To::Person("Ann Archer hi".into()),
                doc(vec![text("Ann Archer hi")])
            ))
        );
        let (_, rest) = target(&doc(vec![text("#general")])).unwrap();
        assert!(rest.is_empty());
        for no in ["ann hi", "@", "# x"] {
            assert_eq!(target(&doc(vec![text(no)])), None, "{no}");
        }
    }

    #[test]
    fn a_name_two_people_could_mean_is_refused() {
        let people = [
            ("U1", "bob"),
            ("U1", "Bob"),
            ("U2", "Bob Baker"),
            ("U3", "Ann"),
        ];
        let find = |t: &str| match_names(t, people.iter().copied());
        assert_eq!(find("bob hello"), Matched::One("U1".into(), 3));
        assert_eq!(find("Bob Baker hello"), Matched::Several);
        assert_eq!(find("ANN"), Matched::One("U3".into(), 3));
        assert_eq!(find("annie"), Matched::No);
        assert_eq!(find("carl"), Matched::No);
    }

    #[test]
    fn one_mention_and_nothing_else_names_a_person() {
        let pill = |id: &str| Inline::User(id.into(), Default::default());
        assert_eq!(only_mention(&doc(vec![pill("U1"), text(" ")])), Some("U1"));
        assert_eq!(only_mention(&doc(vec![pill("U1"), pill("U2")])), None);
        assert_eq!(only_mention(&doc(vec![pill("U1"), text(" now")])), None);
        assert_eq!(only_mention(&doc(vec![text("bob")])), None);
    }
}
