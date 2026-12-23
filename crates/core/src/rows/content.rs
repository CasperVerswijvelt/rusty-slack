//! Rows of rich message content: link unfurls, bot attachments, forwarded cards and Block Kit
//! blocks. A control carries what to draw and send ([`Control`]). Every image goes
//! through Slack's image proxy unless its host is already allowed (D5).

use crate::interact::control::Control;
use crate::interact::uses::Controls;
use crate::media::MediaKey;
use crate::mrkdwn::{NameLookup, Span, parse_literal, parse_mrkdwn, parse_plain};
use crate::richtext::CONTROL_SCHEMES;
use crate::settings::Rgb;
use crate::view::{ImagePreview, PREVIEW_MAX};
use chrono::{Datelike, TimeZone};
use slack_store::{
    AttachmentRecord, BlockImageRecord, BlockRecord, BlockTextRecord, ContextElementRecord,
    ElementOptionRecord, ElementRecord, MessageRecord, PicksRecord,
};

/// The box of an image with no reported size, in the same design units as [`PREVIEW_MAX`]
/// (360 x 200 px at 100% zoom).
const UNSIZED: (u32, u32) = (PREVIEW_MAX, 160);
/// Design units per reported image px: the design is at 80% of Slack's 100% (reference shot,
/// `docs/reference/slack-ui.md` "Picture preview"), so an image shows at its reported size.
const UNITS_PER_PX: f64 = 0.8;
/// Longer than this many characters or lines, an attachment's text is [`AttachmentRow::text_long`].
const LONG_CHARS: usize = 700;
const LONG_LINES: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    /// A link preview Slack made.
    Unfurl,
    /// An attachment a bot or app posted.
    Bot,
    /// A forwarded message, or a pasted message link.
    Forward,
}

