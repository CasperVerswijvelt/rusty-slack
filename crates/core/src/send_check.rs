//! Who is asked before a message with `@channel`, `@everyone` or `@here` goes out, and what the
//! question says.

use crate::{Broadcast, Doc, DocBlock, Inline, ViewState};

/// A channel with more people than this asks first.
pub const ASK_ABOVE: u32 = 6;

/// A channel as a mention of everyone sees it. Direct and group messages have none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Audience {
    pub name: String,
    /// 0 while the count is not known.
    pub members: u32,
}

/// What is about to happen with the document.
#[derive(Debug, Clone, Copy)]
pub enum Sending<'a> {
    Message,
    /// A reply that stays in its thread.
    ThreadReply,
    /// A saved edit of the message that held this document: only a mention it adds asks.
    Edit(&'a Doc),
}

/// The question to ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastAsk {
    pub title: String,
    pub body: String,
}

/// The mentions of everyone that go out as mentions: a code block holds plain text only, and
/// so does anything typed as code. A mention pill under inline code is still sent as a mention.
fn mentions(doc: &Doc) -> Vec<Broadcast> {
    doc.blocks
        .iter()
        .flat_map(|b| match b {
            DocBlock::Paragraph(line) | DocBlock::Quote(line) => std::slice::from_ref(line),
            DocBlock::List { items, .. } => items.as_slice(),
            DocBlock::Code { .. } | DocBlock::Other(_) => &[],
        })
        .flatten()
        .filter_map(|i| match i {
            Inline::Broadcast(b, _) => Some(*b),
            _ => None,
        })
        .collect()
}

fn ask(to: &Audience, doc: &Doc, how: Sending) -> Option<BroadcastAsk> {
    if (1..=ASK_ABOVE).contains(&to.members) {
        return None;
    }
    let mut found = mentions(doc);
    if let Sending::Edit(old) = how {
        let had = mentions(old);
        found.retain(|b| !had.contains(b));
    }
    // `@here` is the narrowest: any other one names the whole channel.
    let widest = *found
        .iter()
        .find(|b| **b != Broadcast::Here)
        .or_else(|| found.first())?;
    let name = &to.name;
    let (word, who) = match widest {
        Broadcast::Here => ("@here", format!("the people in #{name} who are active now")),
        Broadcast::Channel => ("@channel", format!("everyone in #{name}")),
        Broadcast::Everyone => ("@everyone", format!("everyone in #{name}")),
    };
    let body = match how {
        Sending::Message => format!("{word} notifies {who}."),
        // slack.com/help/articles/202009646: no notification from a thread.
        Sending::ThreadReply => {
            format!("{word} is for {who}. Slack sends no notification for it from a thread.")
        }
        Sending::Edit(_) => format!("Your edit adds {word}, which is for {who}."),
    };
    let title = match to.members {
        0 => format!("Send to #{name}?"),
        n => format!("Send to {n} people?"),
    };
    Some(BroadcastAsk { title, body })
}

impl ViewState {
    /// The question before `doc` goes to `conversation`, `None` when it goes at once.
    pub fn broadcast_ask(
        &self,
        conversation: &str,
        doc: &Doc,
        how: Sending,
    ) -> Option<BroadcastAsk> {
        ask(self.audiences.get(conversation)?, doc, how)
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
        }
    }

    #[test]
    fn more_than_six_people_are_asked() {
        let doc = mention(Broadcast::Channel);
        assert_eq!(ask(&channel(1), &doc, Sending::Message), None);
        assert_eq!(ask(&channel(6), &doc, Sending::Message), None);
        let got = ask(&channel(7), &doc, Sending::Message).expect("7 people");
        assert_eq!(got.title, "Send to 7 people?");
        assert_eq!(got.body, "@channel notifies everyone in #launch.");
    }

    #[test]
    fn an_unknown_count_asks_without_a_number() {
        let got = ask(&channel(0), &mention(Broadcast::Here), Sending::Message).unwrap();
        assert_eq!(got.title, "Send to #launch?");
        assert!(got.body.contains("active now"), "{}", got.body);
    }

    #[test]
    fn a_thread_reply_asks_and_says_nobody_is_notified() {
        let doc = mention(Broadcast::Everyone);
        let got = ask(&channel(9), &doc, Sending::ThreadReply).unwrap();
        assert!(got.body.contains("no notification"), "{}", got.body);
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
        assert_eq!(ask(&channel(20), &doc, Sending::Message), None);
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
        let got = ask(&channel(20), &doc, Sending::Message).unwrap();
        assert!(got.body.starts_with("@channel "), "{}", got.body);
    }

    #[test]
    fn an_edit_asks_only_for_a_mention_it_adds() {
        let old = mention(Broadcast::Channel);
        let plain = Doc::default();
        assert_eq!(ask(&channel(20), &old, Sending::Edit(&old)), None);
        assert!(ask(&channel(20), &old, Sending::Edit(&plain)).is_some());
        let wider = mention(Broadcast::Here);
        assert!(ask(&channel(20), &wider, Sending::Edit(&old)).is_some());
    }
}
