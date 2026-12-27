//! `Doc` to and from Rune's rich `TextEdit`: a structural mapping and no decisions (what a
//! document may hold, what sends, what is blank is `slack-core`'s).
//!
//! One line of the field per paragraph, quote line, list item or code line. Marks carry the
//! styles and links; atomic pills carry the rest, by id: `user:U..`, `channel:C..`, `group:S..`,
//! `broadcast:here|channel|everyone`, `emoji:<name>:<tone>` and, for an element this client does
//! not edit, `other:<json>` (inline) or `other-block:<json>` (a line of its own), so it round
//! trips unchanged. A list's offset and border have no place in the field: core works the
//! numbering out again when it writes the blocks.

use rune::{Block, MAX_LIST_LEVEL, Mark, MarkRange, TextEdit};
use serde_json::Value;
use slack_core::{Broadcast, Doc, DocBlock, EmojiRef, Inline, PillNames, Style, emoji_ref};
use std::ops::Range;

pub(super) const EMOJI: &str = "emoji:";
const USER: &str = "user:";
const CHANNEL: &str = "channel:";
const GROUP: &str = "group:";
const BROADCAST: &str = "broadcast:";
pub(super) const OTHER: &str = "other:";
const OTHER_BLOCK: &str = "other-block:";
/// What a pill of an element this client does not draw says.
pub(super) const OTHER_LABEL: &str = "[unsupported]";

/// The block kinds the field keeps (list levels do not matter to Rune's allow list): headings and
/// rules a paste brings become paragraphs.
const BLOCKS: [Block; 4] = [
    Block::Bullet(0),
    Block::Numbered(0),
    Block::Quote,
    Block::Code,
];

/// An empty rich field.
pub(super) fn empty_edit() -> TextEdit {
    edit_from_doc(&Doc::default(), &PillNames::default())
}

/// The field for `doc`, the caret at its end; `names` words the mention pills.
pub(super) fn edit_from_doc(doc: &Doc, names: &PillNames) -> TextEdit {
    let mut b = Builder {
        names,
        text: String::new(),
        marks: Vec::new(),
        blocks: Vec::new(),
    };
    for block in &doc.blocks {
        match block {
            DocBlock::Paragraph(inlines) => b.inlines(Block::Paragraph, inlines),
            DocBlock::Quote(inlines) => b.inlines(Block::Quote, inlines),
            DocBlock::List {
                ordered,
                indent,
                items,
                ..
            } => {
                let level = (*indent).min(MAX_LIST_LEVEL);
                let kind = if *ordered {
                    Block::Numbered(level)
                } else {
                    Block::Bullet(level)
                };
                for item in items {
                    b.inlines(kind, item);
                }
            }
            DocBlock::Code { text: code, .. } => {
                for line in code.split('\n') {
                    b.line(Block::Code);
                    b.push(line, Vec::new());
                }
            }
            DocBlock::Other(v) => {
                b.line(Block::Paragraph);
                b.pill(format!("{OTHER_BLOCK}{v}"), OTHER_LABEL);
            }
        }
    }
    TextEdit::from_parts(b.text, b.marks, b.blocks).allow_blocks(BLOCKS)
}

struct Builder<'a> {
    names: &'a PillNames,
    text: String,
    marks: Vec<MarkRange>,
    blocks: Vec<Block>,
}

