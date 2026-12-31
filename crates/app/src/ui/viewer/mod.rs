//! The large view (`docs/reference/viewer.md`; a video clip opens in it too, `clip_large`, and a
//! text file, `text_view`; a PDF's page is a picture with a pager, `pdf_view`): a full-window dark scrim with the image fitted
//! to the window (never past its natural size). Over it: the sender and file at the top left,
//! close at the top right, rotate and a zoom slider at the bottom left, download and a menu at
//! the bottom right. They fade out when the pointer leaves the viewer. Which file is open, the
//! fit, the zoom, the pan and the turn are `slack_core`'s (`ImageViewer`); this draws them.
//!
//! The image flies between its place in the chat and its place here (`El::matched`,
//! `Motion::VIEWER`) while the scrim fades; with the chat image gone from the tree (scrolled
//! away), closing is the fade alone.
//! Previous and next step through the list it was opened from (`steps`).
//! A click on the image toggles fit and a zoom in (`Zoom::toggle_at`), scroll and pinch
//! zoom around the pointer, a drag pans. Esc, Close or a press on the scrim closes it and the
//! focus returns to the image it was opened from.

use super::{
    Pane, Slot, State, clip_large, clips,
    files::{card_button, overlay_dark, viewer_download},
    motion::Motion,
    switcher::{cross_fade, viewer_layer},
    theme::*,
};
use rune::{
    Color, Drag, El, Image, Key, KeyEvent, MagnifyEvent, Phase, SurfaceFit, TextStyle, Tx,
    WheelEvent, el, row, text,
};
use slack_core::{GalleryList, ImageViewer, MediaKey, ViewerKind, pinch_factor, wheel_factor};
use std::time::Duration;

mod controls;
mod pdf_view;
mod steps;
mod text_view;
pub(in crate::ui) use controls::{GLYPH_RADIUS, RING_EDGE, bar_hover, dark_ring, glyph_box};
use controls::{actions, clip_slot, close_button, controls, header, scrim};
pub(in crate::ui) use pdf_view::PdfPage;
pub(in crate::ui) use steps::Steps;

/// Sizes in logical px at 100%, as measured in `docs/reference/viewer.md`: no `z()`.
/// Room kept clear of the chrome above and below the image, and at its sides.
const STAGE_PAD_Y: f32 = 56.0;
const STAGE_PAD_X: f32 = 24.0;

/// Key of the Close button.
pub(super) const CLOSE_KEY: &str = "viewer-close";
const MENU_KEY: &str = "viewer-menu";
/// The panel takes the focus from a side button that can do no more.
const PANEL_KEY: &str = "viewer-panel";

/// The id the chat image and the viewer image share, so the one flies to the other. The pane is
/// in it: a file in both the channel and the thread flies from the image that was clicked.
pub(super) fn matched_id(pane: Pane, file_id: &str) -> String {
    format!("viewer-image-{}{file_id}", pane.prefix())
}

/// The panel is inset from the window by this on the left, right and bottom, and sits below the
/// title bar (`docs/reference/viewer.md`).
const PANEL_INSET: f32 = 27.0;
const PANEL_RADIUS: f32 = 12.0;
/// The panel's size in a window of `size`.
fn panel_size(size: (f32, f32)) -> (f32, f32) {
    (
        size.0 - 2.0 * PANEL_INSET,
        size.1 - TITLE_BAR_H - PANEL_INSET,
    )
}

/// The room the image fits in, for a window of `size`.
fn avail(size: (f32, f32)) -> (f32, f32) {
    let (w, h) = panel_size(size);
    (w - 2.0 * STAGE_PAD_X, h - 2.0 * STAGE_PAD_Y)
}

impl State {
    /// Opens the viewer on `viewer`. Nothing opens over another modal.
    pub(super) fn open_viewer(&mut self, viewer: ImageViewer, pane: Pane, tx: &mut Tx) {
        if self.begin_modal().is_none() {
            return;
        }
        self.viewer = Some(viewer);
        self.viewer_pane = pane;
        self.viewer_return = None;
        if let Some(id) = self.viewer.as_ref().map(|v| v.file_id.clone()) {
            self.looked_at(&id);
        }
        let list: &[GalleryList] = match pane.slot {
            Slot::Channel => &[GalleryList::Conversation],
            Slot::Thread => &[GalleryList::Thread],
            // A card's picture is shown alone.
            Slot::Card(_) => &[],
        };
        self.open_steps(list);
        if pane.is_thread() {
            self.viewer_thread = self.conv(pane).thread.as_ref().map(|t| t.root_ts.clone());
        }
        match self.viewer.clone() {
            Some(v) if matches!(v.kind, ViewerKind::Text | ViewerKind::Pdf) => {
                self.list_opened = tx.clock();
                self.load_document(&v);
            }
            _ => {}
        }
        // The ring shows only when the keyboard opened it.
        tx.focus(CLOSE_KEY, tx.focus_visible());
    }

