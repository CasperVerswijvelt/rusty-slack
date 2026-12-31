//! Inline message content: spans to `rich()` text, with search highlights.

use super::{Pane, State, avatar, profile, reactions, right_click::Words, theme::*};
use rune::{
    Color, El, InlineAlign, InlineBox, InlineImage, Link, LinkPaint, Pixels, Span as Run,
    TextStyle, col, el, rich, row, text,
};
use slack_core::{MessageRow, Span};
use std::ops::Range;

/// The inline spans of one message, collected into one `rich()` text.
#[derive(Default)]
struct Inline {
    text: String,
    runs: Vec<Run>,
    links: Vec<Link>,
    /// Custom emoji drawn over their `:name:` bytes (pixels once loaded; none reserves the space).
    images: Vec<(std::ops::Range<usize>, String, Option<Pixels>)>,
    /// A preview of a message: its links and mentions are drawn but do nothing.
    quoted: bool,
    /// A message of emoji alone: they are drawn large.
    large: bool,
    /// Elements in the line (what stands beside a compact row's name), each before its byte.
    boxes: Vec<(usize, InlineBox, El)>,
    /// Everything is underlined in this colour: the words of a linked title.
    lined: Option<Color>,
    /// No squares beside hex values: a linked title, a one-line preview.
    no_swatches: bool,
    /// The bytes with a line through them.
    strikes: Vec<(usize, usize, Option<Color>)>,
}

impl Inline {
    fn push(&mut self, s: &str, style: impl FnOnce(Run) -> Run) {
        let start = self.text.len();
        self.text.push_str(s);
        if !s.is_empty() {
            let run = style(Run::new(start, self.text.len()));
            self.runs.push(match self.lined {
                Some(c) => run.underline(c),
                None => run,
            });
        }
    }

    /// Draws a line through the text from `start` on when `style` is struck.
    fn strike(&mut self, start: usize, style: slack_core::TextStyle) {
        if style.strike {
            self.strikes.push((start, self.text.len(), None));
        }
    }

    /// The side of a custom emoji's image.
    fn emoji_size(&self) -> f32 {
        if self.large {
            LARGE_EMOJI
        } else {
            EMOJI_TEXT_IMAGE
        }
    }

    fn flush(&mut self, t: &Theme, out: &mut Vec<El>) {
        if self.text.is_empty() {
            return;
        }
        let quoted = self.quoted;
        let large = self.large;
        let this = std::mem::take(self);
        (self.quoted, self.large, self.lined) = (quoted, large, this.lined);
        self.no_swatches = this.no_swatches;
        let (font, line) = if large {
            (LARGE_EMOJI, LARGE_EMOJI_LINE_H)
        } else {
            (BODY_FONT, BODY_LINE_H)
        };
        let s = this.emoji_size();
        let words = Words(this.text.clone());
        let mut e = rich(this.text, this.runs)
            .font(TextStyle::new(font, 400.0).lh(line))
            .color(t.text_body)
            .wrap_anywhere()
            .selectable(true)
            .selection_color(t.text_selection)
            .data(words)
            .strikes(this.strikes);
        if !quoted && !this.links.is_empty() {
            for l in this.links {
                e = e.link(l);
            }
            // The link id is the address, or a mention's (`slack_core::route_link`).
            e = e.on_link(State::follow_link);
        }
        for (at, slot, child) in this.boxes {
            e = e.inline(at, slot, child);
        }
        for (range, name, px) in this.images {
            // The bytes stay for selection, copy and search; the label names it for readers.
            // Without pixels yet the image still takes its width, so landing moves nothing.
            e = e.inline_image(
                range,
                InlineImage::new(px.unwrap_or_else(Pixels::new), s, s * 0.8, s * 0.2).label(name),
            );
        }
        out.push(e);
    }
}

/// No highlighted ranges: a message in the channel.
pub(super) const NO_HITS: &[Range<usize>] = &[];

/// `m`'s keyword hits grouped by span, for [`content`]. Empty, and no allocation, for a row
/// without hits.
pub(super) fn keyword_ranges(m: &slack_core::MessageRow) -> Vec<Vec<Range<usize>>> {
    if m.keyword_hits.is_empty() {
        return Vec::new();
    }
    let mut out = vec![Vec::new(); m.spans.len()];
    for (i, r) in &m.keyword_hits {
        if let Some(v) = out.get_mut(*i) {
            v.push(r.clone());
        }
    }
    out
}

