//! A picture-only attachment or image block, drawn like Slack: no card, the title in muted
//! text with a caret that folds the picture away, then the image. Core decides what is picture-only
//! and the size (`slack_core::Picture`); sizes in `slack-ui.md` "Picture preview". The image opens in
//! the viewer; folded, it leaves the tree, so a GIF stops animating.

use super::{
    Pane, State,
    attachments::IMAGE_RADIUS,
    blocks::Owner,
    clickable::{clickable, roomy},
    icons,
    inline::linked_title,
    motion::Motion,
    theme::*,
};
use rune::{Color, El, IntoPressHandler, TextStyle, Tx, col, el, icon, row};
use slack_core::{CopyImage, ImageViewer, MessageRow, Picture, SendState, Span, picture_name};

const CARET_BOX: f32 = z(16.0);
/// Grows the caret's press area to 24 px.
const CARET_GROW: f32 = (24.0 - CARET_BOX) / 2.0;
/// The triangle is 5.0 x 2.9 units (`slack-ui.md`, "Picture preview"): its path fills 2/3 of this.
const CARET_GLYPH: f32 = z(7.0);
/// Puts the triangle's left edge 10.5 units after the title's end.
const TITLE_GAP: f32 = z(5.0);
/// Space above the title row and below the image.
const TOP: f32 = z(3.2);
const BOTTOM: f32 = z(4.0);

/// The title and its caret, which fold the image. Public to the other pictures of the app (uploaded
/// image files draw the same line with the file's name).
pub(super) fn title_row(
    s: &State,
    owner: Owner,
    fold: &str,
    key: &str,
    (title, plain): (&[Span], &str),
    link_url: Option<&str>,
    t: &Theme,
) -> El {
    // Not selectable: a press on a linked title opens it.
    let title_spans = match link_url {
        Some(_) => linked_title(s, title, t.text_tertiary, t)
            .into_iter()
            .map(|e| owner.text(e))
            .collect(),
        None => owner.spans(s, title, t),
    };
    let label_text = col()
        .shrink()
        .min_w(0.0)
        .children(title_spans.into_iter().map(|e| {
            e.font(TextStyle::new(BODY_FONT, 400.0).lh(BODY_LINE_H))
                .color(t.text_tertiary)
                .selectable(false)
        }));
    let name = match link_url {
        Some(url) => {
            let to = url.to_string();
            let button = clickable(
                row()
                    .key(format!("title-{key}"))
                    .role("button")
                    .radius(z(3.0))
                    // A long title wraps and leaves the caret its room.
                    .shrink()
                    .min_w(0.0)
                    .child(label_text),
                t.hover_pane,
                Some(move |s: &mut State, tx: &mut Tx| s.follow_link(&to, tx)),
            );
            owner.link(button, url)
        }
        None => label_text.key(format!("title-{key}")),
    };
    with_caret(s, owner.pane, fold, key, (name, plain), t)
}

/// The title of a picture without one.
const UNTITLED: &str = "Image";

/// The title line of a picture without a title: a muted "Image" and the caret, which `alt` names.
pub(super) fn untitled(
    s: &State,
    pane: Pane,
    fold: &str,
    key: &str,
    alt: Option<&str>,
    t: &Theme,
) -> El {
    let name = [Span::Text {
        text: UNTITLED.into(),
        style: Default::default(),
    }];
    let plain = alt.unwrap_or(UNTITLED);
    title_row(s, Owner::unmenued(pane), fold, key, (&name, plain), None, t)
}

/// `name` (`plain` in words) with the caret that folds the picture `fold` under it.
pub(super) fn with_caret(
    s: &State,
    pane: Pane,
    fold: &str,
    key: &str,
    (name, plain): (El, &str),
    t: &Theme,
) -> El {
    let folded = s.is_folded(fold, pane);
    let label = format!("{} {plain}", if folded { "Expand" } else { "Collapse" });
    let fold = fold.to_string();
    let target = row()
        .key(format!("fold-{key}"))
        .role("button")
        .label(label.clone())
        .help(label)
        .expanded(!folded)
        .radius(z(3.0));
    let caret = roomy(
        target,
        row()
            .size(CARET_BOX, CARET_BOX)
            .radius(z(3.0))
            .center()
            .child(
                icon(&icons::CARET_DOWN, CARET_GLYPH)
                    .color(t.text_tertiary)
                    .rotate(if folded {
                        -std::f32::consts::FRAC_PI_2
                    } else {
                        0.0
                    })
                    .rotate_motion(Motion::size(Motion::SHORT)),
            ),
        (CARET_GROW, CARET_GROW),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.toggle_fold(&fold, pane, tx)),
    );
    row()
        .key(format!("picture-title-{key}"))
        .gap(TITLE_GAP)
        .center_y()
        .child(name)
        .child(caret)
}

/// The title line above a message's uploaded image files (`fold`: the message's ts and
/// `slack_core::FILES_FOLD_ID`; several files are titled "N images"). It sits at the message's
/// text, like a picture's.
pub(super) fn file_title(
    s: &State,
    pane: Pane,
    fold: &str,
    // The line's words, and its name where it is said.
    (title, said): (&str, &str),
    t: &Theme,
) -> El {
    let drawn = [Span::Text {
        text: title.to_string(),
        style: Default::default(),
    }];
    let mut c = col().mt(TOP);
    if s.is_folded(fold, pane) {
        c = c.mb(BOTTOM);
    }
    c.child(title_row(
        s,
        Owner::unmenued(pane),
        fold,
        &format!("file-{}", fold.replace('|', "-")),
        (&drawn, said),
        None,
        t,
    ))
}