    /// Opens the viewer from a message's card keyed `back`: no picture to fly from, and the
    /// focus returns to the card. A picture steps as from its thumbnail.
    pub(super) fn open_card_viewer(
        &mut self,
        viewer: ImageViewer,
        pane: Pane,
        back: String,
        tx: &mut Tx,
    ) {
        let was_open = self.viewer.is_some();
        self.open_viewer(viewer, pane, tx);
        if !was_open && self.viewer.is_some() {
            self.viewer_return = Some(back);
        }
    }

    /// Opens the viewer from a list row keyed `back`: no picture to fly from, and the focus
    /// returns to the row.
    pub(super) fn open_listed_viewer(&mut self, viewer: ImageViewer, back: String, tx: &mut Tx) {
        let was_open = self.viewer.is_some();
        self.open_viewer(viewer, self.pane(Slot::Channel), tx);
        if !was_open && self.viewer.is_some() {
            self.viewer_return = Some(back);
            // Not the conversation's: the file list the row is in.
            self.open_steps(&[
                GalleryList::SearchFiles,
                GalleryList::FilesView,
                GalleryList::ChannelFiles,
            ]);
        }
    }

    /// Closes the viewer; the focus goes back to what it was opened from.
    fn close_viewer(&mut self, tx: &mut Tx) {
        if self.closing_on_step() {
            return;
        }
        if self.stepping() {
            self.close_stepped(tx);
            return;
        }
        self.steps = None;
        self.close_menu_keyed(MENU_KEY);
        if let Some(v) = self.viewer.take() {
            match v.kind {
                ViewerKind::Text => self.drop_text(),
                ViewerKind::Pdf => self.drop_pdf(),
                _ => {}
            }
            if let Some(row) = self.viewer_return.take() {
                tx.focus(row, tx.focus_visible());
            } else if v.is_video() {
                tx.focus(self.clip_return_key(&v), tx.focus_visible());
            } else {
                tx.focus(format!("preview-open-{}", v.file_id), false);
            }
        }
    }

    /// The open file was deleted: nothing more can be asked of it.
    fn viewer_deleted(&self, v: &ImageViewer) -> bool {
        self.view_state().deleted_files.contains(&v.file_id)
    }

    /// Download still does something: the file is there, or was saved before it went.
    pub(super) fn can_still_download(&self, v: &ImageViewer) -> bool {
        let saved = self.view_state().downloads.get(&v.file_id);
        !self.viewer_deleted(v) || matches!(saved, Some(slack_core::DownloadState::Done))
    }

    /// Asks core for the text or the PDF of the large view (also to retry).
    fn load_document(&mut self, v: &ImageViewer) {
        // Core holds one text and one PDF for the workspace: another window's view of one would
        // wait for ever, so it closes.
        for w in &mut self.others {
            if w.viewer.take_if(|o| o.kind == v.kind).is_some() {
                w.viewer_return = None;
                w.steps = None;
            }
        }
        match v.kind {
            ViewerKind::Text => self.load_text(v),
            ViewerKind::Pdf => self.load_pdf(v),
            _ => {}
        }
    }

