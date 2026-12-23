//! Block Kit content of a message or attachment: header, section (text, fields, image at the
//! right), context, divider and image, and the controls of an app message. A link button, an
//! overflow with a link option and a button of an app's ephemeral message are live; every other
//! control draws disabled with a tooltip and sends nothing.

use super::{
    Pane, State,
    attachments::{image_box, preview, spans},
    clickable::{DISABLED, clickable},
    icons,
    menu::{Anchor, Item, Menu},
    modal::SMALL,
    theme::*,
    tooltip::tip,
};
use rune::{Color, El, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::Placement;
use slack_core::{
    BlockRow, Command, ContextItem, ControlKind, ControlPress, ControlRow, ControlStyle,
    MessageRow, Picture, Span,
};
use std::collections::HashMap;

/// The tooltip of a control that does nothing yet.
const NOT_YET: &str = "Not supported yet. Open in Slack to use it.";

const HEADER_FONT: f32 = z(14.4);
const ACCESSORY: f32 = z(64.0);
const CONTEXT_ICON: f32 = z(12.8);

/// The message a block list belongs to: its pane and ts. They are in the control keys, so the
/// copy of a message in the channel and in the thread pane do not share one, and an open menu
/// closes with its message.
#[derive(Clone, Copy)]
pub(super) struct Owner<'a> {
    pub pane: Pane,
    pub ts: &'a str,
}

/// The key of the overflow menu of an app message.
pub(super) const BLOCK_MENU: &str = "block-menu";

/// The scope of a message's own blocks.
pub(super) fn message_scope(ts: &str) -> String {
    format!("m-{ts}")
}

/// The scope of the blocks of attachment `id` of message `ts`.
pub(super) fn attachment_scope(ts: &str, id: impl std::fmt::Display) -> String {
    format!("a-{ts}-{id}")
}

fn block_key(pane: Pane, scope: &str, i: usize) -> String {
    format!("block-{}{scope}-{i}", pane.prefix())
}

fn control_key(block: &str, j: usize) -> String {
    format!("{block}-control-{j}")
}

fn accessory_key(block: &str) -> String {
    format!("{block}-accessory")
}

/// `scope` keeps the keys of two block lists on one screen apart.
/// `message` is the message of a top-level list, whose image blocks open in the viewer.
pub(super) fn blocks(
    s: &State,
    list: &[BlockRow],
    scope: &str,
    owner: Owner,
    message: Option<&MessageRow>,
    t: &Theme,
) -> Vec<El> {
    // A picture is named by its URL (and how many of the same came before), not its place, so
    // its fold survives blocks coming and going around it.
    let mut seen: HashMap<String, usize> = HashMap::new();
    list.iter()
        .enumerate()
        .map(|(i, b)| {
            let key = block_key(owner.pane, scope, i);
            let e = match b.picture() {
                Some(p) => {
                    let url = p.preview.key.0.clone();
                    let n = seen.entry(url.clone()).or_default();
                    let id = if *n == 0 {
                        format!("b{url}")
                    } else {
                        format!("b{url}#{n}")
                    };
                    *n += 1;
                    match message {
                        Some(m) => super::picture::picture(s, m, owner.pane, &id, &p, None, t),
                        None => {
                            let fold = format!("{}|{scope}-{id}", owner.ts);
                            card_image(s, &p, key, &fold, owner.pane, t)
                        }
                    }
                }
                None => block(s, b, key, owner, t),
            };
            e.max_w(super::attachments::CARD_MAX_W)
        })
        .collect()
}

/// Whether message `m` of `pane` still draws the overflow control keyed `key`, as the open
/// menu's anchor.
pub(super) fn has_overflow(m: &MessageRow, pane: Pane, key: &str) -> bool {
    let has = |l: &[BlockRow], scope: String| {
        l.iter().enumerate().any(|(i, b)| {
            let block = block_key(pane, &scope, i);
            match b {
                BlockRow::Actions(c) => c
                    .iter()
                    .enumerate()
                    .any(|(j, c)| is_overflow(c) && control_key(&block, j) == key),
                BlockRow::Section {
                    accessory: Some(c), ..
                } => is_overflow(c) && accessory_key(&block) == key,
                _ => false,
            }
        })
    };
    has(&m.blocks, message_scope(&m.ts))
        || m.attachments
            .iter()
            .any(|a| has(&a.blocks, attachment_scope(&m.ts, a.id)))
}

fn is_overflow(c: &ControlRow) -> bool {
    matches!(c.kind, ControlKind::Overflow(_))
}

