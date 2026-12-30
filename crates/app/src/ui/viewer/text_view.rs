//! The large view of a text file (D12): line numbers beside wrapped monospace rows, drawn as
//! they scroll into view. The text selects and copies across rows without the numbers. The
//! rows are core's ([`TextDoc`]).

use super::super::{State, clickable::clickable, switcher, theme::*};
use super::{
    controls::{action_buttons, bar_hover, close_button, dark_ring, header},
    failure_buttons, white,
};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Spring, TextStyle, Tx, col, el, row, text,
};
use slack_core::{Command, ImageViewer, TextDoc, TextFilesCommand, TextLoad, ViewerKind};
use std::{borrow::Cow, sync::Arc};

/// The scroll viewport of the rows.
const SCROLL_KEY: &str = "viewer-text-scroll";
const ROWS_KEY: &str = "viewer-text-rows";
const FONT: f32 = z(12.0);
const LINE_H: f32 = z(18.0);
/// The width of one digit of the monospace font.
const DIGIT_W: f32 = FONT * 0.62;
const NUMBER_PAD: f32 = z(12.0);
/// Above the text: the header and the controls.
const TOP: f32 = 61.0;
const INSET: f32 = 12.0;
const BOX_RADIUS: f32 = 8.0;
/// Room the controls at the top right take from the header.
const ACTIONS_W: f32 = 230.0;

fn command(open: Option<&ImageViewer>) -> Command {
    Command::TextFiles(match open {
        Some(v) => TextFilesCommand::Open {
            file_id: v.file_id.clone(),
            message: v.message(),
        },
        None => TextFilesCommand::Close,
    })
}

impl State {
    pub(super) fn load_text(&mut self, v: &ImageViewer) {
        self.command(command(Some(v)));
    }

    /// The large view of a text closed: core drops the document.
    pub(in crate::ui) fn drop_text(&mut self) {
        self.command(command(None));
    }

    /// Closes a text's or a PDF's large view without a focus to return to: its workspace goes
    /// out of sight, and the document is that workspace's.
    pub(in crate::ui) fn close_document_viewer(&mut self) {
        let kind = self.viewer.as_ref().map(|v| v.kind);
        match kind {
            Some(ViewerKind::Text) => self.drop_text(),
            Some(ViewerKind::Pdf) => self.drop_pdf(),
            _ => return,
        }
        self.viewer = None;
        self.viewer_return = None;
    }

    /// The arrow, page, Home and End keys scroll the text. No scroll animation.
    pub(super) fn scroll_text(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods != rune::Mods::NONE {
            return false;
        }
        match ev.key {
            Key::Up => tx.scroll_by_f64(SCROLL_KEY, None, Some(-f64::from(LINE_H) * 3.0)),
            Key::Down => tx.scroll_by_f64(SCROLL_KEY, None, Some(f64::from(LINE_H) * 3.0)),
            Key::PageUp => tx.scroll_page(SCROLL_KEY, -1),
            Key::PageDown => tx.scroll_page(SCROLL_KEY, 1),
            Key::Home => tx.scroll_to_y(SCROLL_KEY, 0.0),
            Key::End => tx.scroll_to_bottom_instant(SCROLL_KEY),
            _ => return false,
        }
        tx.instant();
        true
    }
}

/// Core's state of the text of file `file_id`.
fn load<'a>(s: &'a State, file_id: &str) -> &'a TextLoad {
    let view = s.view_state().text_view.as_ref();
    view.filter(|view| view.file_id == file_id)
        .map_or(&TextLoad::Loading, |view| &view.load)
}

/// The document of the open view, once it is here.
fn document<'a>(s: &'a State, file_id: &str) -> Option<&'a Arc<TextDoc>> {
    match load(s, file_id) {
        TextLoad::Ready(doc) => Some(doc),
        _ => None,
    }
}

/// See [`State::document_stage`].
pub(super) fn stage(s: &State, v: &ImageViewer) -> &'static str {
    match load(s, &v.file_id) {
        TextLoad::Ready(doc) if doc.is_empty() => "viewer-text-empty",
        TextLoad::Ready(_) => "viewer-text-ready",
        TextLoad::Failed(_) => "viewer-text-failed",
        TextLoad::Loading => "viewer-text-loading",
    }
}

