//! Rich content under a message: link unfurls, bot attachments and forwarded cards, then its
//! Block Kit blocks (`blocks.rs`). Sizes in `slack-ui.md` "Unfurl attachment": design units,
//! which `z` scales (480 is 600 px at 100%). Core decides every fact (what hides, what is long,
//! where an image's box ends); this only draws it.

use super::{
    Pane, State,
    blocks::{Owner, Pictures},
    clickable::{clickable, roomy_line, tall, tall_below},
    icons,
    inline::{NO_HITS, content},
    motion::Motion,
    right_click::ClickedPicture,
    theme::*,
};
use rune::{
    Color, El, Span as Run, SurfaceFit, TextStyle, Tx, col, el, icon, rich as rich_text, row, text,
};
use slack_core::{
    AttachmentKind, AttachmentRow, Command, CopyImage, FieldRow, IconLabel, ImagePreview, MediaKey,
    MessageRow, Rgb, Span,
};
use std::time::Duration;

pub(super) const CARD_MAX_W: f32 = z(480.0);
const BAR_W: f32 = z(3.2);
const BAR_RADIUS: f32 = z(6.4);
const BODY_PAD_X: f32 = z(9.6);
const LINE_GAP: f32 = z(3.2);
/// Space above (4) and below (8) a card.
const CARD_TOP: f32 = z(3.2);
const CARD_BOTTOM: f32 = z(6.4);
const SMALL_ICON: f32 = z(12.8);
const AVATAR_ICON: f32 = z(16.0);
pub(super) const IMAGE_RADIUS: f32 = z(6.4);
const HIDE_BUTTON: f32 = z(19.2);
const HIDE_GLYPH: f32 = z(11.0);
/// A long text shows this many lines until "Show more".
const CLIP_LINES: usize = 5;

/// What hangs under message `m`: its blocks, then its attachments, in order.
pub(super) fn rich(s: &State, m: &MessageRow, t: &Theme, pane: Pane, menu: bool) -> Vec<El> {
    let owner = Owner {
        pane,
        ts: &m.ts,
        menu,
    };
    let scope = super::blocks::message_scope(&m.ts);
    let pictures = Pictures::Message(m);
    let mut out = super::blocks::blocks(s, &m.blocks, &scope, owner, pictures, t);
    let links = s.settings.link_previews;
    for a in m.attachments.iter().filter(|a| a.drawn(links)) {
        out.extend(attachment(s, m, a, t, owner));
    }
    out
}

pub(super) fn spans(s: &State, spans: &[Span], t: &Theme) -> Vec<El> {
    content(
        s,
        spans.iter().map(|sp| (sp, NO_HITS)),
        false,
        false,
        false,
        t,
    )
}

fn color_of(c: Rgb) -> Color {
    let Rgb(r, g, b) = c;
    Color::srgba(u32::from(r) << 24 | u32::from(g) << 16 | u32::from(b) << 8 | 0xff)
}

/// A decoded image of `key` filling `w` x `h`, an empty rounded box until it is decoded.
pub(super) fn image_box(s: &State, key: &MediaKey, w: f32, h: f32, radius: f32, t: &Theme) -> El {
    // Source size: the picture is stretched into the box, whose shape need not be its own.
    image_fill(s, el().size(w, h), key, (SurfaceFit::Fill, 0.0), radius, t)
}

/// Draws [`image_box`]'s picture in `e`, which the caller sizes, before or after.
fn image_fill(
    s: &State,
    e: El,
    key: &MediaKey,
    (fit, pt): (SurfaceFit, f32),
    radius: f32,
    t: &Theme,
) -> El {
    let b = s.plays_on_hover(e.radius(radius), key);
    match s.message_image(key, pt) {
        Some(img) => b.pixels_fit(img.pixels(), fit),
        None => b.fill(t.pane_bg_raised),
    }
}