/// One button, select or overflow. A link opens through the opener, a press goes to the app; the
/// rest are dimmed, with the tooltip and no press. A button that waits for its app is dimmed too.
fn control(c: &ControlRow, key: String, owner: Owner, t: &Theme) -> El {
    let live = c.enabled();
    let (fill, color, hover) = match c.style {
        ControlStyle::Default => (t.pane_bg, t.text_strong, t.hover_pane),
        ControlStyle::Primary => (t.primary_bg, Color::WHITE, t.hover_send),
        ControlStyle::Danger => (t.danger, Color::WHITE, t.hover_send),
    };
    let base = row().key(key.clone()).role("button").radius(SMALL.radius);
    let b = match &c.kind {
        ControlKind::Overflow(_) => base
            .label(c.label.clone())
            .size(SMALL.h, SMALL.h)
            .fill(t.pane_bg)
            .border(CONTROL_BORDER, t.composer_border)
            .center()
            .child(icon(&icons::MORE, CONTROL_MORE_GLYPH).color(t.text_secondary)),
        ControlKind::Select => base
            .min_h(SMALL.h)
            .px(SMALL.pad_x)
            .py(CONTROL_PAD_Y)
            .fill(t.pane_bg)
            .border(CONTROL_BORDER, t.composer_border)
            .center_y()
            .gap(CONTROL_GAP)
            .shrink()
            .child(
                text(c.label.clone())
                    .font(TextStyle::new(SMALL.font, 400.0))
                    .color(t.text_strong)
                    .wrap_anywhere()
                    .min_w(0.0)
                    .shrink(),
            )
            .child(icon(&icons::CHEVRON_DOWN, CONTROL_CHEVRON).color(t.text_secondary)),
        ControlKind::Button | ControlKind::Unsupported => {
            let b = base
                .min_h(SMALL.h)
                .min_w(SMALL.min_w)
                .px(SMALL.pad_x)
                .py(CONTROL_PAD_Y)
                .fill(fill)
                .center()
                .shrink()
                .child(
                    text(c.label.clone())
                        .font(TextStyle::new(SMALL.font, 700.0).lh(SMALL.font * 1.3))
                        .color(color)
                        .wrap_anywhere()
                        .min_w(0.0)
                        .shrink(),
                );
            if c.style == ControlStyle::Default {
                b.border(CONTROL_BORDER, t.composer_border)
            } else {
                b
            }
        }
    };
    if !live {
        let b = clickable(b, hover, DISABLED).opacity(CONTROL_DISABLED_OPACITY);
        return match c.press {
            Some(_) => b,
            None => tip(b, NOT_YET, ""),
        };
    }
    if let Some(ControlPress {
        id, rev, button, ..
    }) = c.press
    {
        return clickable(
            b,
            hover,
            Some(move |s: &mut State| s.command(Command::PressEphemeral { id, rev, button })),
        )
        .press_on_return();
    }
    if let Some(link) = c.link.clone() {
        return clickable(
            b,
            hover,
            Some(move |_: &mut State, tx: &mut Tx| {
                let _ = tx.open_url(&link);
            }),
        );
    }
    let ControlKind::Overflow(options) = &c.kind else {
        return b;
    };
    let options = options.clone();
    let (pane, ts) = (owner.pane, owner.ts.to_string());
    clickable(
        b,
        hover,
        Some(move |s: &mut State, _: &mut Tx| {
            let items = options
                .iter()
                .enumerate()
                .map(|(i, o)| {
                    let item = Item::new(format!("{key}-option-{i}"), o.label.clone());
                    match o.link.clone() {
                        Some(url) => item.on(move |_, tx| {
                            let _ = tx.open_url(&url);
                        }),
                        None => item.tip(NOT_YET),
                    }
                })
                .collect();
            let anchor = Anchor::Element {
                key: key.clone(),
                placement: Placement::BottomStart,
                gap: MENU_GAP,
            };
            s.open_menu(Menu::new(BLOCK_MENU, anchor, items).owned_by(pane, &ts));
        }),
    )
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

/// A header or a title: `list` in `font` and the strong text colour.
fn bold(s: &State, list: &[Span], font: TextStyle, t: &Theme) -> Vec<El> {
    let lines = spans(s, list, t).into_iter();
    lines.map(|e| e.font(font).color(t.text_strong)).collect()
}

/// The image `p` of a card: its title with the caret that folds it, over the image.
fn card_image(s: &State, p: &Picture, key: String, fold: &str, pane: Pane, t: &Theme) -> El {
    let line = match p.title.as_deref().zip(p.title_text()) {
        Some((title, plain)) => {
            let font = TextStyle::new(BODY_FONT, 700.0);
            let title = col().shrink().min_w(0.0).children(bold(s, title, font, t));
            super::picture::with_caret(s, pane, fold, &key, (title, &plain), t)
        }
        None => super::picture::untitled(s, pane, fold, &key, p.alt.as_deref(), t),
    };
    let image =
        (!s.is_folded(fold, pane)).then(|| preview(s, format!("{key}-image"), &p.preview, t));
    col().key(key).gap(z(3.2)).child(line).children(image)
}

fn block(s: &State, b: &BlockRow, key: String, owner: Owner, t: &Theme) -> El {
    match b {
        BlockRow::Actions(list) => row()
            .key(key.clone())
            .w_full()
            .flex_wrap()
            .gap(CONTROL_GAP)
            .items_center()
            .mt(CONTROL_ROW_GAP)
            .children(
                list.iter()
                    .enumerate()
                    .map(|(i, c)| control(c, control_key(&key, i), owner, t)),
            ),
        BlockRow::Header(h) => col().key(key).mt(z(4.8)).children(bold(
            s,
            h,
            TextStyle::new(HEADER_FONT, 700.0).lh(z(18.0)),
            t,
        )),
        BlockRow::Divider => el().key(key).w_full().h(1.0).my(z(4.8)).fill(t.divider),
        BlockRow::Image { .. } => unreachable!("`blocks` draws images: it names their fold"),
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
            accessory,
        } => {
            let main = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(z(3.2))
                .children(spans(s, sp, t))
                .children(grid(s, fields, t));
            let r = row().key(key.clone()).w_full().gap(z(9.6));
            match accessory {
                Some(c) => {
                    // At most half the row, so a long label wraps and the text keeps its width.
                    let c = control(c, accessory_key(&key), owner, t).max_w_frac(0.5);
                    r.center_y().child(main).child(c)
                }
                None => r.items_start().child(main).children(
                    image
                        .as_ref()
                        .map(|k| image_box(s, k, ACCESSORY, ACCESSORY, z(4.8), t)),
                ),
            }
        }
    }
}
