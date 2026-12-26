//! A video clip in the message box: the camera's picture while it is recorded, then its preview,
//! each with its controls over it.

use super::super::{
    ClipPhase, ClipSource, Pane, State,
    attachments::IMAGE_RADIUS,
    clickable::clickable,
    clips,
    files::{overlay_button_fill, overlay_dark},
    theme::*,
    viewer::dark_ring,
};
use super::{bin, mark, red_dot, stop, time};
use rune::{Color, El, SurfaceFit, TextStyle, el, row, text};
use slack_core::clip::time_label;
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
        .child(dark_ring(
            bin(
                (pre, composer),
                view,
                Color::WHITE,
                Color::srgba(0xffffff1f),
            ),
            clips::PLAY / 2.0,
            t,
        ))
        .child(dark_ring(
            stop(t, (pre, composer), view),
            clips::PLAY / 2.0,
            t,
        ));
    shell(format!("{pre}record-camera"), view)
        // Until the first picture.
        .fill(Color::srgba(0x3b4252ff))
        .children(picture)
        .child(bar)
}

/// The box of a video: 16:9, as wide as a clip's.
fn shell(key: String, view: &RecordView) -> El {
    el().key(key)
        .role("group")
        .label(view.label.clone())
        .aspect_fit(RATIO)
        .max_w(clips::CARD_W)
        .max_h(clips::CARD_W / RATIO)
        .radius(IMAGE_RADIUS)
        .clip_rounded(IMAGE_RADIUS)
}

/// The finished video: its first frame and the big play button, then the frames and the control
/// bar. The bin is at the bottom right in every state.
pub(super) fn preview(
    s: &State,
    t: &Theme,
    (pane, composer): (Pane, &str),
    view: &RecordView,
    playable: bool,
) -> El {
    let pre = pane.prefix();
    let source = ClipSource::Recording(view.id.clone());
    let name = view.name.to_string();
    let clip = clips::Transport::new(s, t, pane, source, name, view.duration).enabled(playable);
    let cant = s.recording_cant_play(&view.id) || clip.view.phase == ClipPhase::CantPlay;
    let nothing = cant || s.recording_has_no_file(&view.id);
    let under_way = matches!(clip.view.phase, ClipPhase::Playing | ClipPhase::Paused);
    let full = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
    let video = |part: &str, player| {
        full()
            .key(clip.id(part))
            .radius(IMAGE_RADIUS)
            .video(player, SurfaceFit::Fit)
    };
    let poster = s.recording_poster(&view.id);
    let mut b = shell(format!("{pre}record-card"), view)
        // Takes the focus where Play cannot.
        .focusable(nothing || clip.press().is_none())
        .hover_group()
        .fill(overlay_dark())
        .children(poster.as_ref().map(|p| video("poster", p)))
        // Draws nothing until its first frame, so the poster shows till then.
        .children(clip.view.player.as_ref().map(|p| video("surface", p)));
    if cant {
        b = b.child(
            full().child(
                row().w_full().h_full().center().child(
                    text("Can't play this here")
                        .font(TextStyle::new(BODY_FONT, 700.0))
                        .color(Color::WHITE),
                ),
            ),
        );
    } else if !nothing {
        // A second way to press Play or Pause, for the pointer only.
        let frame = full().key(format!("{pre}record-frame"));
        b = b.child(
            clickable(frame, Color::TRANSPARENT, clip.press())
                .focusable(false)
                .a11y_hidden(),
        );
    }
    if !nothing && !under_way {
        b = b.child(
            row()
                .key(format!("{pre}record-middle"))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(clip.big_play().press_on_return()),
        );
    }
    let bin = bin(
        (pre, composer),
        view,
        Color::WHITE,
        Color::srgba(0xffffff1f),
    );
    let bin = dark_ring(bin, clips::PLAY / 2.0, t);
    let strip = row()
        .key(format!("{pre}record-controls"))
        .pin(Some(BAR_INSET), None, Some(BAR_INSET), Some(BAR_INSET))
        .items_end()
        .radius(BAR_RADIUS);
    // The bin is one element in every state, so it keeps the keyboard's focus: the bar of a
    // video under way leaves its place free.
    let barred = under_way && !nothing;
    let right = if barred {
        BAR_INSET + BAR_PAD
    } else {
        BAR_INSET
    };
    let corner = row()
        .key(format!("{pre}record-corner"))
        .pin(None, None, Some(right), Some(BAR_INSET))
        .radius(BAR_RADIUS)
        .child(bin);
    if barred {
        let strip = strip
            .px(BAR_PAD)
            .fill(overlay_button_fill())
            // A press on the bar is not one on the video.
            .on_drag(|_: &mut State, _, _| {});
        let room = el().size(clips::PLAY, clips::PLAY).shrink_by(0.0);
        let controls = clip.bar(Some(room));
        return b
            .child(clip.hiding(strip.child(controls.grow(1.0))))
            .child(clip.hiding(corner));
    }
    let length = clip.duration.map(|d| {
        row()
            .px(BAR_PAD_L)
            .py(BAR_PAD)
            .radius(BAR_RADIUS)
            .fill(overlay_button_fill())
            .child(time(&time_label(d), Color::WHITE))
    });
    b.child(strip.children(length))
        .child(clip.hiding(corner.fill(overlay_button_fill())))
}