impl Builder<'_> {
    /// Starts the next line.
    fn line(&mut self, block: Block) {
        if !self.blocks.is_empty() {
            self.text.push('\n');
        }
        self.blocks.push(block);
    }

    fn push(&mut self, s: &str, marks: Vec<Mark>) {
        let start = self.text.len();
        self.text.push_str(s);
        if start < self.text.len() {
            for m in marks {
                self.marks.push(MarkRange::new(start..self.text.len(), m));
            }
        }
    }

    fn pill(&mut self, id: String, label: &str) {
        self.push(label, vec![Mark::Pill(id)]);
    }

    /// A pill under the style marks of its mention or emoji.
    fn styled_pill(&mut self, id: String, label: &str, style: Style) {
        let mut marks = style_marks(style);
        marks.push(Mark::Pill(id));
        self.push(label, marks);
    }

    /// A mention pill worded by core.
    fn named(&mut self, id: String, inline: &Inline, style: Style) {
        let label = self.names.label(inline).unwrap_or_default();
        self.styled_pill(id, &label, style);
    }

    fn inlines(&mut self, block: Block, inlines: &[Inline]) {
        self.line(block);
        for inline in inlines {
            match inline {
                Inline::Text { text, style } => self.push(text, style_marks(*style)),
                Inline::Link { url, text, style } => {
                    let mut marks = style_marks(*style);
                    marks.push(Mark::Link(url.clone()));
                    self.push(text.as_deref().unwrap_or(url), marks);
                }
                Inline::User(id, style) => self.named(format!("{USER}{id}"), inline, *style),
                Inline::Channel(id, style) => self.named(format!("{CHANNEL}{id}"), inline, *style),
                Inline::Group(id, style) => self.named(format!("{GROUP}{id}"), inline, *style),
                Inline::Broadcast(b, style) => {
                    let word = word(*b);
                    let id = format!("{BROADCAST}{word}");
                    self.styled_pill(id, &format!("@{word}"), *style);
                }
                Inline::Emoji {
                    name,
                    skin_tone,
                    style,
                } => {
                    let full = match skin_tone {
                        Some(t) => format!("{name}::skin-tone-{t}"),
                        None => name.clone(),
                    };
                    let (id, label) = emoji_pill(&emoji_ref(&full));
                    self.styled_pill(id, &label, *style);
                }
                Inline::Other(v) => {
                    // Core words what it can, a date; the rest says it is not drawn.
                    let label = self.names.label(inline);
                    self.pill(
                        format!("{OTHER}{v}"),
                        label.as_deref().unwrap_or(OTHER_LABEL),
                    );
                }
            }
        }
    }
}

fn word(b: Broadcast) -> &'static str {
    match b {
        Broadcast::Here => "here",
        Broadcast::Channel => "channel",
        Broadcast::Everyone => "everyone",
    }
}

fn style_marks(s: Style) -> Vec<Mark> {
    [
        (s.bold, Mark::Bold),
        (s.italic, Mark::Italic),
        (s.underline, Mark::Underline),
        (s.strike, Mark::Strike),
        (s.code, Mark::Code),
    ]
    .into_iter()
    .filter_map(|(on, m)| on.then_some(m))
    .collect()
}

/// The pill id and label of emoji `e`: its glyph when it is a standard one (with the tone), else
/// `:name:` (D14). A name with a `::skin-tone-N` suffix carries the tone into the id.
pub(super) fn emoji_pill(e: &EmojiRef) -> (String, String) {
    // Two tones stay in the name.
    let (name, tone) = match e.name.split_once("::skin-tone-") {
        Some((name, tone)) if !tone.contains("::") => (name, tone),
        _ => (e.name.as_str(), ""),
    };
    let label = e.unicode.clone().unwrap_or_else(|| format!(":{name}:"));
    (format!("{EMOJI}{name}:{tone}"), label)
}

/// Puts a pill in place of `range`, in the style being typed in, which stays on after it.
pub(super) fn styled_replace_with_pill(
    edit: &mut TextEdit,
    range: Range<usize>,
    id: String,
    label: &str,
) {
    let on: Vec<Mark> = [
        Mark::Bold,
        Mark::Italic,
        Mark::Underline,
        Mark::Strike,
        Mark::Code,
    ]
    .into_iter()
    .filter(|m| edit.has_mark(m))
    .collect();
    edit.undo_group(|e| {
        e.replace_with_pill(range, id, label);
        let end = e.range().1;
        e.set_selection(end - label.len(), end);
        for m in &on {
            e.set_mark(m.clone());
        }
        e.set_caret(end);
        for m in on {
            if !e.has_mark(&m) {
                e.toggle_mark(m);
            }
        }
    });
}

/// A part of a line: text, or the block an `other-block:` pill stands for.
enum Part {
    Text(Range<usize>),
    /// `None` for a pill whose block cannot be read back: nothing is sent for it.
    Block(Option<Value>),
}

/// `line` cut at its `other-block:` pills. A line without one is one text part (even when empty);
/// around a pill only the text that is there is kept.
fn parts_of(edit: &TextEdit, line: Range<usize>) -> Vec<Part> {
    let mut pills: Vec<_> = edit
        .pills()
        .filter(|(r, id)| id.starts_with(OTHER_BLOCK) && line.start <= r.start && r.end <= line.end)
        .collect();
    if pills.is_empty() {
        return vec![Part::Text(line)];
    }
    pills.sort_by_key(|(r, _)| r.start);
    let mut out = Vec::new();
    let mut at = line.start;
    for (r, id) in pills {
        if at < r.start {
            out.push(Part::Text(at..r.start));
        }
        let block = id
            .strip_prefix(OTHER_BLOCK)
            .and_then(|j| serde_json::from_str(j).ok());
        out.push(Part::Block(block));
        at = r.end;
    }
    if at < line.end {
        out.push(Part::Text(at..line.end));
    }
    out
}