/// How `p`'s picture fills its box.
pub(super) fn preview_fit(p: &ImagePreview) -> SurfaceFit {
    if p.draw_whole() {
        SurfaceFit::Fit
    } else {
        SurfaceFit::Fill
    }
}

/// The long side, in view points, of the box reserved for a `w` x `h` picture: what it is decoded
/// for. Not the laid out size, so a narrow pane or a resize never decodes it again.
pub(super) fn long_side(w: u32, h: u32) -> f32 {
    z(w.max(h) as f32)
}

/// Sizes `e` as the image `p`.
pub(super) fn fitted(e: El, p: &ImagePreview) -> El {
    sized(e, p.display_w as f32, p.display_h as f32)
}

/// Sizes `e` as a `w` x `h` picture or video, the largest it is drawn: in a narrow column the box
/// shrinks at its ratio. Layout does it, not `aspect_fit`: Rune rebuilds the whole view on every
/// new row of a scroll while any `aspect_fit` element is mounted. `e` must set no size of its own.
pub(super) fn sized(e: El, w: f32, h: f32) -> El {
    e.w_full()
        .max_w(z(w))
        .max_h(z(h))
        .aspect_ratio(w / h.max(1.0))
}

/// A preview image in the box core reserved for it.
pub(super) fn preview(
    s: &State,
    key: String,
    p: &ImagePreview,
    alt: Option<&str>,
    t: &Theme,
) -> El {
    let draw = (preview_fit(p), long_side(p.display_w, p.display_h));
    let picture = image_fill(s, el(), &p.key, draw, IMAGE_RADIUS, t);
    fitted(picture, p)
        .key(key)
        .data(ClickedPicture(CopyImage::for_preview(p)))
        .role("img")
        .label(slack_core::picture_name(alt, None))
        .mt(z(3.2))
        // Over the image, so the edge shows on a dark one too.
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(IMAGE_RADIUS)
                .border(1.0, t.preview_edge),
        )
}

/// A link: bold link colour, opens `url` in the browser. `lined` underlines it.
fn link(
    key: String,
    label: &str,
    url: String,
    (weight, size, lined): (f32, f32, bool),
    t: &Theme,
) -> El {
    roomy_line(
        row().key(key).role("button"),
        row().child(
            words(label, lined.then_some(t.link))
                .font(TextStyle::new(size, weight))
                .color(t.link)
                .wrap_anywhere()
                .shrink(),
        ),
        tall(),
        z(3.0),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.follow_link(&url, tx)),
    )
}

/// Plain words, underlined in `line` when given.
pub(super) fn words(label: &str, line: Option<Color>) -> El {
    match line {
        Some(c) => rich_text(
            label.to_string(),
            vec![Run::new(0, label.len()).underline(c)],
        ),
        None => text(label.to_string()),
    }
}

fn icon_tile(s: &State, key: Option<&MediaKey>, size: f32, t: &Theme) -> Option<El> {
    key.map(|k| image_box(s, k, size, size, z(2.4), t))
}

/// The service or author line: a small icon and a name, a link when it has one.
fn icon_label(s: &State, k: &str, l: &IconLabel, size: f32, owner: Owner, t: &Theme) -> El {
    let name = match &l.link {
        Some(url) => {
            let key = format!("{k}-link");
            let style = (700.0, BODY_FONT, s.underline_links.get());
            owner.link(link(key, &l.name, url.clone(), style, t), url)
        }
        None => text(l.name.clone())
            .font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
            .color(t.text_strong)
            .wrap_anywhere()
            .shrink(),
    };
    row()
        .key(k.to_string())
        .gap(z(6.4))
        .center_y()
        .children(icon_tile(s, l.icon.as_ref(), size, t))
        .child(name)
}

fn field(s: &State, f: &FieldRow, owner: Owner, t: &Theme) -> El {
    col()
        .w(0.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            text(f.title.clone())
                .font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
                .color(t.text_strong)
                .wrap_anywhere(),
        )
        .children(owner.spans(s, &f.spans, t))
}