/// A small icon with a name: the service or author of an attachment.
#[derive(Debug, Clone, PartialEq)]
pub struct IconLabel {
    pub icon: Option<MediaKey>,
    pub name: String,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldRow {
    pub title: String,
    pub spans: Vec<Span>,
    /// Two fit side by side.
    pub short: bool,
}

/// A forwarded message as a card.
#[derive(Debug, Clone, PartialEq)]
pub struct ForwardCard {
    pub author: String,
    pub avatar: Option<MediaKey>,
    /// "#general"; empty when unknown.
    pub channel_label: String,
    /// "Dec 3, 2026"; empty when the message has no ts.
    pub time_label: String,
    pub spans: Vec<Span>,
    /// "From a thread in".
    pub from_thread: bool,
    /// The message's permalink.
    pub link: Option<String>,
    /// The source message's channel id, to jump to it when known.
    pub channel_id: Option<String>,
    /// The source message's ts.
    pub ts: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AttachmentRow {
    /// Slack's `id`, what hiding it sends; its 1-based position when Slack gave none.
    pub id: i64,
    pub kind: AttachmentKind,
    pub bar_color: Option<Rgb>,
    pub pretext: Vec<Span>,
    pub service: Option<IconLabel>,
    pub author: Option<IconLabel>,
    /// The title and the link it opens.
    pub title: Option<(String, Option<String>)>,
    pub text: Vec<Span>,
    /// The text is over 700 characters or 5 lines: the app clips it with "Show more".
    pub text_long: bool,
    pub fields: Vec<FieldRow>,
    pub image: Option<ImagePreview>,
    pub thumb: Option<MediaKey>,
    pub footer: Option<String>,
    pub footer_icon: Option<MediaKey>,
    /// The attachment's own `ts` as a date.
    pub time_label: Option<String>,
    /// Your own message's link preview: the X can remove it.
    pub can_hide: bool,
    pub forward: Option<ForwardCard>,
    /// Block Kit inside the attachment (v2 cards).
    pub blocks: Vec<BlockRow>,
    /// Set when the attachment is only a title and an image: Slack draws it with no card.
    pub picture: Option<Picture>,
}

/// A picture-only attachment or image block: an optional title (the link it opens) and an
/// image. The title carries the fold caret.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub preview: ImagePreview,
    /// The size Slack reported, in px: what the viewer's 100% is. `None` without one, and then
    /// the image does not open in the viewer.
    pub natural: Option<(u32, u32)>,
    /// As drawn, so a custom emoji is its image; [`Picture::title_text`] for labels.
    pub title: Option<Vec<Span>>,
    pub link: Option<String>,
    pub alt: Option<String>,
}

impl Picture {
    /// The title in one line, for labels and the viewer.
    pub fn title_text(&self) -> Option<String> {
        self.title.as_deref().map(crate::saved::plain_line)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ContextItem {
    Image { key: MediaKey, alt: Option<String> },
    Text(Vec<Span>),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ControlStyle {
    #[default]
    Default,
    Primary,
    Danger,
}

/// An entry of an overflow menu; disabled without a `link`.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlOption {
    pub label: String,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ControlKind {
    Button,
    Select,
    Overflow(Vec<ControlOption>),
    /// Drawn as a disabled button.
    Unsupported,
}

/// A button or menu of an app message.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlRow {
    /// A select's current choice, else its placeholder. For an overflow, which draws an icon,
    /// its accessibility label.
    pub label: String,
    pub kind: ControlKind,
    pub style: ControlStyle,
    /// The `https`, `http` or `mailto` URL a press opens.
    pub link: Option<String>,
    /// Set only on a button of an ephemeral message: a press goes to the app.
    pub press: Option<ControlPress>,
    /// The control in full, with its choice and state. The fields above are its older look.
    pub control: Box<Control>,
}

/// What [`crate::Command::PressEphemeral`] needs to press a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlPress {
    /// [`crate::EphemeralRow::id`].
    pub id: u64,
    /// [`crate::EphemeralRow::rev`].
    pub rev: u64,
    /// Its place among the controls of the message's attachments.
    pub button: usize,
    /// A press is on its way: the button waits.
    pub busy: bool,
}

impl ControlRow {
    /// Whether a press does something in the older look: it goes to the app, or opens a link or a menu that has
    /// one.
    pub fn enabled(&self) -> bool {
        self.link.is_some()
            || self.press.is_some_and(|p| !p.busy)
            || matches!(&self.kind, ControlKind::Overflow(o) if o.iter().any(|o| o.link.is_some()))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BlockRow {
    /// `image` is the small picture at the right, `accessory` a control there.
    Section {
        spans: Vec<Span>,
        fields: Vec<Vec<Span>>,
        image: Option<MediaKey>,
        accessory: Option<ControlRow>,
    },
    Actions(Vec<ControlRow>),
    Header(Vec<Span>),
    Context(Vec<ContextItem>),
    Divider,
    Image {
        preview: ImagePreview,
        natural: Option<(u32, u32)>,
        title: Option<Vec<Span>>,
        alt: Option<String>,
    },
}

impl BlockRow {
    /// An image block as a [`Picture`].
    pub fn picture(&self) -> Option<Picture> {
        match self {
            BlockRow::Image {
                preview,
                natural,
                title,
                alt,
            } => Some(Picture {
                preview: preview.clone(),
                natural: *natural,
                title: title.clone(),
                link: None,
                alt: alt.clone(),
            }),
            _ => None,
        }
    }
}

/// The media key of an image URL an author supplied (attachments, blocks, bookmarks). Only
/// `files.slack.com` (file content) and the image proxy are fetched direct, the first with the
/// `d` cookie; every other host goes through the proxy. Only http(s) URLs (and generated
/// `demo:` keys) count: a `local:` key would read a pending upload's preview. An `http` URL on
/// a Slack host is taken as `https` first.
pub(crate) fn media_key(url: &str) -> Option<MediaKey> {
    if url.starts_with("demo:") {
        return Some(MediaKey(url.to_string()));
    }
    let mut parsed = url::Url::parse(url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let upgraded;
    let url = if parsed.scheme() == "http" && slack_host(&host) {
        parsed.set_scheme("https").ok()?;
        upgraded = parsed.to_string();
        upgraded.as_str()
    } else {
        url
    };
    if matches!(host.as_str(), "files.slack.com" | "slack-imgs.com") {
        return Some(MediaKey(url.to_string()));
    }
    let mut out = String::from("https://slack-imgs.com/?c=1&o1=ro&url=");
    for b in url.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(MediaKey(out))
}

/// `slack.com`, `slack-edge.com`, `slack-files.com` or a subdomain of one.
fn slack_host(host: &str) -> bool {
    ["slack.com", "slack-edge.com", "slack-files.com"]
        .iter()
        .any(|d| host == *d || host.strip_suffix(d).is_some_and(|s| s.ends_with('.')))
}

/// The reported size when both sides are there.
fn sized(w: Option<u32>, h: Option<u32>) -> Option<(u32, u32)> {
    w.zip(h).filter(|(w, h)| *w > 0 && *h > 0)
}

/// The image at its reported size ([`UNITS_PER_PX`]), fit inside the preview square, never
/// upscaled; a fixed box without a size.
fn preview(url: &str, w: Option<u32>, h: Option<u32>) -> Option<ImagePreview> {
    let (display_w, display_h) = match sized(w, h) {
        Some((w, h)) => {
            let scale = (PREVIEW_MAX as f64 / w.max(h) as f64).min(UNITS_PER_PX);
            (
                ((w as f64 * scale).round() as u32).max(1),
                ((h as f64 * scale).round() as u32).max(1),
            )
        }
        _ => UNSIZED,
    };
    Some(ImagePreview {
        key: media_key(url)?,
        display_w,
        display_h,
    })
}

pub(crate) fn text_spans(t: &BlockTextRecord, names: &impl NameLookup) -> Vec<Span> {
    if t.mrkdwn {
        parse_mrkdwn(&t.text, names)
    } else {
        plain_spans(t, names)
    }
}

/// A `plain_text`, its `:name:` codes left alone when it says so.
fn plain_spans(t: &BlockTextRecord, names: &impl NameLookup) -> Vec<Span> {
    if t.emoji {
        parse_plain(&t.text, names)
    } else {
        parse_literal(&t.text)
    }
}

/// `text` as one string with its standard emoji; a custom one, which is an image, stays `:name:`.
pub(crate) fn label(text: &BlockTextRecord, names: &impl NameLookup) -> String {
    plain_spans(text, names)
        .into_iter()
        .map(|s| match s {
            Span::Text { text, .. } => text,
            Span::Emoji(e) => crate::notify::emoji_text(e),
            _ => String::new(),
        })
        .collect()
}

fn non_empty(s: &Option<String>) -> Option<&str> {
    s.as_deref().filter(|s| !s.trim().is_empty())
}

fn accessory(i: &BlockImageRecord) -> Option<MediaKey> {
    media_key(&i.url)
}

/// The URL a control opens, as parsed. Only web and mail links are live: any other scheme could
/// start something on this machine.
pub(crate) fn link_target(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    CONTROL_SCHEMES
        .contains(&parsed.scheme())
        .then(|| parsed.into())
}

fn control(e: &ElementRecord, names: &impl NameLookup, control: Box<Control>) -> ControlRow {
    let link = |url: &Option<String>| url.as_deref().and_then(link_target);
    let row = move |text: &BlockTextRecord, kind| ControlRow {
        label: label(text, names),
        kind,
        style: ControlStyle::Default,
        link: None,
        press: None,
        control: control.clone(),
    };
    // A control that is only shown, under its placeholder or its type.
    let shown = |placeholder: Option<&BlockTextRecord>, kind: &str| {
        let words = kind.replace('_', " ");
        let name = words[..1].to_uppercase() + &words[1..];
        row(
            placeholder.unwrap_or(&name.into()),
            ControlKind::Unsupported,
        )
    };
    match e {
        // Legacy actions are drawn as disabled buttons.
        ElementRecord::Button(b) if b.info.legacy.is_some() => {
            row(&b.text, ControlKind::Unsupported)
        }
        ElementRecord::Button(b) => ControlRow {
            style: match b.style.as_deref() {
                Some("primary") => ControlStyle::Primary,
                Some("danger") => ControlStyle::Danger,
                _ => ControlStyle::Default,
            },
            link: link(&b.url),
            ..row(&b.text, ControlKind::Button)
        },
        ElementRecord::Select(s) => match (s.wire_type(), &s.initial) {
            ("static_select", PicksRecord::Options(initial)) => row(
                initial
                    .first()
                    .map(|o| &o.text)
                    .or(s.placeholder.as_ref())
                    .unwrap_or(&"Choose an option".into()),
                ControlKind::Select,
            ),
            (kind, _) => shown(s.placeholder.as_ref(), kind),
        },
        ElementRecord::Picker(p) => shown(p.placeholder.as_ref(), p.kind.wire_type()),
        ElementRecord::Choices(c) => shown(None, c.wire_type()),
        ElementRecord::Overflow(o) => {
            let item = |o: &ElementOptionRecord| ControlOption {
                label: label(&o.text, names),
                link: link(&o.url),
            };
            row(
                &"More actions".into(),
                ControlKind::Overflow(o.options.iter().map(item).collect()),
            )
        }
        ElementRecord::Unsupported { label: text } => row(text, ControlKind::Unsupported),
    }
}

/// The rows of a message's `blocks`, or of those of its attachment `attachment`.
pub(crate) fn block_rows(
    blocks: &[BlockRecord],
    names: &impl NameLookup,
    controls: &Controls,
    attachment: Option<i64>,
) -> Vec<BlockRow> {
    let control = |(i, e): (usize, &ElementRecord)| {
        control(
            e,
            names,
            Box::new(controls.control(attachment, i, e, names)),
        )
    };
    blocks
        .iter()
        .filter_map(|b| match b {
            BlockRecord::Section {
                text,
                fields,
                accessory_image,
                accessory: element,
            } => {
                let spans = text.as_ref().map(|t| text_spans(t, names));
                let fields: Vec<Vec<Span>> = fields.iter().map(|f| text_spans(f, names)).collect();
                let image = accessory_image.as_ref().and_then(accessory);
                if spans.is_none() && fields.is_empty() && image.is_none() && element.is_none() {
                    return None;
                }
                Some(BlockRow::Section {
                    spans: spans.unwrap_or_default(),
                    fields,
                    image,
                    accessory: element.as_ref().map(|e| control((0, e))),
                })
            }
            BlockRecord::Actions { elements, .. } => Some(BlockRow::Actions(
                elements.iter().enumerate().map(control).collect(),
            )),
            BlockRecord::Header { text } => Some(BlockRow::Header(plain_spans(text, names))),
            BlockRecord::Context { elements } => {
                let items: Vec<ContextItem> = elements
                    .iter()
                    .filter_map(|e| match e {
                        ContextElementRecord::Image { url, alt } => Some(ContextItem::Image {
                            key: media_key(url)?,
                            alt: alt.clone(),
                        }),
                        ContextElementRecord::Text(t) => {
                            Some(ContextItem::Text(text_spans(t, names)))
                        }
                    })
                    .collect();
                (!items.is_empty()).then_some(BlockRow::Context(items))
            }
            BlockRecord::Divider => Some(BlockRow::Divider),
            BlockRecord::Image {
                url,
                alt,
                title,
                width,
                height,
            } => Some(BlockRow::Image {
                preview: preview(url, *width, *height)?,
                natural: sized(*width, *height),
                title: title.as_ref().map(|t| plain_spans(t, names)),
                alt: alt.clone(),
            }),
            BlockRecord::Other => None,
        })
        .collect()
}

fn color(c: &str) -> Option<Rgb> {
    match c {
        "good" => Some(Rgb(0x2e, 0xb6, 0x7d)),
        "warning" => Some(Rgb(0xec, 0xb2, 0x2e)),
        "danger" => Some(Rgb(0xe0, 0x1e, 0x5a)),
        hex => Rgb::from_hex(hex),
    }
}

fn date_label(ts: &str, tz: chrono_tz::Tz) -> Option<String> {
    let secs: i64 = ts.split('.').next()?.parse().ok()?;
    let t = tz.timestamp_opt(secs, 0).single()?;
    Some(crate::search_state::day_label(
        &t,
        Some(chrono::Utc::now().year()),
    ))
}

/// The text of a forwarded message: its section and header blocks when there are any, each
/// read as its own kind of text and on its own line, else the attachment's plain `text`.
fn forward_spans(a: &AttachmentRecord, names: &impl NameLookup) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for b in &a.message_blocks {
        let spans = match b {
            BlockRecord::Section { text: Some(t), .. } => text_spans(t, names),
            BlockRecord::Header { text } => bold(plain_spans(text, names)),
            _ => continue,
        };
        if !out.is_empty() {
            out.extend(parse_literal("\n"));
        }
        out.extend(spans);
    }
    if out.is_empty() {
        return a
            .text
            .as_deref()
            .map(|t| parse_mrkdwn(t, names))
            .unwrap_or_default();
    }
    out
}

fn bold(mut spans: Vec<Span>) -> Vec<Span> {
    for s in &mut spans {
        if let Span::Text { style, .. } = s {
            style.bold = true;
        }
    }
    spans
}

fn forward_card(a: &AttachmentRecord, names: &impl NameLookup, tz: chrono_tz::Tz) -> ForwardCard {
    let author = non_empty(&a.author_name)
        .map(str::to_string)
        .or_else(|| a.author_id.as_deref().and_then(|id| names.user(id)))
        .unwrap_or_default();
    ForwardCard {
        // The profile photo is Slack's own field; the attachment's icon is the author's.
        avatar: a
            .author_id
            .as_deref()
            .and_then(|id| names.avatar(id))
            .map(MediaKey)
            .or_else(|| a.author_icon.as_deref().and_then(media_key)),
        author,
        channel_label: non_empty(&a.channel_name)
            .map(|c| format!("#{c}"))
            .unwrap_or_default(),
        time_label: a
            .ts
            .as_deref()
            .and_then(|t| date_label(t, tz))
            .unwrap_or_default(),
        spans: forward_spans(a, names),
        from_thread: a.is_reply_unfurl,
        link: a.from_url.clone().or_else(|| a.original_url.clone()),
        channel_id: a.channel_id.clone(),
        ts: a.ts.clone(),
    }
}

fn is_long(text: &str) -> bool {
    text.chars().count() > LONG_CHARS || text.lines().count() > LONG_LINES
}

fn attachment_row(
    a: &AttachmentRecord,
    index: usize,
    own: bool,
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
    controls: &Controls,
) -> Option<AttachmentRow> {
    let id = a.id.unwrap_or(index as i64 + 1);
    let kind = if a.is_share || a.is_msg_unfurl {
        AttachmentKind::Forward
    } else if a.from_url.is_some() {
        AttachmentKind::Unfurl
    } else {
        AttachmentKind::Bot
    };
    let labelled = |name: &Option<String>, icon: &Option<String>, link: &Option<String>| {
        let name = non_empty(name)?;
        Some(IconLabel {
            icon: icon.as_deref().and_then(media_key),
            name: name.to_string(),
            link: link.clone(),
        })
    };
    let row = AttachmentRow {
        id,
        kind,
        bar_color: a.color.as_deref().and_then(color),
        pretext: non_empty(&a.pretext)
            .map(|t| parse_mrkdwn(t, names))
            .unwrap_or_default(),
        service: labelled(&a.service_name, &a.service_icon, &None),
        author: (kind != AttachmentKind::Forward)
            .then(|| labelled(&a.author_name, &a.author_icon, &a.author_link))
            .flatten(),
        title: non_empty(&a.title).map(|t| (t.to_string(), a.title_link.clone())),
        text: non_empty(&a.text)
            .filter(|_| kind != AttachmentKind::Forward)
            .map(|t| parse_mrkdwn(t, names))
            .unwrap_or_default(),
        text_long: non_empty(&a.text).is_some_and(is_long) && kind != AttachmentKind::Forward,
        fields: a
            .fields
            .iter()
            .filter_map(|f| {
                let value = non_empty(&f.value)?;
                Some(FieldRow {
                    title: f.title.clone().unwrap_or_default(),
                    spans: parse_mrkdwn(value, names),
                    short: f.short,
                })
            })
            .collect(),
        image: a
            .image_url
            .as_deref()
            .and_then(|u| preview(u, a.image_width, a.image_height)),
        thumb: a.thumb_url.as_deref().and_then(media_key),
        footer: non_empty(&a.footer).map(str::to_string),
        footer_icon: a.footer_icon.as_deref().and_then(media_key),
        time_label: (kind != AttachmentKind::Forward)
            .then(|| a.ts.as_deref().and_then(|t| date_label(t, tz)))
            .flatten(),
        // Hiding goes by Slack's attachment id: without one the X would do nothing.
        can_hide: own && a.id.is_some() && a.from_url.is_some() && !a.is_share,
        forward: (kind == AttachmentKind::Forward).then(|| forward_card(a, names, tz)),
        blocks: block_rows(&a.blocks, names, controls, Some(id)),
        picture: None,
    };
    let picture = picture_of(&row, a);
    let row = AttachmentRow { picture, ..row };
    (has_content(&row) || !row.blocks.is_empty()).then_some(row)
}

/// Whether the attachment shows anything besides controls and dividers.
fn has_content(row: &AttachmentRow) -> bool {
    !row.pretext.is_empty()
        || row.service.is_some()
        || row.author.is_some()
        || row.title.is_some()
        || !row.text.is_empty()
        || !row.fields.is_empty()
        || row.image.is_some()
        || row.thumb.is_some()
        || row.footer.is_some()
        || row.forward.is_some()
        || row.blocks.iter().any(|b| {
            let image = matches!(
                b,
                BlockRow::Image { .. }
                    | BlockRow::Context(_)
                    | BlockRow::Section { image: Some(_), .. }
            );
            image || has_text(b)
        })
}

/// Whether a block says something in words, so it stands in for the message's text.
fn has_text(b: &BlockRow) -> bool {
    match b {
        BlockRow::Section { spans, fields, .. } => !spans.is_empty() || !fields.is_empty(),
        BlockRow::Header(_) => true,
        BlockRow::Context(items) => items.iter().any(|i| matches!(i, ContextItem::Text(_))),
        BlockRow::Image { title, .. } => title.is_some(),
        BlockRow::Actions(_) | BlockRow::Divider => false,
    }
}

/// The picture of an attachment that is only a title and an image (`image_url`, or `blocks`
/// holding one image block): no text, fields, author, service, colour, pretext, thumbnail,
/// footer or time. Anything more keeps its card. One you can hide stays a picture: the row's
/// `can_hide` puts the X on it.
fn picture_of(row: &AttachmentRow, a: &AttachmentRecord) -> Option<Picture> {
    let plain = row.kind != AttachmentKind::Forward
        && row.forward.is_none()
        && row.bar_color.is_none()
        && row.pretext.is_empty()
        && row.service.is_none()
        && row.author.is_none()
        && row.text.is_empty()
        && row.fields.is_empty()
        && row.thumb.is_none()
        && row.footer.is_none()
        && row.time_label.is_none();
    if !plain {
        return None;
    }
    let (title, link) = row.title.clone().unzip();
    let link = link.flatten();
    // An attachment's title is plain: one run.
    let title = title.map(|text| {
        vec![Span::Text {
            text,
            style: Default::default(),
        }]
    });
    match (&row.image, row.blocks.as_slice()) {
        (Some(preview), []) => Some(Picture {
            preview: preview.clone(),
            natural: sized(a.image_width, a.image_height),
            title,
            link,
            alt: None,
        }),
        (None, [block @ BlockRow::Image { .. }]) => {
            let mut p = block.picture()?;
            if title.is_some() {
                p.title = title;
                p.link = link;
            }
            Some(p)
        }
        _ => None,
    }
}

pub(crate) fn attachment_rows(
    m: &MessageRecord,
    own: bool,
    names: &impl NameLookup,
    tz: chrono_tz::Tz,
    controls: &Controls,
) -> Vec<AttachmentRow> {
    m.attachments
        .iter()
        .enumerate()
        .filter_map(|(i, a)| attachment_row(a, i, own, names, tz, controls))
        .collect()
}

/// What a message with attachments or blocks shows as its text: the message's own text,
/// except that blocks with text replace it (it is only their notification text). A message with
/// nothing else to show but controls falls back to its attachments' `fallback` text.
pub(crate) fn body_spans(
    m: &MessageRecord,
    blocks: &[BlockRow],
    attachments: &[AttachmentRow],
    names: &impl NameLookup,
) -> Vec<Span> {
    if blocks.iter().any(has_text) {
        return Vec::new();
    }
    if m.text.trim().is_empty() && !attachments.iter().any(has_content) && m.files.is_empty() {
        let fallback: Vec<&str> = m
            .attachments
            .iter()
            .filter_map(|a| non_empty(&a.fallback))
            .collect();
        if !fallback.is_empty() {
            return parse_plain(&fallback.join("\n"), names);
        }
    }
    parse_mrkdwn(&m.text, names)
}