    /// What the large view of a text or a PDF shows, as the id its content fades through by.
    pub(super) fn document_stage(&self) -> Option<&'static str> {
        let v = self.viewer.as_ref()?;
        match v.kind {
            ViewerKind::Text => Some(text_view::stage(self, v)),
            ViewerKind::Pdf => Some(pdf_view::stage(self)),
            _ => None,
        }
    }

    /// Changes the viewer. A button or a click eases the size; a scroll, a pinch or a drag
    /// follows the pointer at once.
    fn edit_viewer(&mut self, tx: &mut Tx, eased: bool, f: impl FnOnce(&mut ImageViewer)) {
        if let Some(v) = self.viewer.as_mut() {
            f(v);
        }
        if eased {
            tx.motion_curve(Motion::size(Motion::MEDIUM));
        } else {
            tx.instant();
        }
    }

    /// The arrows pan a zoomed picture or page. At fit they are not taken.
    fn pan_key(&mut self, ev: &KeyEvent, room: (f32, f32), tx: &mut Tx) -> bool {
        let toward = match ev.key {
            Key::Left => (-1.0, 0.0),
            Key::Right => (1.0, 0.0),
            Key::Up => (0.0, -1.0),
            Key::Down => (0.0, 1.0),
            _ => return false,
        };
        let zoomed = self.viewer.as_ref().is_some_and(|v| !v.zoom.is_fit(room));
        if ev.mods != rune::Mods::NONE || !zoomed {
            return false;
        }
        self.edit_viewer(tx, true, |v| {
            v.zoom.pan_step(toward, room);
        });
        true
    }

    /// Whether the viewer is open on file `id`, opened from `pane`.
    pub(super) fn viewer_shows(&self, pane: Pane, id: &str) -> bool {
        self.viewer_return.is_none() && self.viewer_pane == pane && self.flight_home() == Some(id)
    }

    /// Whether the file the viewer shows now is `id`, of `pane`.
    pub(super) fn viewer_on(&self, pane: Pane, id: &str) -> bool {
        self.viewer_pane == pane && self.viewer.as_ref().is_some_and(|v| v.file_id == id)
    }

    /// The open viewer's file (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_file(&self) -> Option<&str> {
        self.viewer.as_ref().map(|v| v.file_id.as_str())
    }

    /// The open viewer's zoom in percent for a window of `size` (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_percent(&self, size: (f32, f32)) -> Option<u32> {
        self.viewer.as_ref().map(|v| v.zoom.percent(avail(size)))
    }

    /// The key of the image the open viewer draws from, if any is decoded (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_drawn_key(&self, size: (f32, f32)) -> Option<String> {
        let v = self.viewer.as_ref()?;
        picture(self, v, avail(size)).map(|(k, _)| k.0)
    }

    /// Whether the open viewer's own (not original) image is decoded now (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_thumbnail_decoded(&self) -> bool {
        let v = self.viewer.as_ref();
        v.is_some_and(|v| self.image_if_loaded(&v.key).is_some())
    }

    /// Gives the open viewer its own image, an original to swap in and a loaded size (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_set_images(&mut self, key: &str, original: Option<&str>, loaded: (u32, u32)) {
        if let Some(v) = self.viewer.as_mut() {
            v.key = MediaKey(key.into());
            v.placeholder = None;
            v.original = original.map(|k| MediaKey(k.into()));
            v.loaded = loaded;
        }
    }

    /// The open viewer's turn in quarter turns clockwise (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_turns(&self) -> Option<i32> {
        self.viewer
            .as_ref()
            .map(|v| (v.zoom.radians() / std::f32::consts::FRAC_PI_2).round() as i32)
    }
}

/// Under why a text or a PDF does not show: Retry, unless it would fail the same, and Download.
fn failure_buttons(s: &State, v: &ImageViewer, retry: bool, prefix: &str, t: &Theme) -> El {
    let retry = retry.then(|| {
        let again = v.clone();
        let load = (!s.viewer_deleted(v)).then_some(move |s: &mut State| s.load_document(&again));
        card_button(format!("{prefix}-retry"), "Retry", t, load)
    });
    let download = viewer_download(s, format!("{prefix}-download"), v, t);
    row().gap(z(8.0)).children(retry).child(download)
}

