//! What a screen reader says for a row: built here once per row, the app only passes it on.

use crate::mrkdwn::Span;
use crate::shortcuts::MessageAction;
use crate::view::{ChannelKind, ChannelRow, MessageRow, ReactionRow, reply_label};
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
    /// "Ana, active, unread, 2 mentions, muted, draft": the name, then private (channels),
    /// presence (direct messages), unread, mentions, muted and draft when they apply. Built
    /// once into `a11y_label` when the sidebar rows are filled.
    pub fn read_label(&self) -> String {
        let mut s = self.name.clone();
        if self.kind == ChannelKind::PrivateChannel {
            s.push_str(", private");
        }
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
        if self.has_draft {
            s.push_str(", draft");
        }
        s
    }
}

/// What a message row says beyond its text.
pub(crate) struct MessageFlags {
    pub edited: bool,
    pub files: usize,
    pub saved: bool,
    pub failed: bool,
}

/// "Ana, 10:42, Shipping today. edited. 2 files. 2 reactions. 3 replies. saved for later.
/// failed to send". The text is cut at 300 characters.
pub(crate) fn message_label(
    author: &str,
    time: &str,
    spans: &[Span],
    reactions: &[ReactionRow],
    replies: u32,
    flags: &MessageFlags,
) -> String {
    let mut s = format!("{author}, {time}");
    let text = spans_text(spans);
    if !text.is_empty() {
        s.push_str(", ");
        s.push_str(text.trim_end_matches('.'));
    }
    if flags.edited {
        s.push_str(". edited");
    }
    if flags.files > 0 {
        s.push_str(". ");
        s.push_str(&plural(flags.files as u32, "file", "files"));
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
    if flags.saved {
        s.push_str(". saved for later");
    }
    if flags.failed {
        s.push_str(". failed to send");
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
            Span::Broadcast { name, .. } | Span::GroupMention { name, .. } => {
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

/// "5 suggestions", "1 suggestion", "No matches".
pub fn count_sentence(n: usize) -> String {
    match n {
        0 => "No matches".into(),
        1 => "1 suggestion".into(),
        _ => format!("{n} suggestions"),
    }
}

/// What a list under a field last said, so each settled count is said once.
#[derive(Debug, Clone, Default)]
pub struct ListCount {
    said: Option<usize>,
}

impl ListCount {
    /// What to say for the list now, if anything. `rows`: how many it has, `None` while there is
    /// no list (the next one is said again). `pending`: a search may still bring rows. An empty
    /// list is only said when it had rows and none are on the way.
    pub fn say(&mut self, rows: Option<usize>, pending: bool) -> Option<String> {
        let Some(n) = rows else {
            self.said = None;
            return None;
        };
        if n == 0 && (pending || self.said.is_none()) {
            return None;
        }
        (self.said.replace(n) != Some(n)).then(|| count_sentence(n))
    }
}

/// An emoji's name as a screen reader says it: ":sweat_smile:" is "sweat smile".
pub fn spoken_emoji(name: &str) -> String {
    name.trim_matches(':').replace('_', " ")
}

/// The named actions of a sent message row, under the names the menus use: what the message
/// keys do, and only those that apply. `live`: its conversation takes changes; `pin`: the menu's
/// name for pinning or unpinning it.
pub fn row_actions<'a>(
    m: &MessageRow,
    in_thread: bool,
    live: bool,
    pin: &'a str,
) -> Vec<(MessageAction, &'a str)> {
    use MessageAction as A;
    let save = if m.saved {
        "Remove from Later"
    } else {
        "Save for later"
    };
    let own = m.is_own && live;
    [
        (!in_thread, A::OpenThread, "Reply in thread"),
        (live, A::React, "Add reaction"),
        (true, A::Forward, "Forward message"),
        (true, A::Save, save),
        (true, A::Remind, "Remind me about this"),
        (live, A::Pin, pin),
        (!in_thread, A::MarkUnread, "Mark unread"),
        (own && m.edit_doc.is_some(), A::Edit, "Edit message"),
        (own, A::Delete, "Delete message"),
    ]
    .into_iter()
    .filter_map(|(applies, action, label)| applies.then_some((action, label)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_is_a_sentence() {
        assert_eq!(count_sentence(0), "No matches");
        assert_eq!(count_sentence(1), "1 suggestion");
        assert_eq!(count_sentence(5), "5 suggestions");
    }

    #[test]
    fn a_list_says_each_settled_count_once() {
        let mut c = ListCount::default();
        let five = Some("5 suggestions".to_string());
        // Empty before it ever had a row: nothing.
        assert_eq!(c.say(Some(0), false), None);
        assert_eq!(c.say(Some(5), false), five);
        assert_eq!(c.say(Some(5), false), None);
        assert_eq!(c.say(Some(5), true), None);
        // Emptied while a search is out: wait for its answer.
        assert_eq!(c.say(Some(0), true), None);
        assert_eq!(c.say(Some(5), false), None);
        assert_eq!(c.say(Some(0), false).as_deref(), Some("No matches"));
        assert_eq!(c.say(Some(0), false), None);
        // Closed and opened again: said again.
        assert_eq!(c.say(Some(5), false), five);
        assert_eq!(c.say(None, false), None);
        assert_eq!(c.say(Some(5), false), five);
    }

    #[test]
    fn an_emoji_is_spoken_with_spaces() {
        assert_eq!(spoken_emoji(":sweat_smile:"), "sweat smile");
        assert_eq!(spoken_emoji("+1"), "+1");
    }

    #[test]
    fn message_label_reads_saved_and_failed_send() {
        let flags = MessageFlags {
            edited: false,
            files: 1,
            saved: true,
            failed: true,
        };
        assert_eq!(
            message_label("ann", "10:42", &[], &[], 0, &flags),
            "ann, 10:42. 1 file. saved for later. failed to send"
        );
    }
}
