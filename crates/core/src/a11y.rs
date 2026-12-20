//! What a screen reader says for a row: built here once per row, the app only passes it on.

use crate::mrkdwn::Span;
use crate::view::{ChannelKind, ChannelRow, ReactionRow, reply_label};
use slack_api::Presence;

/// A message's text is read up to this many characters.
const TEXT_LIMIT: usize = 300;

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A rail tile: "Acme", "Acme, has unread messages", "Acme, 3 mentions" (a count wins over
/// the dot), "Acme, signed out".
pub fn rail_tile_label(name: &str, unread: bool, mentions: u32, signed_out: bool) -> String {
    let mut s = name.to_owned();
    if signed_out {
        s.push_str(", signed out");
    }
    if mentions > 0 {
        s.push_str(", ");
        s.push_str(&plural(mentions, "mention", "mentions"));
    } else if unread {
        s.push_str(", has unread messages");
    }
    s
}

impl ChannelRow {
    /// "Ana, active, unread, 2 mentions, muted": the name, then presence (direct messages),
    /// unread, mentions and muted when they apply.
    pub fn a11y_label(&self) -> String {
        let mut s = self.name.clone();
        if self.kind == ChannelKind::Im {
            match self.presence {
                Some(Presence::Active) => s.push_str(", active"),
                Some(Presence::Away) => s.push_str(", away"),
                None => {}
            }
        }
        if self.unread {
            s.push_str(", unread");
        }
        if self.mentions > 0 {
            s.push_str(", ");
            s.push_str(&plural(self.mentions, "mention", "mentions"));
        }
        if self.muted {
            s.push_str(", muted");
        }
        s
    }
}

/// "Ana, 10:42, Shipping today. 2 reactions. 3 replies". The text is cut at 300 characters.
pub(crate) fn message_label(
    author: &str,
    time: &str,
    spans: &[Span],
    reactions: &[ReactionRow],
    replies: u32,
) -> String {
    let mut s = format!("{author}, {time}");
    let text = spans_text(spans);
    if !text.is_empty() {
        s.push_str(", ");
        s.push_str(text.trim_end_matches('.'));
    }
    let total: u32 = reactions.iter().map(|r| r.count).sum();
    if total > 0 {
        s.push_str(". ");
        s.push_str(&plural(total, "reaction", "reactions"));
    }
    if replies > 0 {
        s.push_str(". ");
        s.push_str(&reply_label(replies));
    }
    s
}

/// The spans as plain text, whitespace collapsed, cut at [`TEXT_LIMIT`].
fn spans_text(spans: &[Span]) -> String {
    let mut raw = String::new();
    for span in spans {
        if raw.chars().count() > TEXT_LIMIT {
            break;
        }
        match span {
            Span::Text { text, .. } | Span::CodeBlock(text) | Span::Link { text, .. } => {
                raw.push_str(text)
            }
            Span::UserMention { name, .. } => {
                raw.push('@');
                raw.push_str(name);
            }
            Span::ChannelMention { name, .. } => {
                raw.push('#');
                raw.push_str(name);
            }
            Span::Broadcast { name } => {
                raw.push('@');
                raw.push_str(name);
            }
            Span::Emoji(e) => match &e.unicode {
                Some(u) => raw.push_str(u),
                None => raw.push_str(&format!(":{}:", e.name)),
            },
        }
    }
    let mut out = String::new();
    for (i, word) in raw.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.chars().count() > TEXT_LIMIT {
        out = out.chars().take(TEXT_LIMIT).collect::<String>() + "…";
    }
    out
}
