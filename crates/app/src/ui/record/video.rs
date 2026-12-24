//! The camera's picture while a video clip is recorded, with its controls over it.

use super::super::{State, attachments::IMAGE_RADIUS, clips, files::overlay_button_fill, theme::*};
use super::{bin, mark, red_dot, stop, time};
use rune::{Color, El, SurfaceFit, el, row};
use slack_core::record::RecordView;

const RATIO: f32 = 16.0 / 9.0;
const BAR_INSET: f32 = z(6.0);
const BAR_PAD: f32 = z(2.0);
const BAR_PAD_L: f32 = z(10.0);
const BAR_RADIUS: f32 = z(6.0);
const BAR_GAP: f32 = z(6.0);

/// From the right end of the bar to the middle of the bin, in heights of the bar.
pub(in crate::ui) const BIN_FROM_RIGHT: f32 =
    (BAR_PAD + 1.5 * clips::PLAY + BAR_GAP) / (2.0 * BAR_PAD + clips::PLAY);

/// The camera box: 16:9, the last picture once it stopped.
pub(super) fn camera(s: &State, t: &Theme, (pre, composer): (&str, &str), view: &RecordView) -> El {
    let picture = s.camera_picture(&view.id).map(|surface| {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .role("img")
            .label("Camera preview")
            .native_surface(surface, SurfaceFit::Fill)
    });
    let bar = row()
        .key(format!("{pre}record-bar"))
        .pin(Some(BAR_INSET), None, Some(BAR_INSET), Some(BAR_INSET))
        .pl(BAR_PAD_L)
        .pr(BAR_PAD)
        .py(BAR_PAD)
        .gap(BAR_GAP)
        .center_y()
        .radius(BAR_RADIUS)
        .fill(overlay_button_fill())
        .child(mark(view))
        .child(red_dot(t))
        .child(time(&view.time, Color::WHITE))
        .child(el().grow(1.0))
        .child(bin(
            (pre, composer),
            view,
            Color::WHITE,
            Color::srgba(0xffffff1f),
        ))
        .child(stop(t, (pre, composer), view));
    el().key(format!("{pre}record-camera"))
        .role("group")
        .label(view.label.clone())
        .aspect_fit(RATIO)
        .max_w(clips::CARD_W)
        .max_h(clips::CARD_W / RATIO)
        .radius(IMAGE_RADIUS)
        .clip_rounded(IMAGE_RADIUS)
        // Until the first picture.
        .fill(Color::srgba(0x3b4252ff))
        .children(picture)
        .child(bar)
}