/// Whether a line the selection (or caret) touches holds the pill of an unsupported element,
/// inline or a block.
pub(super) fn holds_block_pill(edit: &TextEdit) -> bool {
    let (from, to) = edit.range();
    edit.paragraphs().into_iter().any(|p| {
        p.range.start <= to
            && from <= p.range.end
            && edit.pills().any(|(r, id)| {
                (id.starts_with(OTHER) || id.starts_with(OTHER_BLOCK))
                    && p.range.start <= r.start
                    && r.end <= p.range.end
            })
    })
}

/// How many times the field says `[unsupported]` outside an `other:` or `other-block:` pill: text
/// Rune left when it dropped such a pill (a join into a code line, a cut and paste back).
pub(super) fn stray_labels(edit: &TextEdit) -> usize {
    let pills: Vec<_> = edit
        .pills()
        .filter(|(_, id)| id.starts_with(OTHER) || id.starts_with(OTHER_BLOCK))
        .map(|(r, _)| r)
        .collect();
    edit.text
        .match_indices(OTHER_LABEL)
        .filter(|(at, l)| {
            !pills
                .iter()
                .any(|r| r.start <= *at && at + l.len() <= r.end)
        })
        .count()
}

/// Whether the field has more of them than the `baseline` it opened with: saving would send the
/// label as text and lose the element it stood for.
pub(super) fn lost_pill(edit: &TextEdit, baseline: usize) -> bool {
    stray_labels(edit) > baseline
}

/// The document the field holds. A pill of a block this client does not edit gives the block back
/// unchanged wherever it sits; text around it on its line becomes a block of that line's kind.
pub(super) fn doc_from_edit(edit: &TextEdit) -> Doc {
    let mut blocks: Vec<DocBlock> = Vec::new();
    // Whether the last block came from a code line, so only those join into one code block.
    let mut in_code = false;
    for p in edit.paragraphs() {
        for part in parts_of(edit, p.range.clone()) {
            let range = match part {
                Part::Text(r) => r,
                Part::Block(v) => {
                    in_code = false;
                    blocks.extend(v.map(DocBlock::Other));
                    continue;
                }
            };
            let was_code = std::mem::replace(&mut in_code, p.block == Block::Code);
            match p.block {
                Block::Code => {
                    let line = &edit.text[range];
                    match blocks.last_mut() {
                        Some(DocBlock::Code { text: code, .. }) if was_code => {
                            code.push('\n');
                            code.push_str(line);
                        }
                        _ => blocks.push(DocBlock::code(line)),
                    }
                }
                Block::Bullet(level) | Block::Numbered(level) => {
                    let ordered = matches!(p.block, Block::Numbered(_));
                    let item = inlines_of(edit, range);
                    match blocks.last_mut() {
                        Some(DocBlock::List {
                            ordered: o,
                            indent,
                            items,
                            ..
                        }) if *o == ordered && *indent == level => items.push(item),
                        _ => blocks.push(DocBlock::List {
                            ordered,
                            indent: level,
                            offset: 0,
                            border: false,
                            items: vec![item],
                        }),
                    }
                }
                Block::Quote => blocks.push(DocBlock::Quote(inlines_of(edit, range))),
                _ => blocks.push(DocBlock::Paragraph(inlines_of(edit, range))),
            }
        }
    }
    Doc { blocks }
}