/// Two short fields side by side, any other on a line of its own.
fn fields(s: &State, list: &[FieldRow], owner: Owner, t: &Theme) -> Vec<El> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < list.len() {
        let f = &list[i];
        let pair = f.short && list.get(i + 1).is_some_and(|n| n.short);
        let r = row().w_full().gap(z(9.6));
        out.push(if pair {
            r.child(field(s, f, owner, t))
                .child(field(s, &list[i + 1], owner, t))
        } else if f.short {
            r.child(field(s, f, owner, t))
                .child(el().w(0.0).grow(1.0).min_w(0.0))
        } else {
            r.child(field(s, f, owner, t))
        });
        i += if pair { 2 } else { 1 };
    }
    out
}

/// The text, clipped to five lines with "Show more" when core says it is long.
fn body_text(s: &State, m: &MessageRow, a: &AttachmentRow, owner: Owner, t: &Theme) -> Vec<El> {
    let lines = owner.spans(s, &a.text, t);
    if !a.text_long {
        return lines;
    }
    let open = s.shows_more(&m.ts, a.id);
    let key = format!("show-more-{}-{}", m.ts, a.id);
    let (ts, id, pane) = (m.ts.clone(), a.id, owner.pane);
    let toggle = roomy_line(
        row().key(key).role("button").expanded(open),
        row().child(
            text(if open { "Show less" } else { "Show more" })
                .font(TextStyle::new(SECONDARY_FONT, 600.0))
                .color(t.link),
        ),
        tall_below(),
        z(3.0),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.toggle_show_more(&ts, id, pane, tx)),
    );
    let shown: Vec<El> = if open {
        lines
    } else {
        lines.into_iter().map(|e| e.max_lines(CLIP_LINES)).collect()
    };
    shown.into_iter().chain([toggle]).collect()
}

fn footer(s: &State, a: &AttachmentRow, t: &Theme) -> Option<El> {
    if a.footer.is_none() && a.time_label.is_none() {
        return None;
    }
    let label = [a.footer.as_deref(), a.time_label.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" | ");
    Some(
        row()
            .gap(z(6.4))
            .center_y()
            .children(icon_tile(s, a.footer_icon.as_ref(), SMALL_ICON, t))
            .child(
                text(label)
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_secondary)
                    .wrap_anywhere(),
            ),
    )
}

/// The X at the card's top left: shown by the card's hover, sends `HideUnfurl`.
pub(super) fn hide_button(m: &MessageRow, id: i64, t: &Theme, pane: Pane) -> El {
    let ts = m.ts.clone();
    let fade_in = Motion::fade(Motion::SHORT, Duration::ZERO);
    clickable(
        row()
            .key(format!("hide-unfurl-{}-{id}", m.ts))
            .role("button")
            .label("Remove preview")
            .help("Remove preview")
            .pin(Some(z(3.2)), Some(z(3.2)), None, None)
            .size(HIDE_BUTTON, HIDE_BUTTON)
            .radius(z(4.8))
            .center()
            .fill(t.popup_bg)
            .border(TOOLBAR_RING, t.popup_ring)
            .group_opacity(0.0, 1.0)
            .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade_in)
            .child(icon(&icons::CLOSE_14, HIDE_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| {
            // The card goes with this button: the keys go to its message.
            if tx.focus_visible() && s.message_in(pane, &ts).is_some() {
                s.focus_message(pane, &ts, tx);
            }
            let channel = s.pane_channel(pane).unwrap_or_default().to_string();
            s.command(Command::HideUnfurl {
                channel,
                ts: ts.clone(),
                attachment_id: id,
            });
        }),
    )
}