/// What lies in the panel: the header, the controls and the text.
pub(super) fn panel(s: &State, v: &ImageViewer, t: &Theme) -> [El; 4] {
    let doc = document(s, &v.file_id);
    let body = match load(s, &v.file_id) {
        TextLoad::Ready(doc) if doc.is_empty() => note("This file is empty", t),
        TextLoad::Ready(doc) => rows(v, doc, t),
        TextLoad::Failed(why) => failure(s, v, why.clone(), t),
        TextLoad::Loading => note("Loading…", t),
    };
    let body = switcher::fade_through(stage(s, v), col().w_full().h_full().child(body))
        .w_full()
        .h_full();
    let body = col()
        .key("viewer-text")
        .pin(Some(INSET), Some(TOP), Some(INSET), Some(INSET))
        .radius(BOX_RADIUS)
        .clip_rounded(BOX_RADIUS)
        .fill(t.pane_bg)
        .child(body);
    let actions = row()
        .key("viewer-actions")
        .pin(None, Some(9.75), Some(10.5 + 32.0 + 8.0), None)
        .gap(8.0)
        .center_y()
        .child(copy_all(doc, t))
        .children(action_buttons(s, v, t));
    [
        header(s, v, t).pin(Some(INSET), Some(INSET), Some(ACTIONS_W), None),
        actions,
        close_button(t),
        body,
    ]
}

/// "Copy all", disabled until there is text.
fn copy_all(doc: Option<&Arc<TextDoc>>, t: &Theme) -> El {
    let action = doc.filter(|d| !d.is_empty()).cloned().map(|doc| {
        move |s: &mut State, tx: &mut Tx| s.copy_confirmed(doc.text().to_string(), "Copied", tx)
    });
    let button = row()
        .key("viewer-copy-all")
        .role("button")
        .label("Copy all")
        .h(31.5)
        .px(10.0)
        .center()
        .radius(6.0)
        .border(1.0, white(0x2e))
        .child(
            text("Copy all")
                .font(TextStyle::new(12.0, 600.0))
                .color(Color::WHITE),
        );
    clickable(dark_ring(button, 6.0, t), bar_hover(), action)
}

fn note(words: &'static str, t: &Theme) -> El {
    col().w_full().h_full().center().child(
        text(words)
            .role("status")
            .font(TextStyle::new(BODY_FONT, 400.0))
            .color(t.text_tertiary),
    )
}

fn failure(s: &State, v: &ImageViewer, why: String, t: &Theme) -> El {
    col()
        .w_full()
        .h_full()
        .center()
        .gap(z(10.0))
        .child(
            text(why)
                .role("alert")
                .font(TextStyle::new(BODY_FONT, 400.0))
                .color(t.text_strong),
        )
        .child(failure_buttons(s, v, true, "viewer-text", t))
}

fn rows(v: &ImageViewer, doc: &Arc<TextDoc>, t: &Theme) -> El {
    let t = *t;
    let digits = doc.line_count().to_string().len();
    let number_w = digits as f32 * DIGIT_W + 2.0 * NUMBER_PAD;
    let font = TextStyle::new(FONT, 400.0).mono().lh(LINE_H);
    let file = v.file_id.clone();
    let (len, copied) = (doc.len(), doc.clone());
    let list = col()
        .key(ROWS_KEY)
        .w_full()
        .py(z(8.0))
        // Rune wants a growth stack under a virtual list.
        .growth(GrowthSpec {
            spring: Spring::NONE,
            ..GrowthSpec::default()
        })
        .selection_group(true)
        .virtual_rows(
            len,
            LINE_H,
            |_: &State, i| Cow::Owned(format!("text-row-{i}")),
            move |s: &State, i| {
                // Rows may be asked for after the document went.
                let Some(line) = document(s, &file).filter(|d| i < d.len()).map(|d| d.row(i))
                else {
                    return el();
                };
                let number = line.first.then(|| {
                    text(line.number.to_string())
                        .font(font)
                        .color(t.text_tertiary)
                        .nowrap()
                        .selectable(false)
                });
                row()
                    .key(format!("text-row-{i}"))
                    .w_full()
                    .min_h(LINE_H)
                    .items_start()
                    .child(
                        row()
                            .w(number_w)
                            .h(LINE_H)
                            .px(NUMBER_PAD)
                            .justify_end()
                            .children(number),
                    )
                    .child(
                        col().grow(1.0).shrink().pr(NUMBER_PAD).child(
                            text(line.text.to_string())
                                .key(format!("text-line-{i}"))
                                .font(font)
                                .color(t.text_strong)
                                .wrap_anywhere()
                                .selectable(true)
                                .selection_color(t.text_selection),
                        ),
                    )
            },
        )
        .virtual_document_copy(Arc::as_ptr(doc) as u64, move |range| {
            let at = |e: &rune::VirtualDocumentEndpoint| (e.row_index(), e.byte_offset());
            Some(
                copied
                    .between(at(range.start()), at(range.end()))
                    .to_string(),
            )
        });
    col()
        .key(SCROLL_KEY)
        .w_full()
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(list)
}
