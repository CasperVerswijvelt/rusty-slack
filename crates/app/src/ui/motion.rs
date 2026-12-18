//! Motion tokens: the one place durations and curves live. Rules in `docs/motion.md`.
//!
//! Every duration the UI uses goes through [`Motion::fade_of`] or [`Motion::move_of`], so Reduce Motion
//! (the macOS setting) is honoured in one place. A test forbids duration literals elsewhere.

use rune::{Anim, Curve, Cx, Easing};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static REDUCED: AtomicBool = AtomicBool::new(false);

pub struct Motion;

impl Motion {
    /// No animation, but still through the animation path (1 microsecond).
    pub const INSTANT: Duration = Duration::from_micros(1);
    /// Icons, menus.
    pub const SHORT: Duration = Duration::from_millis(150);
    /// Content swaps and size changes.
    pub const MEDIUM: Duration = Duration::from_millis(250);
    /// Half of `MEDIUM`: one leg of a fade-through swap.
    pub const HALF_MEDIUM: Duration = Duration::from_micros(125_000);
    /// Hero movement.
    pub const MOVE: Duration = Duration::from_millis(400);

    /// Swaps and size changes: Material's emphasized curve, the closest single cubic Bezier Rune has
    /// to ease-in-out-cubic-emphasized (which is two segments).
    pub const CURVE: Easing = Easing::cubic(0.2, 0.0, 0.0, 1.0);
    /// Opacity changes.
    pub const FADE: Easing = Easing::EASE_IN_OUT;
    /// Hero movement: ease-in-out cubic.
    pub const MOVE_CURVE: Easing = Easing::cubic(0.65, 0.0, 0.35, 1.0);
    /// Following the pointer or a drag.
    pub const FOLLOW: Easing = Easing::EASE_OUT;

    /// Reads the macOS Reduce Motion setting; call once at the top of the root view.
    pub fn sync<S: 'static>(cx: &Cx<S>) {
        REDUCED.store(cx.system_reduced_motion(), Ordering::Relaxed);
    }

    pub fn reduced() -> bool {
        REDUCED.load(Ordering::Relaxed)
    }

    /// A fade keeps its duration under Reduce Motion.
    pub fn fade_of(d: Duration) -> Duration {
        d
    }

    /// Movement and size changes jump to their end under Reduce Motion.
    pub fn move_of(d: Duration) -> Duration {
        if Self::reduced() { Self::INSTANT } else { d }
    }

    /// An opacity change over `d`, delayed by `delay`. Keeps its duration under Reduce Motion.
    pub fn fade(d: Duration, delay: Duration) -> Anim {
        let mut a = Anim::new(Curve::tween(Self::fade_of(d).as_secs_f32(), Self::FADE));
        a.delay = delay.as_secs_f32();
        a.preserve_reduced_easing = true;
        a
    }

    /// A size change over `d` on [`Motion::CURVE`].
    pub fn size(d: Duration) -> Anim {
        Anim::new(Curve::tween(Self::move_of(d).as_secs_f32(), Self::CURVE))
    }
}
