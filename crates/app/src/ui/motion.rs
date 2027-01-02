//! Motion tokens: the one place durations and curves live. Rules in `docs/motion.md`.
//!
//! Every duration the UI uses goes through [`Motion::fade_of`] or [`Motion::move_of`], so Reduce Motion
//! (the system's setting or ours) is honoured in one place. A test forbids duration literals elsewhere.

use rune::{Anim, Curve, Cx, Easing, LoopSpec, Spring, SpringPair};
use rune_kit::shell::PaneMotion;
use std::cell::Cell;
use std::time::Duration;

// Per thread, as a view is built and handled on one: tests of one process run side by side, and a
// neighbour's setting would swap what is on screen halfway through.
thread_local! {
    static REDUCED: Cell<bool> = const { Cell::new(false) };
    static SYSTEM_REDUCED: Cell<bool> = const { Cell::new(false) };
}

pub struct Motion;

impl Motion {
    /// No animation, but still through the animation path (1 microsecond).
    pub const INSTANT: Duration = Duration::from_micros(1);
    /// Hover, icons, fade-out of menus and tooltips.
    pub const SHORT: Duration = Duration::from_millis(150);
    /// Content swaps and size changes.
    pub const MEDIUM: Duration = Duration::from_millis(250);
    /// Half of `MEDIUM`: one leg of a fade-through swap.
    pub const HALF_MEDIUM: Duration = Duration::from_micros(125_000);

    /// Not motion: how long the pointer rests on a control before its tooltip shows, and how long
    /// after one hides the next shows at once (moving along a toolbar).
    pub const TOOLTIP_DELAY: Duration = Duration::from_millis(400);
    pub const TOOLTIP_SKIP: Duration = Duration::from_millis(300);
    /// A tooltip shows at once (Rune's 0 enter); it only fades out.
    pub const TOOLTIP_ENTER: Duration = Duration::ZERO;
    /// A tooltip does not grow or shrink while it fades: a scale of 1.
    pub const TOOLTIP_SCALE: f32 = 1.0;

    /// Not motion: the bound on a hung `--snap --settle`, which otherwise ends as soon as the
    /// avatars, previews and loads are in. It covers the waiting of all frames together, and at
    /// the limit the capture fails (`main.rs`). Far above any real wait: a debug build on a busy
    /// machine has taken over 10 s to load #firehose.
    pub const SNAP_SETTLE: Duration = Duration::from_secs(90);

    /// Not motion: how long the highlighted message of a jump keeps its tint before it fades
    /// (`Motion::flash` delays by it). A hold like `SNAP_SETTLE`, not a duration of movement.
    pub const HIGHLIGHT_HOLD: Duration = Duration::from_secs(2);

    /// Not motion: how long a pane opening and the swap of its content take to land (`MEDIUM`
    /// plus one leg of the swap). A tint inside them waits that long before its hold starts:
    /// Rune lands an animation in a subtree nobody sees yet.
    pub const ENTRANCE: Duration = Self::MEDIUM.saturating_add(Self::HALF_MEDIUM);

    /// Not motion: how long a send takes before its row shows "Sending…", so a quick one does
    /// not flicker.
    pub const SENDING_AFTER: Duration = Duration::from_secs(1);

    /// Not motion: how often a playing clip's position is redrawn.
    pub const CLIP_TICK: Duration = Duration::from_millis(100);

    /// Not motion: how often a recording's level and time are read.
    pub const RECORD_TICK: Duration = Duration::from_millis(100);

    /// A click this soon after another one is a double click (the macOS default).
    pub const DOUBLE_CLICK: Duration = Duration::from_millis(500);

    /// One turn of the loading ring.
    pub const SPIN: Duration = Duration::from_millis(900);

    /// Not motion: how long the quit hook may flush drafts before the app exits.
    pub const QUIT_CLEANUP: Duration = Duration::from_secs(3);
    /// Not motion: a quit by signal that hangs ends here, on a display server that is gone, say.
    /// Longer than the bounded waits of a quit with 8 workspaces. Three flushes (the cleanup hook,
    /// `ui::on_quit` and its second one after a failed send), each 1 s for the core threads
    /// together (the read marks' half second inside) and 2 s per workspace for a busy cache,
    /// then 5 s for a capture: 8 s and 6 s per workspace, 56 s.
    #[cfg(target_os = "linux")]
    pub const QUIT_DEADLINE: Duration = Duration::from_secs(60);
    /// Not motion: how much later the last resort ends a quit by signal.
    #[cfg(target_os = "linux")]
    pub const QUIT_DEADLINE_GRACE: Duration = Duration::from_secs(1);
    /// How often the sound thread looks whether its sound ended, and how long past the sound's
    /// own length it waits for that. Not durations of movement.
    pub const SOUND_POLL: Duration = Duration::from_millis(20);
    pub const SOUND_GRACE: Duration = Duration::from_secs(1);

