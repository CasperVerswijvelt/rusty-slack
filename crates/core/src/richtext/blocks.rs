//! The document to and from Slack `rich_text` blocks, as the web client writes them
//! (docs/reference/slack-web-api.md, "Sending rich text").

use super::editing::find_url;
use super::{Broadcast, Doc, DocBlock, Inline, Out, Style, group_lists, normalize, split_lines};
use crate::custom_emoji::CustomEmoji;
use crate::mrkdwn::standard;
use slack_api::{
    BroadcastRange, ListStyle, RichTextBlock, RichTextElement, RichTextInline, TextStyle,
};

impl Doc {
    /// One `rich_text` block, or none for an empty document. Leading and trailing blank
    /// paragraphs are left out; neighbouring paragraphs join into one section and quote
    /// lines into one quote, with `\n` between; lists join as in [`group_lists`]. A standard
    /// emoji carries its `unicode` (with the tone), a custom one only its name.
    pub fn to_blocks(&self, custom: &CustomEmoji) -> Vec<RichTextBlock> {
        self.blocks_with(custom, true)
    }

    /// [`Doc::to_blocks`] without turning typed web addresses into links: slash command
    /// arguments go as typed.
    pub fn to_blocks_verbatim(&self, custom: &CustomEmoji) -> Vec<RichTextBlock> {
        self.blocks_with(custom, false)
    }

    fn blocks_with(&self, custom: &CustomEmoji, links: bool) -> Vec<RichTextBlock> {
        let mut parts: Vec<Part> = Vec::new();
        for out in group_lists(self.trimmed()) {
            match out {
                Out::List(run) => parts.push(Part::Done(RichTextElement::List {
                    style: if run.ordered {
                        ListStyle::Ordered
                    } else {
                        ListStyle::Bullet
                    },
                    indent: run.indent.into(),
                    offset: run.offset,
                    border: run.border.into(),
                    elements: run
                        .items
                        .into_iter()
                        .map(|item| RichTextElement::Section {
                            elements: inlines_out(item, custom, links),
                        })
                        .collect(),
                })),
                Out::Block(DocBlock::Paragraph(line)) => match parts.last_mut() {
                    Some(Part::Section(prev)) => join_line(prev, line),
                    _ => parts.push(Part::Section(line.clone())),
                },
                Out::Block(DocBlock::Quote(line)) => match parts.last_mut() {
                    Some(Part::Quote(prev)) => join_line(prev, line),
                    _ => parts.push(Part::Quote(line.clone())),
                },
                Out::Block(DocBlock::Code {
                    text,
                    border,
                    language,
                }) => parts.push(Part::Done(RichTextElement::Preformatted {
                    elements: vec![RichTextInline::Text {
                        text: text.clone(),
                        style: TextStyle::default(),
                    }],
                    border: u8::from(*border),
                    language: language.clone(),
                })),
                Out::Block(DocBlock::Other(v)) => {
                    parts.push(Part::Done(RichTextElement::Other(v.clone())))
                }
                Out::Block(DocBlock::List { .. }) => unreachable!("lists are grouped"),
            }
        }
        if parts.is_empty() {
            return Vec::new();
        }
        let elements = parts
            .into_iter()
            .map(|part| match part {
                Part::Section(i) => RichTextElement::Section {
                    elements: inlines_out(&i, custom, links),
                },
                Part::Quote(i) => RichTextElement::Quote {
                    elements: inlines_out(&i, custom, links),
                },
                Part::Done(e) => e,
            })
            .collect();
        vec![RichTextBlock {
            block_id: None,
            elements,
        }]
    }

