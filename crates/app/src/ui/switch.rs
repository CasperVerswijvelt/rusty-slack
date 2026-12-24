//! The on and off switch's track and knob, shared by Preferences and the side lists. The knob
//! slides over `SHORT` when the commit that moves it is animated.

use super::motion::Motion;
use rune::{Color, El, el, row, spacer};

const PAD: f32 = 2.0;

/// The switch keyed `id`: a `w` by `h` track, `fill` behind the knob.
pub(super) fn track(id: &str, on: bool, (w, h): (f32, f32), fill: Color) -> El {
    let side = h - 2.0 * PAD;
    let knob = el()
        .key(format!("{id}-knob"))
        .size(side, side)
        .radius(side / 2.0)
        .fill(Color::WHITE)
        .frame_motion(Motion::size(Motion::SHORT));
    let track = row()
        .w(w)
        .h(h)
        .px(PAD)
        .radius(h / 2.0)
        .center_y()
        .fill(fill);
    if on {
        track.child(spacer()).child(knob)
    } else {
        track.child(knob).child(spacer())
    }
}