/// Pushes `text` with `base` applied; each of `hits` (byte ranges of `text`) is also on a tint:
/// bold on the search tint in a result (`search`), else your keyword's tint at the text's weight.
fn push_hits(
    cur: &mut Inline,
    text: &str,
    hits: &[Range<usize>],
    search: bool,
    t: &Theme,
    base: impl Fn(Run) -> Run,
) {
    let bg = if search { t.search_hit } else { t.keyword_hit };
    let mut at = 0;
    for h in hits {
        let (a, b) = (h.start.max(at), h.end.min(text.len()));
        if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
            continue;
        }
        cur.push(&text[at..a], &base);
        cur.push(&text[a..b], |r| {
            let r = base(r);
            let r = if search { r.weight(700.0) } else { r };
            r.bg(bg, SEARCH_HIT_RADIUS)
        });
        at = b;
    }
    cur.push(&text[at..], &base);
}

/// Inline spans as `rich()` text; a code block ends the run and is a box of its own. Each span
/// comes with the byte ranges of its text to highlight (a search result), else none. In a search
/// result (`in_search`) yellow means a hit: mentions take the link tint only. On a row under
/// the jump's tint (`flash`) mention chips take a fill that stands out from it.
pub(super) fn content<'a>(
    s: &State,
    spans: impl Iterator<Item = (&'a Span, &'a [Range<usize>])>,
    edited: bool,
    in_search: bool,
    flash: bool,
    t: &Theme,
) -> Vec<El> {
    let cur = Inline::default();
    build(s, cur, spans, edited, in_search, flash, t)
}

/// The words of a message that is emoji alone, drawn large.
pub(super) fn large<'a>(
    s: &State,
    spans: impl Iterator<Item = (&'a Span, &'a [Range<usize>])>,
    edited: bool,
    t: &Theme,
) -> Vec<El> {
    let cur = Inline {
        large: true,
        ..Inline::default()
    };
    build(s, cur, spans, edited, false, false, t)
}

/// As [`content`], for a message in the channel or a thread, with the author's name in front of
/// its first paragraph (a compact row): bold, a press opens the profile, the APP badge and the
/// status emoji after it.
pub(super) fn named<'a>(
    s: &State,
    m: &MessageRow,
    pane: Pane,
    spans: impl Iterator<Item = (&'a Span, &'a [Range<usize>])>,
    flash: bool,
    t: &Theme,
) -> Vec<El> {
    let mut cur = Inline::default();
    let c = t.text_strong;
    cur.push(&m.author, |r| r.color(c).weight(900.0));
    if let Some(id) = m.author_id.as_ref().filter(|_| s.view.dialog.is_none()) {
        let link = Link::new(0..cur.text.len(), slack_core::user_link(id));
        cur.links.push(link.hover(LinkPaint::new().underline(c)));
    }
    let slot = |w, h| {
        InlineBox::new(w, h)
            .align(InlineAlign::TextCenter)
            .keep_with_prev(true)
    };
    if let Some(e) = &m.author_status {
        cur.push(" ", |r| r);
        let key = format!("author-status-{}{}", pane.prefix(), m.ts);
        let chip = profile::status_chip(s, &e.emoji, &e.label, COMPACT_STATUS, key, t);
        let at = cur.text.len();
        cur.boxes
            .push((at, slot(COMPACT_STATUS, COMPACT_STATUS), chip));
    }
    if m.app {
        cur.push(" ", |r| r);
        let at = cur.text.len();
        let badge = avatar::app_badge(t);
        cur.boxes
            .push((at, slot(COMPACT_APP_W, COMPACT_APP_H), badge));
    }
    cur.push(" ", |r| r);
    build(s, cur, spans, m.edited, false, flash, t)
}

/// The words of a title that links to a website, underlined whole in `color` when links are.
pub(super) fn linked_title(s: &State, spans: &[Span], color: Color, t: &Theme) -> Vec<El> {
    let cur = Inline {
        lined: s.underline_links.get().then_some(color),
        no_swatches: true,
        ..Inline::default()
    };
    let spans = spans.iter().map(|sp| (sp, NO_HITS));
    build(s, cur, spans, false, false, false, t)
}

/// Spans cut to one line, for a preview row.
pub(super) fn preview_line(s: &State, spans: &[Span], t: &Theme) -> Vec<El> {
    let cur = Inline {
        no_swatches: true,
        ..Inline::default()
    };
    let line = slack_core::one_line(spans);
    let spans = line.iter().map(|sp| (sp, NO_HITS));
    build(s, cur, spans, false, false, false, t)
}