/// "Posted in #general | Dec 3rd | View message".
fn forward_footer(m: &MessageRow, a: &AttachmentRow, owner: Owner, t: &Theme) -> El {
    let Some(f) = &a.forward else {
        return el();
    };
    let lead = if f.from_thread {
        "From a thread in"
    } else {
        "Posted in"
    };
    let place = [f.channel_label.as_str(), f.time_label.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    let key = format!("view-message-{}-{}", m.ts, a.id);
    let view = match (&f.channel_id, &f.ts, &f.link) {
        (Some(channel), Some(ts), _) => {
            let (channel, ts) = (channel.clone(), ts.clone());
            Some(roomy_line(
                row().key(key).role("button"),
                row().child(
                    text("View message")
                        .font(TextStyle::new(SECONDARY_FONT, 600.0))
                        .color(t.link),
                ),
                tall(),
                z(3.0),
                t.hover_pane,
                Some(move |s: &mut State| {
                    s.command(Command::JumpToMessage {
                        channel: channel.clone(),
                        ts: ts.clone(),
                        thread_ts: None,
                    })
                }),
            ))
        }
        (_, _, Some(url)) => {
            let style = (600.0, SECONDARY_FONT, false);
            let view = link(key, "View message", url.clone(), style, t);
            Some(owner.link(view, url))
        }
        _ => None,
    };
    let sep = if view.is_some() { " |" } else { "" };
    row()
        .gap(z(4.0))
        .center_y()
        .child(
            text(format!("{lead} {place}{sep}").trim_end().to_string())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                .wrap_anywhere(),
        )
        .children(view)
}

/// The author line of a forward card: avatar and name, then the time when there is one.
fn forward_who(
    s: &State,
    key: String,
    avatar: Option<&MediaKey>,
    author: &str,
    time: &str,
    t: &Theme,
) -> El {
    row()
        .key(key)
        .gap(z(6.4))
        .center_y()
        .child(super::avatar::tile(
            s,
            avatar,
            slack_core::initial(author),
            AVATAR_ICON,
            z(3.2),
            SECONDARY_FONT,
            (t.badge_text, t.badge_bg),
        ))
        .child(
            text(author.to_string())
                .font(TextStyle::new(BODY_FONT, 900.0).lh(BODY_LINE_H))
                .color(t.text_strong),
        )
        .children((!time.is_empty()).then(|| {
            text(time.to_string())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary)
        }))
}

fn forward_body(s: &State, m: &MessageRow, a: &AttachmentRow, owner: Owner, t: &Theme) -> Vec<El> {
    let Some(f) = &a.forward else {
        return Vec::new();
    };
    let who = forward_who(
        s,
        format!("forward-author-{}-{}", m.ts, a.id),
        f.avatar.as_ref(),
        &f.author,
        "",
        t,
    );
    let mut out = vec![who];
    if f.blocks.is_empty() {
        out.extend(owner.spans(s, &f.spans, t));
    } else {
        out.extend(super::blocks::blocks(
            s,
            &f.blocks,
            &super::blocks::attachment_scope(&m.ts, a.id),
            owner,
            Pictures::Card(m, a.id),
            t,
        ));
    }
    out.push(forward_footer(m, a, owner, t));
    out
}

/// The forward modal's preview of the message: the forward card's look (bar, author, text and a
/// "Posted in" line) without a posted message behind it.
pub(super) fn forward_preview(s: &State, m: &MessageRow, place: &str, t: &Theme) -> El {
    let body = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(LINE_GAP)
        .child(forward_who(
            s,
            "forward-preview-author".into(),
            m.avatar.as_ref(),
            &m.author,
            &m.time_label,
            t,
        ))
        .children(super::inline::quoted(s, &m.spans, t))
        .child(
            text(format!("Posted in {place} | {}", m.date_label))
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                .wrap_anywhere(),
        );
    row()
        .key("forward-preview")
        .w_full()
        .child(el().w(BAR_W).radius(BAR_RADIUS).fill(t.card_bar))
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(BODY_PAD_X)
                .child(body),
        )
}

