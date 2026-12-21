//! The image viewer: a full-window dark scrim, the image fitted to the window (never past its
//! natural size) and a top bar with the sender, the file name, download and close. Which file is
//! open and the fit are `slack_core`'s (`ImageViewer`). It shows at once and fades out over
//! `Motion::SHORT`, like every modal. Esc or Close closes it and the focus returns to the image
//! it was opened from.

use super::{
    State,
    files::{overlay_button, overlay_button_fill, overlay_dark, overlay_download},
    icons,
    switcher::appear_now,
    theme::*,
};
use rune::{Color, El, SurfaceFit, TextStyle, Tx, col, el, row, spacer, text};
use slack_core::ImageViewer;

const BAR_H: f32 = z(56.0);
const BAR_PAD: f32 = z(16.0);
const BAR_GAP: f32 = z(8.0);
/// Space around the image.
const STAGE_PAD: f32 = z(24.0);

/// Key of the Close button.
pub(super) const CLOSE_KEY: &str = "viewer-close";

impl State {
    /// Opens the viewer on `viewer`. Nothing opens over another modal.
    pub(super) fn open_viewer(&mut self, viewer: ImageViewer, tx: &mut Tx) {
        if self.begin_modal().is_none() {
            return;
        }
        self.viewer = Some(viewer);
        tx.focus(CLOSE_KEY, true);
    }

    /// Closes the viewer; the focus goes back to the image it was opened from.
    fn close_viewer(&mut self, tx: &mut Tx) {
        if let Some(v) = self.viewer.take() {
            tx.focus(format!("preview-open-{}", v.file_id), false);
        }
    }

    /// The open viewer's file (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_file(&self) -> Option<&str> {
        self.viewer.as_ref().map(|v| v.file_id.as_str())
    }
}

/// The viewer over a window of `size`, while one is open.
pub(super) fn view(s: &State, t: &Theme, size: (f32, f32)) -> Option<El> {
    let v = s.viewer.as_ref()?;
    let avail = (size.0 - 2.0 * STAGE_PAD, size.1 - BAR_H - 2.0 * STAGE_PAD);
    let (w, h) = v.fitted(avail);
    let mut image = el().key("viewer-image").w(w).h(h).radius(z(4.0)).center();
    // The inline preview stands in while the full image loads.
    let shown = s
        .image(&v.key)
        .or_else(|| v.placeholder.as_ref().and_then(|k| s.image(k)));
    image = match shown {
        Some(img) => image.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None => image.fill(t.pane_bg_raised),
    };
    if s.image_failed(&v.key) {
        image = image.child(
            text("Could not load the full image")
                .font(TextStyle::new(SECONDARY_FONT, 600.0))
                .color(Color::WHITE)
                .px(z(10.0))
                .py(z(6.0))
                .radius(z(6.0))
                .fill(overlay_button_fill()),
        );
    }
    let who = col()
        .grow(1.0)
        .shrink()
        .child(
            text(v.sender.clone())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(Color::WHITE)
                .truncate(),
        )
        .child(
            text(v.name.clone())
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(Color::srgba(0xffffffb3))
                .truncate(),
        );
    let bar = row()
        .key("viewer-bar")
        .w_full()
        .h(BAR_H)
        .px(BAR_PAD)
        .gap(BAR_GAP)
        .center_y()
        .child(who)
        .child(spacer())
        .child(overlay_download(
            s,
            "viewer-download".into(),
            &v.channel,
            &v.ts,
            &v.file_id,
        ))
        .child(overlay_button(
            CLOSE_KEY.into(),
            "Close",
            &icons::CLOSE,
            Some(|s: &mut State, tx: &mut Tx| s.close_viewer(tx)),
        ));
    let layer = col()
        .key("viewer")
        .role("dialog")
        .label(format!("Image {}", v.name))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(overlay_dark())
        .child(bar)
        .child(col().w_full().grow(1.0).min_h(0.0).center().child(image));
    Some(appear_now(
        layer.modal_tx(true, |s: &mut State, tx: &mut Tx| s.close_viewer(tx)),
    ))
}