/// Spans as [`content`] draws them, in a preview: nothing in it can be pressed.
pub(super) fn quoted(s: &State, spans: &[Span], t: &Theme) -> Vec<El> {
    let cur = Inline {
        quoted: true,
        ..Inline::default()
    };
    let spans = spans.iter().map(|sp| (sp, NO_HITS));
    build(s, cur, spans, false, false, false, t)
}

fn build<'a>(
    s: &State,
    mut cur: Inline,
    spans: impl Iterator<Item = (&'a Span, &'a [Range<usize>])>,
    edited: bool,
    in_search: bool,
    flash: bool,
    t: &Theme,
) -> Vec<El> {
    let mut out = Vec::new();
    // Where in `out` the open quote's boxes start.
    let mut quote = None;
    // A mention in a dialog is plain: its card would open under the dialog.
    let mentions = s.view.dialog.is_none();
    // What the span before ends with, on the same line.
    let mut before = None;
    let mut spans = spans.peekable();
    while let Some((span, hits)) = spans.next() {
        let after = spans.peek().and_then(|(next, _)| next.edges().0);
        let around = (std::mem::replace(&mut before, span.edges().1), after);
        match span {
            Span::Text { text, style } => {
                let (th, style) = (*t, *style);
                let start = cur.text.len();
                push_hits(&mut cur, text, hits, in_search, t, |mut r| {
                    let mut color = th.text_body;
                    if style.code {
                        color = th.code_text;
                        r = r.mono().color(color).bg(th.code_fill, 3.0);
                    }
                    styled(r, style, color)
                });
                cur.strike(start, style);
                if s.settings.color_swatches && !style.code && !cur.no_swatches {
                    swatches(&mut cur, start, text, around, t);
                }
            }
            Span::QuoteStart => {
                cur.flush(t, &mut out);
                quote = Some(out.len());
            }
            Span::QuoteEnd => {
                cur.flush(t, &mut out);
                if let Some(at) = quote.take() {
                    let inner = out.split_off(at);
                    out.push(quote_box(inner, t));
                }
            }
            Span::CodeBlock(code) => {
                cur.flush(t, &mut out);
                let code = code.trim_end_matches('\n');
                let font = TextStyle::new(BODY_FONT * 0.92, 400.0).mono();
                let body = if hits.is_empty() {
                    text(code.to_string())
                } else {
                    let mut runs = Inline::default();
                    push_hits(&mut runs, code, hits, in_search, t, |r| r);
                    rich(runs.text, runs.runs)
                };
                out.push(
                    col()
                        .w_full()
                        .my(z(3.0))
                        .px(z(8.0))
                        .py(z(8.0))
                        .radius(z(4.0))
                        .fill(t.pane_bg_raised)
                        .border(1.0, t.divider)
                        .child(
                            // A long line scrolls sideways instead of widening the column.
                            col().w_full().scroll_x().child(
                                body.font(font)
                                    .color(t.text_body)
                                    .selectable(true)
                                    .selection_color(t.text_selection)
                                    .data(Words(code.to_string())),
                            ),
                        ),
                );
            }
            Span::Link { url, text, style } => {
                let c = if flash { t.link_flash } else { t.link };
                let start = cur.text.len();
                let lined = s.underline_links.get();
                push_hits(&mut cur, text, hits, in_search, t, |r| {
                    let r = styled(r.color(c), *style, c);
                    if lined { r.underline(c) } else { r }
                });
                cur.strike(start, *style);
                let end = cur.text.len();
                cur.links.push(
                    Link::new(start..end, url.clone())
                        .href(url.clone())
                        .hover(LinkPaint::new().underline(c)),
                );
            }
            // Yours keeps the yellow highlight; anyone else's gets the link tint.
            Span::UserMention {
                id,
                name,
                is_self,
                style,
                ..
            } => {
                let bg = if flash {
                    t.mention_flash
                } else if *is_self && !in_search {
                    t.highlight_yellow
                } else {
                    t.mention_tint
                };
                let start = cur.text.len();
                mention(&mut cur, format!("@{name}"), *style, bg, t);
                if mentions {
                    press(&mut cur, start, slack_core::user_link(id), t);
                }
            }
            // A group you are in reads as a mention of you.
            Span::GroupMention {
                id,
                name,
                is_self,
                style,
            } => {
                let bg = if flash {
                    t.mention_flash
                } else if *is_self && !in_search {
                    t.highlight_yellow
                } else {
                    t.mention_tint
                };
                let start = cur.text.len();
                mention(&mut cur, format!("@{name}"), *style, bg, t);
                if mentions {
                    press(&mut cur, start, slack_core::group_link(id), t);
                }
            }
            Span::Broadcast { name, style } => {
                let bg = if flash {
                    t.mention_flash
                } else if in_search {
                    t.mention_tint
                } else {
                    t.highlight_yellow
                };
                mention(&mut cur, format!("@{name}"), *style, bg, t)
            }
            Span::ChannelMention { id, name, style } => {
                let bg = if flash {
                    t.mention_flash
                } else {
                    t.mention_tint
                };
                let start = cur.text.len();
                mention(&mut cur, format!("#{name}"), *style, bg, t);
                if mentions {
                    press(&mut cur, start, slack_core::channel_link(id), t);
                }
            }
            Span::Emoji(e) => {
                let drawn = (!s.settings.emoji_as_text)
                    .then(|| reactions::custom_pixels(s, e, cur.emoji_size()))
                    .flatten();
                match drawn {
                    Some(px) => {
                        let name = e.as_text();
                        let start = cur.text.len();
                        cur.push(&name, |r| r);
                        let end = cur.text.len();
                        cur.images.push((start..end, name, px));
                    }
                    None => cur.push(&e.as_text(), |r| r),
                }
            }
        }
    }
    if edited {
        let c = t.text_tertiary;
        // On a line of its own after a box, it starts at the edge.
        let label = if cur.text.is_empty() {
            "(edited)"
        } else {
            " (edited)"
        };
        cur.push(label, |r| r.color(c).size(SECONDARY_FONT));
    }
    cur.flush(t, &mut out);
    out
}

