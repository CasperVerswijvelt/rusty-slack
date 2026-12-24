//! Typed emoticons (`:)`) as emoji: which words convert (Slack's emoji data), and the
//! conversion of the one at the very end of what is sent. `8)`, `C:`, `c:` and `D:` are left
//! out: they eat numbered points and drive letters.

use crate::richtext::{Doc, DocBlock, Inline};
use std::ops::Range;

/// Words separated by spaces, and their emoji.
const TABLE: &[(&str, &str)] = &[
    (":) :-) (:", "slightly_smiling_face"),
    (";) ;-)", "wink"),
    (":D :-D", "smile"),
    ("=) =-)", "smiley"),
    (":> :->", "laughing"),
    (":( :-( ):", "disappointed"),
    (":'(", "cry"),
    (">:( >:-(", "angry"),
    (":p :-p :P :-P :b :-b", "stuck_out_tongue"),
    (";p ;-p ;P ;-P ;b ;-b", "stuck_out_tongue_winking_eye"),
    (":o :-o :O :-O", "open_mouth"),
    (":| :-|", "neutral_face"),
    (":/ :-/ :\\ :-\\", "confused"),
    (":* :-*", "kissing_heart"),
    ("<3", "heart"),
    ("</3", "broken_heart"),
    (":o)", "monkey_face"),
];

/// The emoji name of `word`, when it is exactly an emoticon.
pub(crate) fn name_of(word: &str) -> Option<&'static str> {
    TABLE
        .iter()
        .find(|(words, _)| words.split(' ').any(|w| w == word))
        .map(|(_, name)| *name)
}

/// The emoticon `text` ends with: its bytes and its emoji name. A whole word only, so the
/// longest one wins (`>:(` over `:(`).
pub fn at_end(text: &str) -> Option<(Range<usize>, &'static str)> {
    let start = text
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    Some((start..text.len(), name_of(&text[start..])?))
}

/// The last line of the last block, where a sent message ends. Never code.
fn last_line(doc: &Doc) -> Option<&Vec<Inline>> {
    match doc.blocks.last()? {
        DocBlock::Paragraph(i) | DocBlock::Quote(i) => Some(i),
        DocBlock::List { items, .. } => items.last(),
        DocBlock::Code { .. } | DocBlock::Other(_) => None,
    }
}

fn last_line_mut(doc: &mut Doc) -> Option<&mut Vec<Inline>> {
    match doc.blocks.last_mut()? {
        DocBlock::Paragraph(i) | DocBlock::Quote(i) => Some(i),
        DocBlock::List { items, .. } => items.last_mut(),
        DocBlock::Code { .. } | DocBlock::Other(_) => None,
    }
}

/// The emoticon the message ends with: where it starts in the last text, and its name. Not
/// in code or a link, and not against a mention or a word in another style.
fn tail(doc: &Doc) -> Option<(usize, &'static str)> {
    let (last, before) = last_line(doc)?.split_last()?;
    let Inline::Text { text, style } = last else {
        return None;
    };
    let (range, name) = at_end(text).filter(|_| !style.code)?;
    let apart = range.start > 0
        || match before.last() {
            None => true,
            Some(Inline::Text { text, .. }) => text.ends_with(char::is_whitespace),
            Some(_) => false,
        };
    apart.then_some((range.start, name))
}

/// `doc` as it is sent: the emoticon at its very end becomes the emoji. A slash command
/// stays as typed.
pub fn sent(doc: &Doc) -> Doc {
    let mut out = doc.clone();
    if crate::slash::is_slash_command(doc) {
        return out;
    }
    let Some((at, name)) = tail(doc) else {
        return out;
    };
    if let Some(line) = last_line_mut(&mut out)
        && let Some(Inline::Text { mut text, style }) = line.pop()
    {
        text.truncate(at);
        if !text.is_empty() {
            line.push(Inline::Text { text, style });
        }
        line.push(Inline::Emoji {
            name: name.to_string(),
            skin_tone: None,
            style,
        });
    }
    out
}

/// An edit of `old` saved as `new`: converted as [`sent`], unless the message ended with
/// that emoticon before.
pub fn edited(old: &Doc, new: &Doc) -> Doc {
    let name = |d| tail(d).map(|(_, name)| name);
    if name(old) == name(new) {
        new.clone()
    } else {
        sent(new)
    }
}

/// A forward note (mrkdwn text) as [`sent`].
pub fn note(text: &str) -> String {
    match at_end(text) {
        Some((range, name)) if !text.starts_with('/') => {
            format!("{}:{name}:", &text[..range.start])
        }
        _ => text.to_string(),
    }
}