/// The inlines of the line at `line`: text cut where a mark starts or ends, a pill as its own
/// inline.
fn inlines_of(edit: &TextEdit, line: Range<usize>) -> Vec<Inline> {
    let marks = edit.marks();
    let mut cuts = vec![line.start, line.end];
    for m in marks {
        for at in [m.start, m.end] {
            if line.contains(&at) {
                cuts.push(at);
            }
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<Inline> = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let covering = || marks.iter().filter(move |m| m.start <= a && b <= m.end);
        let label = &edit.text[a..b];
        let mut style = Style::default();
        let mut link = None;
        let mut pill = None;
        for m in covering() {
            match &m.mark {
                Mark::Bold => style.bold = true,
                Mark::Italic => style.italic = true,
                Mark::Underline => style.underline = true,
                Mark::Strike => style.strike = true,
                Mark::Code => style.code = true,
                Mark::Link(url) => link = Some(url.clone()),
                Mark::Pill(id) => pill = Some(id.as_str()),
                _ => {}
            }
        }
        let inline = match (pill.and_then(|id| pill_inline(id, style)), link) {
            (Some(i), _) => i,
            (None, Some(url)) => Inline::Link {
                text: (label != url).then(|| label.to_string()),
                url,
                style,
            },
            (None, None) => Inline::Text {
                text: label.to_string(),
                style,
            },
        };
        match (out.last_mut(), inline) {
            (
                Some(Inline::Text { text, style: s }),
                Inline::Text {
                    text: more,
                    style: next,
                },
            ) if *s == next => text.push_str(&more),
            (_, inline) => out.push(inline),
        }
    }
    out
}

/// The inline a pill id stands for, in the style of its marks; `None` for an id this client did
/// not write.
fn pill_inline(id: &str, style: Style) -> Option<Inline> {
    if let Some(u) = id.strip_prefix(USER) {
        Some(Inline::User(u.to_string(), style))
    } else if let Some(c) = id.strip_prefix(CHANNEL) {
        Some(Inline::Channel(c.to_string(), style))
    } else if let Some(g) = id.strip_prefix(GROUP) {
        Some(Inline::Group(g.to_string(), style))
    } else if let Some(b) = id.strip_prefix(BROADCAST) {
        let range = match b {
            "here" => Broadcast::Here,
            "channel" => Broadcast::Channel,
            "everyone" => Broadcast::Everyone,
            _ => return None,
        };
        Some(Inline::Broadcast(range, style))
    } else if let Some(e) = id.strip_prefix(EMOJI) {
        let (name, tone) = e.rsplit_once(':')?;
        Some(Inline::Emoji {
            name: name.to_string(),
            skin_tone: tone.parse().ok(),
            style,
        })
    } else if let Some(o) = id.strip_prefix(OTHER) {
        serde_json::from_str(o).ok().map(Inline::Other)
    } else {
        None
    }
}

#[cfg(test)]
#[path = "richtext_edit_style_tests.rs"]
mod style_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Key, KeyEvent, Mods};
    use serde_json::json;

    fn text(t: &str, style: Style) -> Inline {
        Inline::Text {
            text: t.into(),
            style,
        }
    }

    /// A document in canonical form survives the field and back, unknown elements included.
    #[test]
    fn doc_round_trips_through_the_field() {
        let bold = Style {
            bold: true,
            code: false,
            ..Style::default()
        };
        let both = Style {
            bold: true,
            italic: true,
            ..Style::default()
        };
        let doc = Doc {
            blocks: vec![
                DocBlock::Paragraph(vec![
                    text("a ", Style::default()),
                    text("b", bold),
                    text("c", both),
                    Inline::Link {
                        url: "https://x.test".into(),
                        text: Some("site".into()),
                        style: bold,
                    },
                    Inline::Link {
                        url: "https://y.test".into(),
                        text: None,
                        style: Style::default(),
                    },
                    Inline::User("U1".into(), Default::default()),
                    Inline::Channel("C1".into(), Default::default()),
                    Inline::Group("S1".into(), Default::default()),
                    Inline::Broadcast(Broadcast::Here, Default::default()),
                    Inline::Emoji {
                        name: "wave".into(),
                        skin_tone: Some(3),
                        style: Default::default(),
                    },
                    Inline::Emoji {
                        name: "handshake::skin-tone-2::skin-tone-3".into(),
                        skin_tone: None,
                        style: Default::default(),
                    },
                    Inline::Emoji {
                        name: "partyparrot".into(),
                        skin_tone: None,
                        style: Default::default(),
                    },
                    Inline::Other(json!({"type": "date", "timestamp": 5})),
                ]),
                DocBlock::Paragraph(vec![]),
                DocBlock::List {
                    ordered: false,
                    indent: 0,
                    offset: 0,
                    border: false,
                    items: vec![vec![text("one", Style::default())], vec![]],
                },
                DocBlock::List {
                    ordered: true,
                    indent: 1,
                    offset: 0,
                    border: false,
                    items: vec![vec![text("two", Style::default())]],
                },
                DocBlock::Quote(vec![text("q", Style::default())]),
                DocBlock::code("fn a() {\n  1\n}"),
                DocBlock::Other(json!({"type": "rich_text_unknown"})),
            ],
        };
        assert_eq!(
            doc_from_edit(&edit_from_doc(&doc, &PillNames::default())),
            doc
        );
    }

    fn unknown() -> Value {
        json!({"type": "rich_text_unknown", "n": 1})
    }

    /// The text of every inline of `doc`, to check no label went out as text.
    fn sent_text(doc: &Doc) -> String {
        format!("{doc:?}")
    }

    fn only_block_kept(doc: &Doc) {
        let kept = doc
            .blocks
            .iter()
            .filter(|b| **b == DocBlock::Other(unknown()))
            .count();
        assert_eq!(kept, 1, "{doc:?}");
        assert!(!sent_text(doc).contains(OTHER_LABEL), "{doc:?}");
    }

    fn after_block() -> Doc {
        Doc {
            blocks: vec![DocBlock::Other(unknown())],
        }
    }

    /// Text typed on the line of the pill: the block comes back as it was, the text beside it is
    /// a paragraph of its own.
    #[test]
    fn block_pill_keeps_its_block_when_text_joins_its_line() {
        let mut edit = edit_from_doc(&after_block(), &PillNames::default());
        edit.insert(" more");
        let doc = doc_from_edit(&edit);
        only_block_kept(&doc);
        assert_eq!(
            doc.blocks,
            vec![
                DocBlock::Other(unknown()),
                DocBlock::Paragraph(vec![text(" more", Style::default())])
            ]
        );
        // And in front of it.
        let mut edit = edit_from_doc(&after_block(), &PillNames::default());
        edit.set_caret(0);
        edit.insert("see ");
        let doc = doc_from_edit(&edit);
        only_block_kept(&doc);
        assert_eq!(
            doc.blocks,
            vec![
                DocBlock::Paragraph(vec![text("see ", Style::default())]),
                DocBlock::Other(unknown()),
            ]
        );
    }

    /// The same for a pill in a quote and a list item. A code line holds plain text (Rune turns a
    /// pill into its label there), so the strip refuses code format on a line with one.
    #[test]
    fn block_pill_keeps_its_block_in_quote_and_list() {
        for kind in [Block::Quote, Block::Bullet(0), Block::Numbered(0)] {
            let mut edit = edit_from_doc(&after_block(), &PillNames::default());
            edit.toggle_block(kind);
            let doc = doc_from_edit(&edit);
            assert_eq!(doc.blocks, vec![DocBlock::Other(unknown())], "{kind:?}");
            edit.insert(" more");
            let doc = doc_from_edit(&edit);
            only_block_kept(&doc);
            assert_eq!(doc.blocks.len(), 2, "{kind:?}: {doc:?}");
            assert!(
                !matches!(doc.blocks[1], DocBlock::Paragraph(_)),
                "{kind:?}: {doc:?}"
            );
        }
    }

    #[test]
    fn code_format_is_refused_on_a_line_with_a_block_pill() {
        let mut edit = edit_from_doc(&after_block(), &PillNames::default());
        assert!(holds_block_pill(&edit));
        edit.insert(" more");
        assert!(holds_block_pill(&edit));
        assert!(!holds_block_pill(&empty_edit()));
        let doc = Doc {
            blocks: vec![
                DocBlock::Other(unknown()),
                DocBlock::Paragraph(vec![text("far below", Style::default())]),
            ],
        };
        // The caret on the second line does not touch the pill's line.
        assert!(!holds_block_pill(&edit_from_doc(
            &doc,
            &PillNames::default()
        )));
    }

    fn key(edit: &mut TextEdit, key: Key) {
        edit.key(
            &KeyEvent {
                key,
                mods: Mods::NONE,
            },
            None,
        );
    }

    /// Backspace joining the pill's line into a code line above: Rune turns the pill into its
    /// label there.
    #[test]
    fn dropped_block_pill_is_counted_after_backspace_into_code() {
        let doc = Doc {
            blocks: vec![DocBlock::code("x"), DocBlock::Other(unknown())],
        };
        let mut edit = edit_from_doc(&doc, &PillNames::default());
        assert_eq!(stray_labels(&edit), 0);
        edit.set_caret(2);
        key(&mut edit, Key::Backspace);
        assert!(edit.text.contains(OTHER_LABEL), "{:?}", edit.text);
        assert!(lost_pill(&edit, 0));
    }

    /// Cutting the pill and pasting back what the clipboard holds as text.
    #[test]
    fn dropped_pill_is_counted_after_cut_and_paste() {
        let doc = Doc {
            blocks: vec![DocBlock::Paragraph(vec![
                text("a ", Style::default()),
                Inline::Other(json!({"type": "date"})),
            ])],
        };
        let mut edit = edit_from_doc(&doc, &PillNames::default());
        assert!(!lost_pill(&edit, 0));
        edit.set_selection(2, edit.text.len());
        let cut = edit.selected().to_string();
        key(&mut edit, Key::Backspace);
        assert!(!lost_pill(&edit, 0));
        edit.paste(&cut);
        assert!(lost_pill(&edit, 0), "{:?}", edit.text);
    }

    /// "Code block" on a line holding an inline unsupported element.
    #[test]
    fn dropped_pill_is_counted_after_code_block_on_its_line() {
        let doc = Doc {
            blocks: vec![DocBlock::Paragraph(vec![
                text("a ", Style::default()),
                Inline::Other(json!({"type": "date"})),
            ])],
        };
        let mut edit = edit_from_doc(&doc, &PillNames::default());
        edit.toggle_block(Block::Code);
        assert!(lost_pill(&edit, 0), "{:?}", edit.text);
    }

    /// A message that really says the word opens with it counted: saving it is fine, and so is a
    /// pill that is still there.
    #[test]
    fn a_message_with_the_word_is_no_loss() {
        let doc = Doc {
            blocks: vec![
                DocBlock::Paragraph(vec![text("say [unsupported] ", Style::default())]),
                DocBlock::Other(unknown()),
                DocBlock::Paragraph(vec![Inline::Other(json!({"type": "date"}))]),
            ],
        };
        let edit = edit_from_doc(&doc, &PillNames::default());
        let opened = stray_labels(&edit);
        assert_eq!(opened, 1);
        assert!(!lost_pill(&edit, opened));
        // One more typed is a loss as far as the count can tell.
        let mut more = edit_from_doc(&doc, &PillNames::default());
        more.insert("[unsupported]");
        assert!(lost_pill(&more, opened));
    }

    #[test]
    fn code_format_is_refused_on_a_line_with_an_inline_other_pill() {
        let doc = Doc {
            blocks: vec![DocBlock::Paragraph(vec![Inline::Other(
                json!({"type": "date"}),
            )])],
        };
        assert!(holds_block_pill(&edit_from_doc(
            &doc,
            &PillNames::default()
        )));
    }

    /// Backspace at the start of the line after joins it to the line above the pill.
    #[test]
    fn block_pill_survives_lines_joined_with_backspace() {
        let doc = Doc {
            blocks: vec![
                DocBlock::Paragraph(vec![text("a", Style::default())]),
                DocBlock::Other(unknown()),
            ],
        };
        let mut edit = edit_from_doc(&doc, &PillNames::default());
        edit.set_caret(2);
        edit.key(
            &KeyEvent {
                key: Key::Backspace,
                mods: Mods::NONE,
            },
            None,
        );
        assert!(!edit.text.contains('\n'), "{:?}", edit.text);
        let out = doc_from_edit(&edit);
        only_block_kept(&out);
        assert_eq!(
            out.blocks[0],
            DocBlock::Paragraph(vec![text("a", Style::default())])
        );
    }

    /// A copy of the pill (pasted into the same or another field) never sends its label; only
    /// deleting the pill drops the block.
    #[test]
    fn block_pill_copies_send_the_block_not_the_label_and_deleting_drops_it() {
        let mut edit = edit_from_doc(&after_block(), &PillNames::default());
        let id = format!("{OTHER_BLOCK}{}", unknown());
        edit.insert_pill(id, OTHER_LABEL);
        let doc = doc_from_edit(&edit);
        assert!(!sent_text(&doc).contains(OTHER_LABEL), "{doc:?}");
        // A pill whose id cannot be read sends nothing.
        let mut edit = empty_edit();
        edit.insert_pill(format!("{OTHER_BLOCK}{{broken"), OTHER_LABEL);
        assert!(!sent_text(&doc_from_edit(&edit)).contains(OTHER_LABEL));
        // Deleting the pill removes the block.
        let mut edit = edit_from_doc(&after_block(), &PillNames::default());
        edit.key(
            &KeyEvent {
                key: Key::Backspace,
                mods: Mods::NONE,
            },
            None,
        );
        assert!(doc_from_edit(&edit).is_empty());
    }

    #[test]
    fn empty_field_is_an_empty_paragraph() {
        assert!(doc_from_edit(&empty_edit()).is_empty());
        assert!(empty_edit().is_rich());
    }
}