/// A square of each hex value in `text`, which starts at byte `start`: a box glued to the value,
/// with no text of its own to read or copy.
fn swatches(
    cur: &mut Inline,
    start: usize,
    text: &str,
    around: (Option<char>, Option<char>),
    t: &Theme,
) {
    for (range, rgb) in slack_core::hex_colors(text, around) {
        let at = start + range.end;
        let square = el()
            .size(SWATCH, SWATCH)
            .radius(SWATCH_RADIUS)
            .fill(opaque(rgb))
            .border(1.0, t.border_strong)
            .key(format!("swatch-{at}"));
        let slot = InlineBox::new(SWATCH_GAP + SWATCH, SWATCH)
            .align(InlineAlign::TextCenter)
            .keep_with_prev(true);
        let held = row().pl(SWATCH_GAP).child(square);
        cur.boxes.push((at, slot, held));
    }
}

/// A quote: what it holds behind a bar, as the composer draws one. An empty one keeps a line.
fn quote_box(inner: Vec<El>, t: &Theme) -> El {
    let empty = inner.is_empty();
    let mut body = col().grow(1.0).shrink().min_w(0.0).children(inner);
    if empty {
        body = body.h(BODY_LINE_H);
    }
    row()
        .w_full()
        .my(z(3.2))
        .gap(z(9.6))
        .child(
            el().w(z(3.2))
                .radius(z(3.2))
                .fill(t.quote_bar)
                .key("quote-bar"),
        )
        .child(body)
}

/// Bold, italic and underline of text, a mention or a link drawn in `color`. A strike is a line
/// over the whole text ([`Inline::strike`]).
fn styled(mut r: Run, style: slack_core::TextStyle, color: Color) -> Run {
    if style.bold {
        r = r.weight(700.0);
    }
    if style.italic {
        r = r.italic();
    }
    if style.underline {
        r = r.underline(color);
    }
    r
}

/// Makes the text from `start` to the end a link with id `id`, underlined on hover.
fn press(cur: &mut Inline, start: usize, id: String, t: &Theme) {
    let link = Link::new(start..cur.text.len(), id);
    cur.links
        .push(link.hover(LinkPaint::new().underline(t.link)));
}

fn mention(cur: &mut Inline, label: String, style: slack_core::TextStyle, bg: Color, t: &Theme) {
    let start = cur.text.len();
    cur.push(&label, |r| {
        styled(r.color(t.mention_text).bg(bg, 2.0), style, t.mention_text)
    });
    cur.strike(start, style);
}
