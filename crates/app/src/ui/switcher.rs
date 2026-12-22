//! Fade-through content swap: the old content fades out over the first half of the swap, the new
//! one fades in over the second half, and the size eases over the whole swap.

use super::motion::Motion;
use rune::{El, Transition, col};
use std::time::Duration;

const HALF: Duration = Motion::HALF_MEDIUM;

/// Wraps `content` so that a change of `id` fades through. The content's root takes the key `id`.
/// The caller sizes the returned element (and gives anything that resizes with the content,
/// such as a button around it, `frame_motion(Motion::size(Motion::MEDIUM))`).
pub(super) fn fade_through(id: impl Into<String>, content: El) -> El {
    fade_through_slot(Some((id.into(), content)))
}

/// A slot that can also be empty: content appearing or disappearing fades like a swap.
pub(super) fn fade_through_slot(content: Option<(String, El)>) -> El {
    let slot = col().frame_motion(Motion::size(Motion::MEDIUM));
    let Some((id, content)) = content else {
        return slot;
    };
    slot.child(
        content
            .key(id)
            .transition(Transition::opacity())
            .transition_opacity_motion(
                Motion::fade(HALF, Duration::ZERO),
                Motion::fade(HALF, Duration::ZERO),
            )
            .enter_delay(Motion::fade_of(HALF).as_secs_f32()),
    )
}

/// A deliberate instant swap: the new content, and everything in it, shows whole the frame the id
/// changes, and the old content is gone at once. Later changes inside it animate as usual.
pub(super) fn instant(id: impl Into<String>, content: El) -> El {
    col().child(
        content
            .key(id.into())
            .transition(Transition::none())
            .mount_whole(),
    )
}

/// A menu, tooltip or modal layer: it shows at once and fades out over `Motion::SHORT`.
pub(super) fn appear_now(content: El) -> El {
    content
        .transition(Transition::opacity())
        .transition_opacity_motion(
            Motion::fade(Motion::INSTANT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
        )
}

/// The image viewer's layer: it fades in and out over `Motion::VIEWER`, as the image flies.
pub(super) fn viewer_layer(content: El) -> El {
    content
        .transition(Transition::opacity())
        .transition_opacity_motion(
            Motion::fade(Motion::VIEWER, Duration::ZERO),
            Motion::fade(Motion::VIEWER, Duration::ZERO),
        )
}

/// A pill that fades in and out over `Motion::SHORT` (a toast).
pub(super) fn fade_in_out(content: El) -> El {
    content
        .transition(Transition::opacity())
        .transition_opacity_motion(
            Motion::fade(Motion::SHORT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
        )
}

/// The scrim of a dialog: it fades in and out over `Motion::SHORT`. The exit plays before the
/// layer leaves the tree.
pub(super) fn dialog_scrim(content: El) -> El {
    content
        .transition(Transition::opacity())
        .transition_opacity_motion(
            Motion::fade(Motion::SHORT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
        )
}

/// The backdrop of a panel whose content must not move: the same scale and fade as
/// [`dialog_panel`], on a layer under the content, which only fades (`fade_in_out`).
pub(super) fn dialog_backdrop(content: El) -> El {
    dialog_panel(content)
}

/// The panel of a dialog: a small scale from `Motion::DIALOG_SCALE` plus a fade over
/// `Motion::SHORT`, in and out.
pub(super) fn dialog_panel(content: El) -> El {
    content
        .transition(Transition::scale(Motion::DIALOG_SCALE).springs(Motion::dialog_springs()))
        .transition_opacity_motion(
            Motion::fade(Motion::SHORT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
        )
}