/// The picture `id` of message `m` (`a<attachment id>`, or `b<url>` for an image block). `hide`
/// is the id of the attachment the sender can remove: its X shows on the picture while hovered.
pub(super) fn picture(
    s: &State,
    m: &MessageRow,
    owner: Owner,
    id: &str,
    p: &Picture,
    hide: Option<i64>,
    t: &Theme,
) -> El {
    let pane = owner.pane;
    let key = slack_core::picture_key(&m.ts, id);
    let fold = format!("{}|{id}", m.ts);
    let mut c = col().key(format!("picture-{key}")).mt(TOP).mb(BOTTOM);
    c = c.child(match p.title.as_deref().zip(p.title_text()) {
        Some((title, plain)) => {
            let link = p.link.as_deref();
            title_row(s, owner, &fold, &key, (title, &plain), link, t)
        }
        None => untitled(s, pane, &fold, &key, p.alt.as_deref(), t),
    });
    if s.is_folded(&fold, pane) {
        return c;
    }
    let frame = super::attachments::fitted(el(), &p.preview)
        .key(format!("preview-{key}"))
        .mt(z(4.0));
    let hide = hide.map(|id| super::attachments::hide_button(m, id, t, pane));
    c.child(image(s, m, pane, &key, p, frame, t).children(hide))
}

/// The picture `p`, keyed `key` in the viewer, filling `frame` (keyed and sized by the caller).
/// It opens in the viewer when there is one; else it is an image with its name.
pub(super) fn image(
    s: &State,
    m: &MessageRow,
    pane: Pane,
    key: &str,
    p: &Picture,
    frame: El,
    t: &Theme,
) -> El {
    image_inset(s, m, pane, key, p, frame, [0.0, 0.0], t)
}

/// The least a pressable picture is, across and down, in points.
const TARGET_MIN: f32 = 24.0;

/// A thumbnail at its drawn size. A flat or narrow one (a logo) is centred in a box of
/// [`TARGET_MIN`], which takes the press and which the row makes room for.
pub(super) fn thumb(
    s: &State,
    m: &MessageRow,
    pane: Pane,
    key: &str,
    p: &Picture,
    frame: El,
    t: &Theme,
) -> El {
    let drawn = [z(p.preview.display_w as f32), z(p.preview.display_h as f32)];
    let [w, h] = drawn.map(|side| side.max(TARGET_MIN));
    let inset = [(w - drawn[0]) / 2.0, (h - drawn[1]) / 2.0];
    image_inset(s, m, pane, key, p, frame.size(w, h), inset, t)
}

/// [`image`] drawn `inset` from the left and right, and top and bottom, of its pressable frame.
#[allow(clippy::too_many_arguments)]
fn image_inset(
    s: &State,
    m: &MessageRow,
    pane: Pane,
    key: &str,
    p: &Picture,
    frame: El,
    [x, y]: [f32; 2],
    t: &Theme,
) -> El {
    // A thread whose rows are still loading has no channel of its own: the open one is it.
    let channel = s.pane_channel(pane).or(s.conv(pane).selected.as_deref());
    let sent = m.send_state == SendState::Sent;
    let viewer = ImageViewer::for_picture(channel, &m.ts, &m.author, sent, key, p)
        .map(|v| v.from_message(m));
    let name = picture_name(p.alt.as_deref(), p.title_text().as_deref());
    let b = el()
        .key(format!("preview-open-{key}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(IMAGE_RADIUS);
    // Its own element: while the viewer shows this image it leaves the tree, so the viewer's
    // image flies out of its place (and back into it on close).
    let picture = el()
        .key(format!("preview-image-{key}"))
        .matched(super::viewer::matched_id(pane, key))
        .matched_motion(Motion::viewer_flight())
        .pin(Some(x), Some(y), Some(x), Some(y))
        .radius(IMAGE_RADIUS);
    let pt = super::attachments::long_side(p.preview.display_w, p.preview.display_h);
    let picture = match s.message_image(&p.preview.key, pt) {
        Some(img) => picture.pixels_fit(img.pixels(), super::attachments::preview_fit(&p.preview)),
        None => picture.fill(t.pane_bg_raised),
    };
    let b = if s.viewer_shows(pane, key) {
        b
    } else {
        b.child(picture)
    };
    let b = b.child(
        el().pin(Some(x), Some(y), Some(x), Some(y))
            .radius(IMAGE_RADIUS)
            .border(1.0, t.preview_edge),
    );
    let open = viewer.map(|v| move |s: &mut State, tx: &mut Tx| s.open_viewer(v.clone(), pane, tx));
    let b = match open {
        Some(open) => openable(b, format!("Open {name}"), Some(open)).press_on_return(),
        None => b.role("img").label(name),
    };
    s.plays_on_hover(frame, &p.preview.key)
        .data(super::right_click::ClickedPicture(CopyImage::for_preview(
            &p.preview,
        )))
        .hover_group()
        .child(b)
}

/// The image box as a button that opens the viewer. With no viewer to open (no size reported,
/// not sent yet) it is just the image: a disabled button would dim it.
pub(super) fn openable<M>(b: El, label: String, open: Option<impl IntoPressHandler<M>>) -> El {
    match open {
        Some(open) => clickable(
            b.role("button").label(label),
            Color::TRANSPARENT,
            Some(open),
        ),
        None => b,
    }
}
