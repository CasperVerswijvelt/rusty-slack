//! What a message says and who says it. [`text_of`] fills a message's `text` as it arrives, so
//! that every place that draws, reads out, searches, previews or copies one reads only that.

use crate::mrkdwn::{NameLookup, Span};
use crate::richtext::Doc;
use slack_api::RichTextBlock;
use slack_store::{BlockRecord, BlockTextRecord, ContextElementRecord, MessageRecord};
use std::collections::HashSet;

/// Never an id.
pub(crate) const UNKNOWN_USER: &str = "Unknown user";
pub(crate) const UNKNOWN_CONVERSATION: &str = "Unknown conversation";
pub(crate) const UNKNOWN_CHANNEL: &str = "unknown channel";
const UNNAMED_BOT: &str = "App";

/// A message that has nothing this client can show.
pub(crate) const NOTHING: &str = "This message can't be shown here.";

/// What Slack sends as the text of a message that is only blocks.
const NO_TEXT: &str = "This content can't be displayed.";

/// A message's `text`, else the words of its `blocks` or `rich` text. Of an app the `rich` text
/// wins over a `text` that says something else: Slack shows only the first, the second is for
/// notifications. Not when it holds an element that has no known words.
pub(crate) fn text_of(
    text: String,
    rich: &[RichTextBlock],
    blocks: &[BlockRecord],
    app: bool,
) -> String {
    let of_blocks = blocks_text(blocks);
    let blank = text.trim().is_empty() || text.trim() == NO_TEXT;
    if !blank && !(app && of_blocks.is_empty() && !rich.is_empty()) {
        return text;
    }
    let said = match of_blocks.is_empty() {
        true => {
            let doc = Doc::from_blocks(rich);
            if !blank && !doc.has_all_words() {
                return text;
            }
            doc.to_mrkdwn()
        }
        false => of_blocks,
    };
    let same = || letters(&said) == letters(&text);
    match said.trim().is_empty() || (!blank && same()) {
        true => text,
        false => said,
    }
}

/// `blocks` without the `rich_text` ones when no other block has words: then the message's text
/// says the same.
pub(crate) fn placed(mut blocks: Vec<BlockRecord>) -> Vec<BlockRecord> {
    let rich = |b: &BlockRecord| matches!(b, BlockRecord::RichText(_));
    if !blocks.iter().any(|b| !rich(b) && words(b).is_some()) {
        blocks.retain(|b| !rich(b));
    }
    blocks
}

/// The words of `blocks` as mrkdwn, a line per block.
pub(crate) fn blocks_text(blocks: &[BlockRecord]) -> String {
    let lines: Vec<String> = blocks.iter().filter_map(words).collect();
    lines.join("\n")
}

/// What a block says in words, as it is drawn (`rows::content`).
fn words(b: &BlockRecord) -> Option<String> {
    let lines: Vec<String> = match b {
        BlockRecord::Section { text, fields, .. } => {
            text.iter().chain(fields).map(as_mrkdwn).collect()
        }
        BlockRecord::Header { text } => vec![as_mrkdwn(text)],
        BlockRecord::Context { elements } => (elements.iter())
            .filter_map(|e| match e {
                ContextElementRecord::Text(t) => Some(as_mrkdwn(t)),
                ContextElementRecord::Image { .. } => None,
            })
            .collect(),
        BlockRecord::Image { title, .. } => title.iter().map(as_mrkdwn).collect(),
        BlockRecord::RichText(v) => vec![rich_text(v)],
        BlockRecord::Table(t) => vec![t.words.clone()],
        BlockRecord::Markdown(t) => vec![crate::markdown::mrkdwn(t)],
        BlockRecord::Actions { .. } | BlockRecord::Divider | BlockRecord::Other => Vec::new(),
    };
    let text = lines.join("\n");
    (!text.trim().is_empty()).then_some(text)
}

/// A `rich_text` block of the cache as mrkdwn.
pub(crate) fn rich_text(block: &serde_json::Value) -> String {
    Doc::from_blocks(&crate::compose::rich_blocks(std::slice::from_ref(block))).to_mrkdwn()
}

fn as_mrkdwn(t: &BlockTextRecord) -> String {
    match t.mrkdwn {
        true => t.text.clone(),
        false => (t.text.replace('&', "&amp;"))
            .replace('<', "&lt;")
            .replace('>', "&gt;"),
    }
}

fn letters(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// The lines of `text` that `blocks` do not say, for a message with a block nothing is known
/// of. A line most of whose words are in the blocks is one they say.
pub(crate) fn unsaid(text: &str, blocks: &[BlockRecord]) -> String {
    let split = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let shown: HashSet<String> = split(&blocks_text(blocks)).into_iter().collect();
    let unsaid = |line: &&str| {
        let words = split(line);
        let missing = words.iter().filter(|w| !shown.contains(*w)).count();
        missing * 2 > words.len()
    };
    let lines: Vec<&str> = text.lines().filter(unsaid).collect();
    lines.join("\n")
}

/// Who wrote `m`: the user, else the name the message gives itself.
pub(crate) fn sender(m: &MessageRecord, names: &impl NameLookup) -> String {
    let user = m.user.as_deref().and_then(|u| names.user(u));
    user.or_else(|| m.author_name.clone()).unwrap_or_else(|| {
        let app =
            m.bot.is_some() || m.bot_id.is_some() || m.subtype.as_deref() == Some("bot_message");
        if app { UNNAMED_BOT } else { UNKNOWN_USER }.into()
    })
}

/// Whether `subtype` is a `/me` message: what its sender does, not what they say.
pub(crate) fn is_me(subtype: Option<&str>) -> bool {
    subtype == Some("me_message")
}

/// One line that names who said it: "Ana: text", a `/me` message as "Ana text".
pub(crate) fn attributed(who: &str, text: &str, subtype: Option<&str>) -> String {
    match is_me(subtype) {
        true => format!("{who} {text}"),
        false => format!("{who}: {text}"),
    }
}

/// Slants the words of a `/me` message. Emoji and code blocks stay as they are.
pub(crate) fn slant(spans: &mut [Span]) {
    for span in spans {
        if let Span::Text { style, .. }
        | Span::Link { style, .. }
        | Span::UserMention { style, .. }
        | Span::GroupMention { style, .. }
        | Span::ChannelMention { style, .. }
        | Span::Broadcast { style, .. } = span
        {
            style.italic = true;
        }
    }
}

#[cfg(test)]
mod me_tests;
#[cfg(test)]
mod tests;