fn attachment(s: &State, m: &MessageRow, a: &AttachmentRow, t: &Theme, owner: Owner) -> Vec<El> {
    let pane = owner.pane;
    let id = format!("{}-{}", m.ts, a.id);
    if let Some(p) = &a.picture {
        return vec![super::picture::picture(
            s,
            m,
            owner,
            &slack_core::attachment_picture_id(a.id),
            p,
            a.can_hide.then_some(a.id),
            t,
        )];
    }
    let mut out = Vec::new();
    if !a.pretext.is_empty() {
        out.push(col().mt(z(6.4)).children(owner.spans(s, &a.pretext, t)));
    }
    let mut body = col().grow(1.0).shrink().min_w(0.0).gap(LINE_GAP);
    if a.kind == AttachmentKind::Forward && a.forward.is_some() {
        body = body.children(forward_body(s, m, a, owner, t));
    } else {
        // The image's caret sits after the card's title.
        let fold = format!("{}|{}", m.ts, slack_core::card_image_id(a.id));
        let image_key = format!("card-{id}");
        if let Some(l) = &a.service {
            let key = format!("service-{id}");
            body = body.child(icon_label(s, &key, l, SMALL_ICON, owner, t));
        }
        if let Some(l) = &a.author {
            let key = format!("author-{id}");
            body = body.child(icon_label(s, &key, l, SMALL_ICON, owner, t));
        }
        if let Some((title, url)) = &a.title {
            let key = format!("title-{id}");
            let name = match url {
                Some(url) => {
                    let style = (700.0, BODY_FONT, s.underline_links.get());
                    owner.link(link(key, title, url.clone(), style, t), url)
                }
                None => text(title.clone())
                    .key(key)
                    .font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
                    .color(t.text_strong)
                    .wrap_anywhere(),
            };
            body = body.child(if a.image.is_some() {
                let name = name.shrink().min_w(0.0);
                super::picture::with_caret(s, pane, &fold, &image_key, (name, title), t)
            } else {
                name
            });
        }
        body = body.children(body_text(s, m, a, owner, t));
        body = body.children(fields(s, &a.fields, owner, t));
        body = body.children(super::blocks::blocks(
            s,
            &a.blocks,
            &super::blocks::attachment_scope(&m.ts, a.id),
            owner,
            Pictures::Card(m, a.id),
            t,
        ));
        if let Some(p) = &a.image {
            if a.title.is_none() {
                body = body.child(super::picture::untitled(
                    s, pane, &fold, &image_key, None, t,
                ));
            }
            if !s.is_folded(&fold, pane) {
                let viewer = slack_core::card_image_id(a.id);
                let viewer = slack_core::picture_key(&m.ts, &viewer);
                let frame = fitted(el(), &p.preview)
                    .key(format!("attachment-image-{id}"))
                    .mt(z(3.2));
                body = body.child(super::picture::image(s, m, pane, &viewer, p, frame, t));
            }
        }
        body = body.children(footer(s, a, t));
    }
    let bar = a.bar_color.map_or(t.card_bar, color_of);
    let mut card = row()
        .key(format!("attachment-{id}"))
        .w_full()
        .max_w(CARD_MAX_W)
        .mt(CARD_TOP)
        .mb(CARD_BOTTOM)
        .hover_group()
        .child(
            el().key(format!("bar-{id}"))
                .w(BAR_W)
                .radius(BAR_RADIUS)
                .fill(bar),
        )
        .child(
            row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(BODY_PAD_X)
                .gap(z(9.6))
                .items_start()
                .child(body)
                .children(a.thumb.as_ref().map(|p| {
                    let viewer = slack_core::card_thumb_id(a.id);
                    let viewer = slack_core::picture_key(&m.ts, &viewer);
                    let frame = el().key(format!("thumb-{id}"));
                    super::picture::thumb(s, m, pane, &viewer, p, frame, t)
                })),
        );
    if a.can_hide {
        card = card.child(hide_button(m, a.id, t, pane));
    }
    out.push(card);
    out
}
