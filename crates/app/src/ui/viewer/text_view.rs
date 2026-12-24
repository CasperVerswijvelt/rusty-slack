//! The large view of a text file (D12): line numbers beside wrapped monospace rows, drawn as
//! they scroll into view. The text selects and copies across rows without the numbers. The
//! rows are core's ([`TextDoc`]).

use super::super::{
    State,
    clickable::clickable,
    files::{card_button, download_parts},
    motion::Motion,
    switcher,
    theme::*,
};
use super::{
    controls::{action_buttons, bar_hover, close_button, header},
    white,
};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Spring, TextStyle, Tx, col, el, row, text,
};
use slack_core::{
    Command, ImageViewer, TextDoc, TextFilesCommand, TextLoad, ViewState, ViewerKind,
};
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
    /// Asks core for the text of the large view (also to retry).
    pub(super) fn load_text(&mut self, v: &ImageViewer) {
        self.command(command(Some(v)));
    }

    /// The large view of a text closed: core drops the document.
    pub(super) fn drop_text(&mut self) {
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

    /// Whether the text landed (or failed) in a large view that had finished appearing: that
    /// swap fades through.
    pub(in crate::ui) fn text_landed(&self, before: &ViewState, tx: &Tx) -> bool {
        let loading =
            |v: &ViewState| (v.text_view.as_ref()).map(|t| matches!(t.load, TextLoad::Loading));
        loading(before) == Some(true)
            && loading(&self.view) == Some(false)
            && tx.clock() - self.list_opened >= Motion::MEDIUM.as_secs_f64()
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

/// The document of the open view, once it is here.
fn document<'a>(s: &'a State, file_id: &str) -> Option<&'a Arc<TextDoc>> {
    let view = s.view_state().text_view.as_ref()?;
    match &view.load {
        TextLoad::Ready(doc) if view.file_id == file_id => Some(doc),
        _ => None,
    }
}

/// What lies in the panel: the header, the controls and the text.
pub(super) fn panel(s: &State, v: &ImageViewer, t: &Theme) -> [El; 4] {
    let failed = (s.view_state().text_view.as_ref())
        .filter(|view| view.file_id == v.file_id)
        .and_then(|view| match &view.load {
            TextLoad::Failed(why) => Some(why.clone()),
            _ => None,
        });
    let doc = document(s, &v.file_id);
    let (state, body) = match (doc, failed) {
        (Some(doc), _) if doc.is_empty() => ("empty", note("This file is empty", t)),
        (Some(doc), _) => ("ready", rows(v, doc, t)),
        (None, Some(why)) => ("failed", failure(s, v, why, t)),
        (None, None) => ("loading", note("Loading…", t)),
    };
    let body = switcher::fade_through(
        format!("viewer-text-{state}"),
        col().w_full().h_full().child(body),
    )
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
        .child(copy_all(doc))
        .children(action_buttons(s, v));
    [
        header(s, v, t).pin(Some(INSET), Some(INSET), Some(ACTIONS_W), None),
        actions,
        close_button(),
        body,
    ]
}

/// "Copy all", disabled until there is text.
fn copy_all(doc: Option<&Arc<TextDoc>>) -> El {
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
    clickable(button, bar_hover(), action)
}

fn note(words: &'static str, t: &Theme) -> El {
    col().w_full().h_full().center().child(
        text(words)
            .font(TextStyle::new(BODY_FONT, 400.0))
            .color(t.text_tertiary),
    )
}

fn failure(s: &State, v: &ImageViewer, why: String, t: &Theme) -> El {
    let again = v.clone();
    let (label, _, download) = download_parts(s, &v.channel, &v.ts, &v.file_id);
    // The buttons of a card say Retry for a failed download; here Retry loads the text.
    let label = match label {
        "Open downloaded file" => "Open",
        "Retry download" => "Download",
        other => other,
    };
    col()
        .w_full()
        .h_full()
        .center()
        .gap(z(10.0))
        .child(
            text(why)
                .font(TextStyle::new(BODY_FONT, 400.0))
                .color(t.text_strong),
        )
        .child(
            row()
                .gap(z(8.0))
                .child(card_button(
                    "viewer-text-retry".into(),
                    "Retry",
                    t,
                    (!s.viewer_deleted(v)).then_some(move |s: &mut State| s.load_text(&again)),
                ))
                .child(card_button(
                    "viewer-text-download".into(),
                    label,
                    t,
                    download.filter(|_| v.downloadable && s.can_still_download(v)),
                )),
        )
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
