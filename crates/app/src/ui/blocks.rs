//! Block Kit content of a message or attachment: header, section (text, fields, image at the
//! right), context, divider and image. Interactive blocks never reach here (core skips them).

use super::{
    Pane, State,
    attachments::{image_box, preview, spans},
    theme::*,
};
use rune::{El, TextStyle, col, el, row, text};
use slack_core::{BlockRow, ContextItem, MessageRow, Span};
use std::collections::HashMap;

const HEADER_FONT: f32 = z(14.4);
const ACCESSORY: f32 = z(64.0);
const CONTEXT_ICON: f32 = z(12.8);

/// `scope` keeps the keys of two block lists on one screen apart.
/// `message` is the message and pane of a top-level list, whose image blocks open in the viewer.
pub(super) fn blocks(
    s: &State,
    list: &[BlockRow],
    scope: &str,
    t: &Theme,
    message: Option<(&MessageRow, Pane)>,
) -> Vec<El> {
    // A picture is named by its URL (and how many of the same came before), not its place, so
    // its fold survives blocks coming and going around it.
    let mut seen: HashMap<String, usize> = HashMap::new();
    list.iter()
        .enumerate()
        .map(|(i, b)| {
            let key = format!("block-{scope}-{i}");
            let picture = message.zip(b.picture());
            let e = match picture {
                Some(((m, pane), p)) => {
                    let url = p.preview.key.0.clone();
                    let n = seen.entry(url.clone()).or_default();
                    let id = if *n == 0 {
                        format!("b{url}")
                    } else {
                        format!("b{url}#{n}")
                    };
                    *n += 1;
                    super::picture::picture(s, m, pane, &id, &p, None, t)
                }
                None => block(s, b, key, t),
            };
            e.max_w(super::attachments::CARD_MAX_W)
        })
        .collect()
}

/// Two columns: pairs of `cells` side by side.
fn grid(s: &State, cells: &[Vec<Span>], t: &Theme) -> Vec<El> {
    cells
        .chunks(2)
        .map(|pair| {
            let cell = |c: &Vec<Span>| {
                col()
                    .w(0.0)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .children(spans(s, c, t))
            };
            let r = row().w_full().gap(z(9.6)).child(cell(&pair[0]));
            match pair.get(1) {
                Some(c) => r.child(cell(c)),
                None => r.child(el().w(0.0).grow(1.0).min_w(0.0)),
            }
        })
        .collect()
}

fn block(s: &State, b: &BlockRow, key: String, t: &Theme) -> El {
    match b {
        BlockRow::Header(h) => col()
            .key(key)
            .mt(z(4.8))
            .children(spans(s, h, t).into_iter().map(|e| {
                e.font(TextStyle::new(HEADER_FONT, 700.0).lh(z(18.0)))
                    .color(t.text_strong)
            })),
        BlockRow::Divider => el().key(key).w_full().h(1.0).my(z(4.8)).fill(t.divider),
        BlockRow::Image {
            preview: p, title, ..
        } => col()
            .key(key.clone())
            .gap(z(3.2))
            .children(title.as_ref().map(|title| {
                text(title.clone())
                    .font(TextStyle::new(BODY_FONT, 700.0))
                    .color(t.text_strong)
                    .wrap_anywhere()
            }))
            .child(preview(s, format!("{key}-image"), p, t)),
        BlockRow::Context(items) => {
            let mut r = row().key(key).gap(z(6.4)).center_y().w_full().min_w(0.0);
            for item in items {
                r = match item {
                    ContextItem::Image { key: k, .. } => {
                        r.child(image_box(s, k, CONTEXT_ICON, CONTEXT_ICON, z(2.4), t))
                    }
                    ContextItem::Text(sp) => r.children(spans(s, sp, t).into_iter().map(|e| {
                        e.font(TextStyle::new(SECONDARY_FONT, 400.0))
                            .color(t.text_tertiary)
                            .shrink()
                    })),
                };
            }
            r
        }
        BlockRow::Section {
            spans: sp,
            fields,
            image,
        } => {
            let main = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(z(3.2))
                .children(spans(s, sp, t))
                .children(grid(s, fields, t));
            row()
                .key(key)
                .w_full()
                .gap(z(9.6))
                .items_start()
                .child(main)
                .children(
                    image
                        .as_ref()
                        .map(|k| image_box(s, k, ACCESSORY, ACCESSORY, z(4.8), t)),
                )
        }
    }
}
