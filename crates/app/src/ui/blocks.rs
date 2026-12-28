//! Block Kit content of a message or attachment: header, section (text, fields, image at the
//! right), context, divider and image, and where the controls of an app message sit
//! ([`super::controls`] draws them).

use super::{
    Pane, State,
    attachments::{image_box, preview, spans},
    controls::control,
    theme::*,
};
use rune::{El, TextStyle, Tx, col, el, row};
use slack_core::interact::control::Kind;
use slack_core::{BlockPictureIds, BlockRow, ContextItem, ControlRow, MessageRow, Picture, Span};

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
    /// The row has a message menu, so its links have one of their own.
    pub menu: bool,
}

impl Owner<'_> {
    /// For a text of the app's own, which has no link.
    pub(super) fn unmenued(pane: Pane) -> Self {
        Owner {
            pane,
            ts: "",
            menu: false,
        }
    }

    /// The text element `e` of the message: a right-click on a link of it opens the link's menu.
    pub(super) fn text(self, e: El) -> El {
        match self.menu {
            true => super::messages::link_menus(e, self.pane, self.ts),
            false => e,
        }
    }

    /// `list` as text of the message.
    pub(super) fn spans(self, s: &State, list: &[Span], t: &Theme) -> Vec<El> {
        spans(s, list, t)
            .into_iter()
            .map(|e| self.text(e))
            .collect()
    }

    /// The button `e` that opens `url`, with the link's menu on a right-click.
    pub(super) fn link(self, e: El, url: &str) -> El {
        if !self.menu {
            return e;
        }
        let (pane, ts, url) = (self.pane, self.ts.to_string(), url.to_string());
        e.on_secondary_press(move |s: &mut State, p, tx: &mut Tx| {
            s.open_link_menu(pane, &ts, &url, (p.x, p.y), tx)
        })
    }
}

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

/// Whose blocks a list is, which decides how its image blocks are drawn and open.
#[derive(Clone, Copy)]
pub(super) enum Pictures<'a> {
    /// A message's own: a picture without a card.
    Message(&'a MessageRow),
    /// A card's: the attachment with this id, of this message.
    Card(&'a MessageRow, i64),
    /// A dialog's, where nothing opens.
    Fixed,
}

/// `scope` keeps the keys of two block lists on one screen apart.
pub(super) fn blocks(
    s: &State,
    list: &[BlockRow],
    scope: &str,
    owner: Owner,
    pictures: Pictures,
    t: &Theme,
) -> Vec<El> {
    let mut ids = BlockPictureIds::default();
    list.iter()
        .enumerate()
        .map(|(i, b)| {
            // Text right under a row of controls would touch their focus ring.
            let under_controls = i > 0
                && matches!(b, BlockRow::Context(_))
                && matches!(list[i - 1], BlockRow::Actions(_));
            let key = block_key(owner.pane, scope, i);
            if let BlockRow::Table(table) = b {
                // Not held to a card's width: it scrolls within the message.
                return super::table::table(s, table, key, owner, t);
            }
            let e = match b.picture() {
                Some(p) => {
                    let id = ids.id(&p.preview.key.0);
                    match pictures {
                        Pictures::Message(m) => {
                            super::picture::picture(s, m, owner, &id, &p, None, t)
                        }
                        Pictures::Card(m, attachment) => {
                            let fold = format!("{}|{scope}-{id}", owner.ts);
                            let viewer = slack_core::card_block_id(&m.ts, attachment, &id);
                            let open = Some((m, slack_core::picture_key(&m.ts, &viewer)));
                            card_image(s, &p, key, &fold, open, owner, t)
                        }
                        Pictures::Fixed => {
                            let fold = format!("{}|{scope}-{id}", owner.ts);
                            card_image(s, &p, key, &fold, None, owner, t)
                        }
                    }
                }
                None => block(s, b, key, owner, t),
            };
            let e = if under_controls {
                e.mt(CONTROL_ROW_GAP)
            } else {
                e
            };
            e.max_w(super::attachments::CARD_MAX_W)
        })
        .collect()
}

/// The control of message `m` of `pane` keyed `key`.
pub(super) fn control_at<'a>(m: &'a MessageRow, pane: Pane, key: &str) -> Option<&'a ControlRow> {
    fn find<'a>(l: &'a [BlockRow], pane: Pane, scope: String, key: &str) -> Option<&'a ControlRow> {
        l.iter().enumerate().find_map(|(i, b)| {
            let block = block_key(pane, &scope, i);
            match b {
                BlockRow::Actions(c) => c
                    .iter()
                    .enumerate()
                    .find_map(|(j, c)| (control_key(&block, j) == key).then_some(c)),
                BlockRow::Section {
                    accessory: Some(c), ..
                } => (accessory_key(&block) == key).then_some(c),
                _ => None,
            }
        })
    }
    find(&m.blocks, pane, message_scope(&m.ts), key).or_else(|| {
        m.attachments
            .iter()
            .find_map(|a| find(&a.blocks, pane, attachment_scope(&m.ts, a.id), key))
    })
}