    /// The document of a message's `rich_text` blocks, in canonical form: sections and
    /// quotes split into lines. Elements it does not edit stay as `Other`.
    pub fn from_blocks(blocks: &[RichTextBlock]) -> Doc {
        let mut out = Vec::new();
        for element in blocks.iter().flat_map(|b| &b.elements) {
            match element {
                RichTextElement::Section { elements } => out.extend(
                    split_lines(elements.iter().map(inline_in))
                        .into_iter()
                        .map(DocBlock::Paragraph),
                ),
                RichTextElement::Quote { elements } => out.extend(
                    split_lines(elements.iter().map(inline_in))
                        .into_iter()
                        .map(DocBlock::Quote),
                ),
                RichTextElement::List {
                    style,
                    indent,
                    offset,
                    border,
                    elements,
                } => {
                    let items: Option<Vec<Vec<Inline>>> = elements
                        .iter()
                        .map(|item| match item {
                            RichTextElement::Section { elements } => {
                                Some(normalize(elements.iter().map(inline_in)))
                            }
                            _ => None,
                        })
                        .collect();
                    match (items, u8::try_from(*indent)) {
                        (Some(items), Ok(indent)) => out.push(DocBlock::List {
                            ordered: *style == ListStyle::Ordered,
                            indent,
                            offset: *offset,
                            border: *border != 0,
                            items,
                        }),
                        _ => out.push(other_block(element)),
                    }
                }
                RichTextElement::Preformatted {
                    elements,
                    border,
                    language,
                } => {
                    let text: Option<String> = elements
                        .iter()
                        .map(|e| match e {
                            RichTextInline::Text { text, .. } => Some(text.as_str()),
                            RichTextInline::Link { url, text, .. } => {
                                Some(text.as_deref().unwrap_or(url))
                            }
                            _ => None,
                        })
                        .collect();
                    out.push(text.map_or_else(
                        || other_block(element),
                        |text| DocBlock::Code {
                            text,
                            border: *border != 0,
                            language: language.clone(),
                        },
                    ));
                }
                RichTextElement::Other(v) => out.push(DocBlock::Other(v.clone())),
            }
        }
        Doc { blocks: out }
    }
}

/// A section or quote still taking lines, or a finished element.
enum Part {
    Section(Vec<Inline>),
    Quote(Vec<Inline>),
    Done(RichTextElement),
}

/// Appends a line break and `line`.
fn join_line(prev: &mut Vec<Inline>, line: &[Inline]) {
    prev.push(Inline::Text {
        text: "\n".into(),
        style: Style::default(),
    });
    prev.extend(line.iter().cloned());
}

fn other_block(element: &RichTextElement) -> DocBlock {
    DocBlock::Other(serde_json::to_value(element).unwrap_or_default())
}

fn inlines_out(inlines: &[Inline], custom: &CustomEmoji, links: bool) -> Vec<RichTextInline> {
    normalize(inlines.iter().cloned())
        .iter()
        .flat_map(|i| {
            if links {
                typed_links(i)
            } else {
                vec![i.clone()]
            }
        })
        .map(|i| inline_out(&i, custom))
        .collect()
}

/// The web addresses in a run of text as links: Slack finds none in blocks. Code keeps its text.
pub(super) fn typed_links(inline: &Inline) -> Vec<Inline> {
    let Inline::Text { text, style } = inline else {
        return vec![inline.clone()];
    };
    if style.code {
        return vec![inline.clone()];
    }
    let run = |t: &str| Inline::Text {
        text: t.into(),
        style: *style,
    };
    let mut out = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = find_url(rest) {
        if at.start > 0 {
            out.push(run(&rest[..at.start]));
        }
        out.push(Inline::Link {
            url: rest[at.clone()].into(),
            text: None,
            style: *style,
        });
        rest = &rest[at.end..];
    }
    if !rest.is_empty() {
        out.push(run(rest));
    }
    out
}

fn style_out(s: Style) -> TextStyle {
    TextStyle {
        bold: s.bold,
        italic: s.italic,
        strike: s.strike,
        code: s.code,
        underline: s.underline,
    }
}

/// A mention's or emoji's style: Slack takes no `code` there.
fn pill_style(s: Style) -> TextStyle {
    style_out(Style { code: false, ..s })
}

fn style_in(s: TextStyle) -> Style {
    Style {
        bold: s.bold,
        italic: s.italic,
        underline: s.underline,
        strike: s.strike,
        code: s.code,
    }
}