/// The viewer over a window of `size`, while one is open.
pub(super) fn view(s: &State, t: &Theme, size: (f32, f32)) -> Option<El> {
    let v = s.viewer.as_ref()?;
    if v.kind == ViewerKind::Text {
        return Some(text_layer(s, v, t));
    }
    let video = v.is_video();
    let pdf = v.kind == ViewerKind::Pdf;
    let room = avail(size);
    let (w, h) = v.zoom.size(room);
    let (ox, oy) = v.zoom.offset(room);
    let panel = panel_size(size);
    let mut image = el()
        .key("viewer-image")
        .absolute((panel.0 - w) / 2.0 + ox, (panel.1 - h) / 2.0 + oy)
        .w(w)
        .h(h)
        .radius(z(4.0))
        .center()
        .rotate(v.zoom.radians())
        .rotate_motion(Motion::size(Motion::MEDIUM));
    if s.viewer_return.is_none() && !s.stepping() {
        image = image
            .matched(matched_id(s.viewer_pane, &v.file_id))
            .matched_motion(Motion::viewer_flight());
    }
    // A video does not zoom or pan: a click plays or pauses it.
    if !video {
        image = image.role("img").label(v.spoken_name()).on_drag(
            move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => s.edit_viewer(tx, false, |v| v.zoom.begin_pan(room)),
                Phase::Move => s.edit_viewer(tx, false, |v| v.zoom.pan_to((d.dx, d.dy), room)),
                // Core says whether the pointer stayed near its start the whole way.
                Phase::Up
                    if !d.escaped && s.viewer.as_ref().is_some_and(|v| v.zoom.was_click()) =>
                {
                    s.edit_viewer(tx, true, |v| v.zoom.toggle_at((d.x, d.y), room));
                }
                _ => {}
            },
        );
    }
    if let Some(said) = pdf.then(|| pdf_view::description(s)).flatten() {
        image = image.description(said);
    }
    // Before its own picture: what is asked last is fetched first.
    s.fetch_ahead();
    // A video without a still has nothing to load, and a PDF's page is not from the cache.
    let shown = (!v.key.0.is_empty())
        .then(|| picture(s, v, room).map(|(_, img)| img))
        .flatten();
    image = match shown {
        Some(img) => image.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None if video => image.fill(overlay_dark()),
        None if pdf && pdf_view::has_page(s) => {
            image.pixels_fit(&s.pdf_page.pixels, SurfaceFit::Fill)
        }
        None if pdf => image,
        None => image.fill(t.pane_bg_raised),
    };
    if video {
        image = clip_large::video(s, v, image);
    } else if s.image_failed(&v.key) {
        image = image.child(
            text("Couldn't load the full image.")
                .role("alert")
                .font(TextStyle::new(SECONDARY_FONT, 600.0))
                .color(Color::WHITE)
                .px(z(10.0))
                .py(z(6.0))
                .radius(z(6.0))
                .fill(white(0x26)),
        );
    }
    // A scroll or a pinch anywhere zooms around the pointer: the event's point is in the stage's
    // own coordinates, so measured from the panel's centre.
    let centre = (panel.0 / 2.0, panel.1 / 2.0);
    let around = move |x: f32, y: f32| (x - centre.0, y - centre.1);
    let mut stage = el()
        .key("viewer-stage")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_soft(0.0)
        .on_press(|s: &mut State, tx: &mut Tx| s.close_viewer(tx))
        // A catcher of clicks beside the picture, not a control. Set after the press, which
        // would make it a button.
        .role("group");
    if !video {
        stage = stage
            .on_wheel(move |s: &mut State, e: WheelEvent, tx: &mut Tx| {
                s.edit_viewer(tx, false, |v| {
                    v.zoom.zoom_by(wheel_factor(e.dy), around(e.x, e.y), room);
                });
                true
            })
            .on_magnify(move |s: &mut State, e: MagnifyEvent, tx: &mut Tx| {
                s.edit_viewer(tx, false, |v| {
                    v.zoom
                        .zoom_by(pinch_factor(e.delta), around(e.x, e.y), room);
                });
                true
            });
    }
    let stage = stage.child(if pdf {
        pdf_view::layer(s, v, image, t)
    } else {
        // A step cross-fades the pictures; the first one is there with the view.
        let fill = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        let item = format!("viewer-item-{}-{}", v.ts, v.file_id);
        fill()
            .key("viewer-pictures")
            .mount_whole()
            .child(cross_fade(item, fill().child(image)))
    });
    // The chrome rests invisible and shows while the pointer (or the keyboard) is in the viewer.
    let kept = s.menu_is_keyed(MENU_KEY);
    let chrome = move |e: El| {
        e.group_opacity(if kept { 1.0 } else { 0.0 }, 1.0)
            .group_motion(
                Motion::fade(Motion::SHORT, Duration::ZERO),
                Motion::fade(Motion::SHORT, Duration::ZERO),
            )
    };
    let panel_el = panel_box()
        .child(stage)
        .child(chrome(scrim(true)))
        .child(chrome(scrim(false)))
        .child(chrome(header(s, v, t)))
        .child(chrome(close_button(t)))
        // A video's bar shows with the video, not with the whole layer.
        .children(if video {
            clip_large::controls(s, v, t).map(clip_slot)
        } else {
            (!pdf || pdf_view::has_page(s)).then(|| chrome(controls(v, room, t)))
        })
        .children(
            pdf.then(|| pdf_view::pager(s, panel.0, t))
                .flatten()
                .map(chrome),
        )
        .child(chrome(actions(s, v, t)))
        .children(s.side_buttons(panel, t).into_iter().map(chrome))
        .child(hairline());
    let kind = match v.kind {
        ViewerKind::Video => "Video",
        ViewerKind::Pdf => "PDF",
        _ => "Image",
    };
    let layer = backdrop(v, kind, panel_el);
    // The arrows pan a zoomed picture or page. At fit Left and Right turn a PDF's page or step
    // through the list. Space plays a video. A focused control takes its keys first.
    let layer = layer.key_layer(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        // The keys are the confirm's while one lies over the view.
        if s.confirm_file.is_some() {
            return false;
        }
        if s.pan_key(ev, room, tx) || (pdf && s.pdf_key(ev)) || s.step_key(ev, tx) {
            return true;
        }
        let space = video && clips::is_space(ev);
        if space {
            s.toggle_large_clip();
        }
        space
    });
    Some(modal_layer(layer))
}