/// Two columns: pairs of `cells` side by side.
fn grid(s: &State, cells: &[Vec<Span>], owner: Owner, t: &Theme) -> Vec<El> {
    cells
        .chunks(2)
        .map(|pair| {
            let cell = |c: &Vec<Span>| {
                col()
                    .w(0.0)
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .children(owner.spans(s, c, t))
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
fn bold(s: &State, list: &[Span], font: TextStyle, owner: Owner, t: &Theme) -> Vec<El> {
    let lines = owner.spans(s, list, t).into_iter();
    lines.map(|e| e.font(font).color(t.text_strong)).collect()
}

/// Controls of one height are centred on each other; a list of choices lines them up on top.
fn aligned(row: El, list: &[ControlRow]) -> El {
    let tall = |c: &ControlRow| matches!(c.control.kind, Kind::Checkboxes | Kind::Radios);
    if list.iter().any(tall) {
        row.items_start()
    } else {
        row.items_center()
    }
}

/// The image `p` of a card: its title with the caret that folds it, over the image. `open`
/// is its message and viewer key, where it can open.
fn card_image(
    s: &State,
    p: &Picture,
    key: String,
    fold: &str,
    open: Option<(&MessageRow, String)>,
    owner: Owner,
    t: &Theme,
) -> El {
    let pane = owner.pane;
    let line = match p.title.as_deref().zip(p.title_text()) {
        Some((title, plain)) => {
            let font = TextStyle::new(BODY_FONT, 700.0);
            let title = col()
                .shrink()
                .min_w(0.0)
                .children(bold(s, title, font, owner, t));
            super::picture::with_caret(s, pane, fold, &key, (title, &plain), t)
        }
        None => super::picture::untitled(s, pane, fold, &key, p.alt.as_deref(), t),
    };
    let image = (!s.is_folded(fold, pane)).then(|| {
        let at = format!("{key}-image");
        match open {
            Some((m, viewer)) => {
                let frame = super::attachments::fitted(el(), &p.preview)
                    .key(at)
                    .mt(z(3.2));
                super::picture::image(s, m, pane, &viewer, p, frame, t)
            }
            None => preview(s, at, &p.preview, p.alt.as_deref(), t),
        }
    });
    col().key(key).gap(z(3.2)).child(line).children(image)
}

/// A small picture as an image a screen reader names by its `alt`.
fn named(picture: El, key: String, alt: Option<&str>) -> El {
    picture
        .key(key)
        .role("img")
        .label(slack_core::picture_name(alt, None))
}

fn block(s: &State, b: &BlockRow, key: String, owner: Owner, t: &Theme) -> El {
    match b {
        BlockRow::Actions(list) => aligned(row(), list)
            .key(key.clone())
            .w_full()
            .flex_wrap()
            .gap(CONTROL_GAP)
            .mt(CONTROL_ROW_GAP)
            .children(
                list.iter()
                    .enumerate()
                    .map(|(i, c)| control(s, c, control_key(&key, i), Some(owner), t)),
            ),
        BlockRow::Header(h) => col().key(key).mt(z(4.8)).children(bold(
            s,
            h,
            TextStyle::new(HEADER_FONT, 700.0).lh(z(18.0)),
            owner,
            t,
        )),
        BlockRow::Divider => el().key(key).w_full().h(1.0).my(z(4.8)).fill(t.divider),
        BlockRow::Image { .. } => unreachable!("`blocks` draws images: it names their fold"),
        BlockRow::Table(_) => unreachable!("`blocks` draws tables: they take the row's width"),
        BlockRow::Context(items) => {
            let key_ = key.clone();
            let mut r = row().key(key).gap(z(6.4)).center_y().w_full().min_w(0.0);
            for (n, item) in items.iter().enumerate() {
                r = match item {
                    ContextItem::Image { key: k, alt } => r.child(named(
                        image_box(s, k, CONTEXT_ICON, CONTEXT_ICON, z(2.4), t),
                        format!("{key_}-image-{n}"),
                        alt.as_deref(),
                    )),
                    ContextItem::Text(sp) => {
                        r.children(owner.spans(s, sp, t).into_iter().map(|e| {
                            e.font(TextStyle::new(SECONDARY_FONT, 400.0))
                                .color(t.text_tertiary)
                                .shrink()
                        }))
                    }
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
                .children(owner.spans(s, sp, t))
                .children(grid(s, fields, owner, t));
            let r = row().key(key.clone()).w_full().gap(z(9.6));
            match accessory {
                Some(c) => {
                    // At most half the row, where a long label is cut and the text keeps its width.
                    let c = control(s, c, accessory_key(&key), Some(owner), t).max_w_frac(0.5);
                    r.center_y().child(main).child(c)
                }
                None => r
                    .items_start()
                    .child(main)
                    .children(image.as_ref().map(|i| {
                        let picture = image_box(s, &i.key, ACCESSORY, ACCESSORY, z(4.8), t);
                        named(picture, format!("{key}-picture"), i.alt.as_deref())
                    })),
            }
        }
    }
}