fn inline_out(inline: &Inline, custom: &CustomEmoji) -> RichTextInline {
    match inline {
        Inline::Text { text, style } => RichTextInline::Text {
            text: text.clone(),
            style: style_out(*style),
        },
        Inline::Link { url, text, style } => RichTextInline::Link {
            url: url.clone(),
            text: text.clone().filter(|t| t != url),
            truncated: false,
            style: style_out(*style),
        },
        Inline::User(id, style) => RichTextInline::User {
            user_id: id.clone(),
            style: pill_style(*style),
        },
        Inline::Channel(id, style) => RichTextInline::Channel {
            channel_id: id.clone(),
            style: pill_style(*style),
        },
        Inline::Group(id, style) => RichTextInline::Usergroup {
            usergroup_id: id.clone(),
            style: pill_style(*style),
        },
        Inline::Broadcast(b, style) => RichTextInline::Broadcast {
            range: match b {
                Broadcast::Here => BroadcastRange::Here,
                Broadcast::Channel => BroadcastRange::Channel,
                Broadcast::Everyone => BroadcastRange::Everyone,
            },
            style: pill_style(*style),
        },
        // A custom emoji goes by name only; an unknown one keeps its tone.
        Inline::Emoji { name, style, .. } if custom.resolve(name).is_some() => {
            RichTextInline::emoji(name, None, None).styled(pill_style(*style))
        }
        Inline::Emoji {
            name,
            skin_tone,
            style,
        } => {
            let unicode = emoji_unicode(name, *skin_tone);
            RichTextInline::emoji(name, unicode.as_deref(), *skin_tone).styled(pill_style(*style))
        }
        Inline::Other(v) => RichTextInline::Other(v.clone()),
    }
}

pub(super) fn inline_in(inline: &RichTextInline) -> Inline {
    match inline {
        RichTextInline::Text { text, style } => Inline::Text {
            text: text.clone(),
            style: style_in(*style),
        },
        RichTextInline::Link {
            url, text, style, ..
        } => Inline::Link {
            url: url.clone(),
            text: text.clone(),
            style: style_in(*style),
        },
        RichTextInline::User { user_id, style } => Inline::User(user_id.clone(), style_in(*style)),
        RichTextInline::Usergroup {
            usergroup_id,
            style,
        } => Inline::Group(usergroup_id.clone(), style_in(*style)),
        RichTextInline::Channel { channel_id, style } => {
            Inline::Channel(channel_id.clone(), style_in(*style))
        }
        RichTextInline::Broadcast { range, style } => Inline::Broadcast(
            match range {
                BroadcastRange::Here => Broadcast::Here,
                BroadcastRange::Channel => Broadcast::Channel,
                BroadcastRange::Everyone => Broadcast::Everyone,
            },
            style_in(*style),
        ),
        RichTextInline::Emoji {
            name,
            unicode,
            skin_tone,
            style,
        } => {
            let (base, named_tone) = split_tone(name);
            let tone = skin_tone
                .or(named_tone)
                .or_else(|| unicode.as_deref().and_then(tone_of_unicode))
                .filter(|t| (2..=6).contains(t));
            Inline::Emoji {
                name: base.to_string(),
                skin_tone: tone,
                style: style_in(*style),
            }
        }
        RichTextInline::Other(v) => Inline::Other(v.clone()),
    }
}

/// `wave::skin-tone-3` as (`wave`, 3).
pub(super) fn split_tone(name: &str) -> (&str, Option<u8>) {
    match name.split_once("::skin-tone-") {
        Some((base, n)) => (base, n.parse().ok().filter(|t| (2..=6).contains(t))),
        None => (name, None),
    }
}

/// The tone of a code point list such as `1f44b-1f3fc` (modifiers U+1F3FB to U+1F3FF).
fn tone_of_unicode(unicode: &str) -> Option<u8> {
    unicode.split('-').find_map(|cp| {
        let cp = u32::from_str_radix(cp, 16).ok()?;
        (0x1f3fb..=0x1f3ff)
            .contains(&cp)
            .then(|| (cp - 0x1f3fb + 2) as u8)
    })
}

/// Lowercase hex code points joined by `-`, the toned form when the emoji has one.
fn emoji_unicode(name: &str, tone: Option<u8>) -> Option<String> {
    let base = standard(name)?;
    let tone = tone.and_then(|t| {
        Some(match t {
            2 => emojis::SkinTone::Light,
            3 => emojis::SkinTone::MediumLight,
            4 => emojis::SkinTone::Medium,
            5 => emojis::SkinTone::MediumDark,
            6 => emojis::SkinTone::Dark,
            _ => return None,
        })
    });
    let e = tone.and_then(|t| base.with_skin_tone(t)).unwrap_or(base);
    let points: Vec<String> = e
        .as_str()
        .chars()
        .map(|c| format!("{:x}", c as u32))
        .collect();
    Some(points.join("-"))
}
