//! Who is asked before a message with `@channel`, `@everyone` or `@here` goes out, and what the
//! question says.

use crate::{Broadcast, Doc, DocBlock, Inline, ViewState};

/// A channel with at least this many people asks first
/// (slack.com/help/articles/202009646).
pub const ASK_FROM: u32 = 6;

/// A channel as a mention of everyone sees it. Direct and group messages have none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Audience {
    pub name: String,
    /// 0 while the count is not known.
    pub members: u32,
    /// Its people, once a complete list is loaded.
    pub roster: Option<crate::Roster>,
    /// A list may still arrive: a send nobody watches waits for it.
    pub check_pending: bool,
}

/// Where the document is being sent from.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sending {
    /// From a thread's reply box.
    pub thread: bool,
    /// "Also send to channel" is checked there.
    pub also_to_channel: bool,
    /// It runs as a `/` command.
    pub command: bool,
}

/// The question to ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastAsk {
    pub title: String,
    pub body: String,
}

/// What goes out as more than text: a code block holds plain text only, and so does anything
/// typed as code. A mention pill under inline code is still sent as a mention.
pub(crate) fn sent_inlines(doc: &Doc) -> impl Iterator<Item = &Inline> {
    doc.blocks
        .iter()
        .flat_map(|b| match b {
            DocBlock::Paragraph(line) | DocBlock::Quote(line) => std::slice::from_ref(line),
            DocBlock::List { items, .. } => items.as_slice(),
            DocBlock::Code { .. } | DocBlock::Other(_) => &[],
        })
        .flatten()
}

/// The mentions of everyone.
fn mentions(doc: &Doc) -> Vec<Broadcast> {
    sent_inlines(doc)
        .filter_map(|i| match i {
            Inline::Broadcast(b, _) => Some(*b),
            _ => None,
        })
        .collect()
}

/// The mention to ask about before `doc` goes out. A thread reply notifies nobody, so it only
/// asks when it goes to the channel too. A command's message stays in its thread, except
/// `/me`, which always posts to the channel.
pub(crate) fn ask(to: &Audience, doc: &Doc, how: Sending) -> Option<Broadcast> {
    // 0 is an unknown count.
    if (1..ASK_FROM).contains(&to.members) {
        return None;
    }
    // A command asks about the message it posts, when it posts one.
    let posted;
    let (doc, to_channel) = if how.command {
        posted = crate::slash::posted_doc(doc)?;
        (&posted.0, posted.1)
    } else {
        (doc, how.also_to_channel)
    };
    if how.thread && !to_channel {
        return None;
    }
    let found = mentions(doc);
    // `@here` is the narrowest: any other one names the whole channel.
    found
        .iter()
        .find(|b| **b != Broadcast::Here)
        .or_else(|| found.first())
        .copied()
}

pub(crate) fn words(to: &Audience, mention: Broadcast) -> BroadcastAsk {
    let name = &to.name;
    let body = match mention {
        Broadcast::Here => format!("@here notifies the people in #{name} who are active now."),
        Broadcast::Channel => format!("@channel notifies everyone in #{name}."),
        Broadcast::Everyone => format!("@everyone notifies everyone in #{name}."),
    };
    let title = match to.members {
        0 => format!("Send to #{name}?"),
        n => format!("Send to {n} people?"),
    };
    BroadcastAsk { title, body }
}

impl ViewState {
    /// The mention to confirm before `doc` goes to `conversation`, `None` when it goes at once.
    pub fn broadcast_ask(&self, conversation: &str, doc: &Doc, how: Sending) -> Option<Broadcast> {
        ask(self.audiences.get(conversation)?, doc, how)
    }

    /// The question's words, with the member count as known now.
    pub fn broadcast_words(&self, conversation: &str, mention: Broadcast) -> BroadcastAsk {
        let unknown = Audience::default();
        words(
            self.audiences.get(conversation).unwrap_or(&unknown),
            mention,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Style;

    fn mention(b: Broadcast) -> Doc {
        Doc {
            blocks: vec![DocBlock::Paragraph(vec![Inline::Broadcast(
                b,
                Style::default(),
            )])],
        }
    }

    fn channel(members: u32) -> Audience {
        Audience {
            name: "launch".into(),
            members,
            roster: None,
            check_pending: false,
        }
    }

    /// `/word @channel`.
    fn command(word: &str) -> Doc {
        Doc {
            blocks: vec![DocBlock::Paragraph(vec![
                Inline::Text {
                    text: format!("/{word} "),
                    style: Style::default(),
                },
                Inline::Broadcast(Broadcast::Channel, Style::default()),
            ])],
        }
    }

    #[test]
    fn six_people_or_more_are_asked() {
        let doc = mention(Broadcast::Channel);
        let how = Sending::default();
        assert_eq!(ask(&channel(1), &doc, how), None);
        assert_eq!(ask(&channel(5), &doc, how), None);
        assert_eq!(ask(&channel(6), &doc, how), Some(Broadcast::Channel));
        let got = words(&channel(6), Broadcast::Channel);
        assert_eq!(got.title, "Send to 6 people?");
        assert_eq!(got.body, "@channel notifies everyone in #launch.");
    }

    #[test]
    fn an_unknown_count_asks_without_a_number() {
        let doc = mention(Broadcast::Here);
        assert!(ask(&channel(0), &doc, Sending::default()).is_some());
        let got = words(&channel(0), Broadcast::Here);
        assert_eq!(got.title, "Send to #launch?");
        assert!(got.body.contains("active now"), "{}", got.body);
    }

    #[test]
    fn a_thread_reply_asks_only_when_it_goes_to_the_channel_too() {
        let doc = mention(Broadcast::Everyone);
        let mut how = Sending {
            thread: true,
            ..Sending::default()
        };
        assert_eq!(ask(&channel(9), &doc, how), None);
        how.also_to_channel = true;
        assert!(ask(&channel(9), &doc, how).is_some());
    }

    #[test]
    fn a_command_asks_only_when_it_posts_the_mention_to_the_channel() {
        let mut how = Sending {
            command: true,
            ..Sending::default()
        };
        assert_eq!(
            ask(&channel(9), &command("shrug"), how),
            Some(Broadcast::Channel)
        );
        assert_eq!(ask(&channel(9), &command("topic"), how), None);
        // In a thread a command's message stays there, whatever the checkbox says.
        how.thread = true;
        how.also_to_channel = true;
        assert_eq!(ask(&channel(9), &command("shrug"), how), None);
    }

    #[test]
    fn code_and_plain_words_do_not_ask() {
        let doc = Doc {
            blocks: vec![
                DocBlock::code("@channel <!here>"),
                DocBlock::Paragraph(vec![Inline::Text {
                    text: "@channel".into(),
                    style: Style {
                        code: true,
                        ..Style::default()
                    },
                }]),
            ],
        };
        assert_eq!(ask(&channel(20), &doc, Sending::default()), None);
    }

    #[test]
    fn mentions_in_lists_and_quotes_count_and_the_widest_is_named() {
        let here = Inline::Broadcast(Broadcast::Here, Style::default());
        let all = Inline::Broadcast(Broadcast::Channel, Style::default());
        let doc = Doc {
            blocks: vec![
                DocBlock::Quote(vec![here]),
                DocBlock::List {
                    ordered: false,
                    indent: 0,
                    offset: 0,
                    border: false,
                    items: vec![vec![all]],
                },
            ],
        };
        let got = ask(&channel(20), &doc, Sending::default());
        assert_eq!(got, Some(Broadcast::Channel));
    }
}
