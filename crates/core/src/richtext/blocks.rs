//! The document to and from Slack `rich_text` blocks, as the web client writes them
//! (docs/reference/slack-web-api.md, "Sending rich text").

use super::editing::find_url;
use super::{Broadcast, Doc, DocBlock, Inline, Out, Style, group_lists, normalize, split_lines};
use crate::custom_emoji::CustomEmoji;
use crate::emoji_names;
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

    /// This document with every emoji under the name to send ([`emoji_names::send_name`]).
    pub(crate) fn with_slack_names(&self, custom: &CustomEmoji) -> Doc {
        let mut doc = self.clone();
        for block in &mut doc.blocks {
            let lines = match block {
                DocBlock::Paragraph(i) | DocBlock::Quote(i) => std::slice::from_mut(i),
                DocBlock::List { items, .. } => items.as_mut_slice(),
                DocBlock::Code { .. } | DocBlock::Other(_) => continue,
            };
            for inline in lines.iter_mut().flatten() {
                match inline {
                    Inline::Emoji { name, .. } => *name = emoji_names::send_name(name, custom),
                    // A code typed out, which Slack reads in plain text.
                    Inline::Text { text, style } if !style.code => {
                        *text = emoji_names::text_names(text, custom);
                    }
                    _ => {}
                }
            }
        }
        doc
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
        let typed = &rest[at.clone()];
        // Slack links a `www.` address with `http://` in front and shows what was typed.
        let bare = typed
            .get(..4)
            .is_some_and(|s| s.eq_ignore_ascii_case("www."));
        out.push(Inline::Link {
            url: if bare {
                format!("http://{typed}")
            } else {
                typed.into()
            },
            text: bare.then(|| typed.into()),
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
        Inline::Emoji { name, style, .. } if custom.contains(name) => {
            RichTextInline::emoji(name, None, None, pill_style(*style))
        }
        Inline::Emoji {
            name,
            skin_tone,
            style,
        } => {
            let name = emoji_names::send_name(name, custom);
            // Two tones are in the name; Slack takes them as the characters.
            let (base, tones) = split_tones(&name);
            let tones = if tones.is_empty() {
                skin_tone.iter().copied().collect()
            } else {
                tones
            };
            let unicode = emoji_unicode(base, &tones);
            RichTextInline::emoji(base, unicode.as_deref(), *skin_tone, pill_style(*style))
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
            let (base, named) = split_tones(name);
            let drawn = unicode.as_deref().map(tones_of_unicode).unwrap_or_default();
            let (name, tone) = match [&named, &drawn].into_iter().find(|t| t.len() == 2) {
                Some(two) => (two_tone_name(base, [two[0], two[1]]), None),
                None => {
                    let one = skin_tone
                        .or(named.first().copied())
                        .or(drawn.first().copied())
                        .filter(|t| (2..=6).contains(t));
                    (base.to_string(), one)
                }
            };
            Inline::Emoji {
                name,
                skin_tone: tone,
                style: style_in(*style),
            }
        }
        RichTextInline::Other(v) => Inline::Other(v.clone()),
    }
}

/// `wave::skin-tone-3` as (`wave`, 3).
pub(super) fn split_tone(name: &str) -> (&str, Option<u8>) {
    let (base, tones) = split_tones(name);
    (base, tones.first().copied())
}

/// `handshake::skin-tone-2::skin-tone-3` as (`handshake`, [2, 3]).
fn split_tones(name: &str) -> (&str, Vec<u8>) {
    let mut parts = name.split("::skin-tone-");
    let base = parts.next().unwrap_or(name);
    let tones = parts.filter_map(|n| n.parse().ok().filter(|t| (2..=6).contains(t)));
    (base, tones.collect())
}

/// The name an [`Inline::Emoji`] has for two people's tones.
pub(super) fn two_tone_name(base: &str, [a, b]: [u8; 2]) -> String {
    format!("{base}::skin-tone-{a}::skin-tone-{b}")
}

/// The tones of a code point list such as `1f44b-1f3fc` (modifiers U+1F3FB to U+1F3FF), each
/// once.
fn tones_of_unicode(unicode: &str) -> Vec<u8> {
    let mut tones: Vec<u8> = unicode
        .split('-')
        .filter_map(|cp| u32::from_str_radix(cp, 16).ok())
        .filter(|cp| (0x1f3fb..=0x1f3ff).contains(cp))
        .map(|cp| (cp - 0x1f3fb + 2) as u8)
        .collect();
    tones.dedup();
    tones
}

/// Lowercase hex code points joined by `-`, the toned form when the emoji has one.
fn emoji_unicode(name: &str, tones: &[u8]) -> Option<String> {
    let glyph = emoji_names::with_tones(name, tones)?;
    let points: Vec<String> = glyph.chars().map(|c| format!("{:x}", c as u32)).collect();
    Some(points.join("-"))
}
