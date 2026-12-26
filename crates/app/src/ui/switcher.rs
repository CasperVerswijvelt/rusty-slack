//! Fade-through content swap: the old content fades out over the first half of the swap, the new
//! one fades in over the second half, and the size eases over the whole swap.

use super::{icons, motion::Motion};
use rune::{El, Transition, col, icon};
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
    slot.child(fading(id, content))
}

/// As [`fade_through`] for content that fills a pane: the pane's size is the slot's, so nothing
/// eases it and a drag of the pane's edge follows the pointer.
pub(super) fn fade_through_pane(id: impl Into<String>, content: El) -> El {
    col().child(fading(id.into(), content))
}

/// A row of a list that comes and goes: it fades as a swap does. The list around it takes
/// `frame_motion` to ease what follows, and `mount_whole` to open with its rows.
pub(super) fn listed(id: impl Into<String>, content: El) -> El {
    fading(id.into(), content)
}

fn fading(id: String, content: El) -> El {
    content
        .key(id)
        .transition(Transition::opacity())
        .transition_opacity_motion(
            Motion::fade(HALF, Duration::ZERO),
            Motion::fade(HALF, Duration::ZERO),
        )
        .enter_delay(Motion::fade_of(HALF).as_secs_f32())
}

/// `content` that another layer covers while `away`: it stays laid out, out of sight and
/// reach, and fades back in as the second half of a swap.
pub(super) fn covered(content: El, away: bool) -> El {
    let (to, delay) = match away {
        true => (0.0, Duration::ZERO),
        false => (1.0, Motion::fade_of(HALF)),
    };
    let content = content
        .opacity(to)
        .opacity_motion(Motion::fade(HALF, delay));
    if away { content.inert() } else { content }
}

/// Rows that fold shut beneath their header: laid out at an eased height and clipped to it, so
/// what follows glides and nothing is drawn over it. Shut, they are out of reach. Only a change
/// of `open` eases; a fold that mounts is whole at once. So it is there before it turns, with its
/// rows until it has closed (`folds.rs`).
pub(super) fn fold(key: impl Into<String>, open: bool, content: El) -> El {
    let e = col()
        .key(key.into())
        .w_full()
        .animated_height_auto(open, Motion::size(Motion::MEDIUM))
        .child(content);
    if open { e } else { e.inert() }
}

/// The disclosure caret: down when open, turned over `SHORT` to point right when shut.
pub(super) fn caret(size: f32, shut: bool) -> El {
    let turn = if shut {
        -std::f32::consts::FRAC_PI_2
    } else {
        0.0
    };
    icon(&icons::CHEVRON_DOWN, size)
        .rotate(turn)
        .rotate_motion(Motion::size(Motion::SHORT))
}

/// A deliberate instant swap: the new content, and everything in it, shows whole the frame the id
/// changes, and the old content is gone at once. Later changes inside it animate as usual. The
/// returned element is new with the id too, so a `frame_motion` on it does not ease from the old
/// content's size.
pub(super) fn instant(id: impl Into<String>, content: El) -> El {
    let id = id.into();
    // Without a transition of its own the leaving element would let what is inside it fade.
    let outer = col()
        .key(format!("{id}-swap"))
        .transition(Transition::none());
    outer.child(content.key(id).transition(Transition::none()).mount_whole())
}

/// Two pictures in one place: the old one fades out as the new one fades in, both over `SHORT`,
/// so something is drawn at every frame. The caller places both, and mounts the first whole.
pub(super) fn cross_fade(id: impl Into<String>, content: El) -> El {
    content
        .key(id.into())
        .transition(Transition::opacity())
        .transition_opacity_motion(
            Motion::fade(Motion::SHORT, Duration::ZERO),
            Motion::fade(Motion::SHORT, Duration::ZERO),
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