    /// A dialog's panel grows from this scale while its scrim fades in, and shrinks back to it on
    /// exit. A scale, not a duration: the spring below times it over `SHORT`.
    pub const DIALOG_SCALE: f32 = 0.96;

    /// Swaps and size changes: Material's emphasized curve, the closest single cubic Bezier Rune has
    /// to ease-in-out-cubic-emphasized (which is two segments).
    pub const CURVE: Easing = Easing::cubic(0.2, 0.0, 0.0, 1.0);
    /// Opacity changes.
    pub const FADE: Easing = Easing::EASE_IN_OUT;

    /// The image viewer opening and closing: the image flies between the chat and its fitted
    /// place while the backdrop fades, over one duration on one curve.
    pub const VIEWER: Duration = Duration::from_millis(300);
    pub const VIEWER_CURVE: Easing = Self::CURVE;

    /// Joins the system's Reduce Motion setting with ours (`own`), and tells Rune of ours; call
    /// once at the top of the root view.
    pub fn sync<S: 'static>(cx: &mut Cx<S>, own: bool) {
        let system = cx.system_reduced_motion();
        SYSTEM_REDUCED.set(system);
        REDUCED.set(system || own);
        // Rune starts each commit from the system's value: only ever add to it.
        if own {
            cx.reduced_motion(true);
        }
    }

    /// The system asks for reduced motion, whatever ours says.
    pub fn system_reduced() -> bool {
        SYSTEM_REDUCED.get()
    }

    pub fn reduced() -> bool {
        REDUCED.get()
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

    /// The tint of a jumped-to message fading out over `MEDIUM` after `HIGHLIGHT_HOLD`.
    /// `token` names it for `on_anim_complete`.
    pub fn flash(token: u64) -> Anim {
        let mut a = Self::fade(Self::MEDIUM, Self::HIGHLIGHT_HOLD);
        a.token = token;
        a
    }

    /// A size change over `d` on [`Motion::CURVE`].
    pub fn size(d: Duration) -> Anim {
        Anim::new(Curve::tween(Self::move_of(d).as_secs_f32(), Self::CURVE))
    }

    /// The loading ring turning for as long as it is drawn. Rune holds it still under Reduce
    /// Motion.
    pub fn spin() -> LoopSpec {
        LoopSpec::rotation(Self::SPIN.as_secs_f64())
    }

    /// The viewer image flying between the chat and the viewer.
    pub fn viewer_flight() -> Anim {
        Anim::new(Curve::tween(
            Self::move_of(Self::VIEWER).as_secs_f32(),
            Self::VIEWER_CURVE,
        ))
    }

    /// The panel of a dialog scaling in and out over `SHORT`, no bounce.
    pub fn dialog_springs() -> SpringPair {
        let spring = Spring::new(Self::SHORT.as_secs_f32(), 0.0);
        SpringPair::new(spring, spring)
    }

    /// How a message row's height eases when it changes in an animated commit (an edit box
    /// opening or closing, a message saved or unsaved): a spring with no bounce that settles
    /// over `MEDIUM`. Instant under Reduce Motion. Only the row being edited or just closed, and
    /// those last saved or folded, carry it (`messages.rs`); a commit no input caused, such as opening a channel
    /// or loading history, lands at once.
    pub fn row_growth() -> Spring {
        if Self::reduced() {
            Spring::NONE
        } else {
            Spring::new(Self::MEDIUM.as_secs_f32(), 0.0)
        }
    }

    /// A side pane opening or closing: a spring with no bounce that settles over `MEDIUM`.
    /// A live drag is not a dock change, so it stays instant.
    pub fn pane() -> PaneMotion {
        PaneMotion::new().spring(Spring::new(Self::MEDIUM.as_secs_f32(), 0.0))
    }
}