/// The panel the large view draws in.
fn panel_box() -> El {
    el().key(PANEL_KEY)
        // It takes the focus, so it has a role that may.
        .role("document")
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .pin(
            Some(PANEL_INSET),
            Some(TITLE_BAR_H),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .fill(Color::srgba(0x070910ff))
        .radius(PANEL_RADIUS)
        .clip_rounded(PANEL_RADIUS)
}

fn hairline() -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(PANEL_RADIUS)
        .border(1.0, white(0x21))
}

/// The dimmed backdrop covers the window; a press on it closes the viewer.
fn backdrop(v: &ImageViewer, kind: &str, panel: El) -> El {
    el().key("viewer")
        .role("dialog")
        .label(format!("{kind} {}", v.spoken_name()))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::srgba(0x000000b3))
        .hover_group()
        .on_press(|s: &mut State, tx: &mut Tx| s.close_viewer(tx))
        .child(panel)
}

fn modal_layer(layer: El) -> El {
    viewer_layer(layer.modal_tx(true, |s: &mut State, tx: &mut Tx| s.close_viewer(tx)))
}

/// A text file's view: its chrome stays, and a press in the panel does not close it.
fn text_layer(s: &State, v: &ImageViewer, t: &Theme) -> El {
    let panel = panel_box()
        .on_press(|_: &mut State| {})
        // After the press, which would make it a button.
        .role("document")
        .children(text_view::panel(s, v, t))
        .child(hairline());
    let layer =
        backdrop(v, "Text file", panel).key_layer(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            s.confirm_file.is_none() && s.scroll_text(ev, tx)
        });
    modal_layer(layer)
}

/// What the image draws from, with its key. The original, once it is decoded, stays the picture
/// however far the zoom drops: the thumbnail and the inline preview may be evicted by then (an
/// original is large), and a flat box would flash. It loads only while the zoom wants it. Else
/// the full image, else the inline preview that stands in while it loads.
fn picture(s: &State, v: &ImageViewer, room: (f32, f32)) -> Option<(MediaKey, Image)> {
    let original = v.original.as_ref().and_then(|k| {
        let img = if v.wants_original(room).is_some() {
            s.image(k)
        } else {
            s.image_if_loaded(k)
        };
        img.map(|img| (k.clone(), img))
    });
    original
        .or_else(|| s.image(&v.key).map(|img| (v.key.clone(), img)))
        .or_else(|| {
            let k = v.placeholder.as_ref()?;
            s.image(k).map(|img| (k.clone(), img))
        })
}

/// White at `alpha` of 255.
fn white(alpha: u32) -> Color {
    Color::srgba(0xffffff00 | alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same file in the channel and in the thread pane flies from the image that was clicked.
    #[test]
    fn the_matched_id_names_the_pane() {
        assert_ne!(
            matched_id(Pane::CHANNEL, "F1"),
            matched_id(Pane::THREAD, "F1")
        );
    }
}
