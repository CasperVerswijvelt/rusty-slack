//! The controls of what plays: a message's clip, or a composer's recording. Play, the position
//! bar and a video's control bar.

use super::super::{
    ClipPhase, ClipSource, ClipView, Pane, State,
    clickable::clickable,
    clip_player::{Place, Strip, control_key},
    files::overlay_button_fill,
    icons,
    motion::Motion,
    theme::*,
    viewer::{GLYPH_RADIUS, bar_hover, dark_ring, glyph_box},
};
use rune::{Color, Drag, El, Icon, Key, KeyEvent, Mods, Phase, TextStyle, Tx, el, icon, row, text};
use slack_core::clip::{
    SEEK_STEP, control_name, fraction, position_name, seek_at, time_label, time_of,
};
use std::time::Duration;

pub(in crate::ui) const PLAY: f32 = z(32.0);
/// The play button over a video.
const BIG_PLAY: f32 = z(44.0);
const WAVE_H: f32 = z(24.0);
const TRACK_H: f32 = z(3.2);
const KNOB: f32 = z(10.0);

/// One bar per height (0 to 1), the first `played` of them in the accent colour.
pub(in crate::ui) fn bars(heights: &[f32], played: f32, t: &Theme) -> El {
    row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(WAVE_H)
        .gap(1.0)
        .center_y()
        .children(heights.iter().enumerate().map(|(i, v)| {
            let done = (i as f32) < played;
            el().grow(1.0)
                .h((WAVE_H * v).max(z(2.0)))
                .radius(1.0)
                .fill(if done { t.accent_blue } else { t.border_strong })
        }))
}

/// The controls of what plays in one pane: a message's clip, or a composer's recording.
pub(in crate::ui) struct Transport<'a> {
    pub(in crate::ui) s: &'a State,
    pub(in crate::ui) t: &'a Theme,
    pub(in crate::ui) pane: Pane,
    pub(in crate::ui) source: ClipSource,
    /// What its controls are called after: "bench-run.mp4", "voice clip".
    pub(in crate::ui) name: String,
    pub(in crate::ui) view: ClipView,
    /// The player's once it told, else the one known before.
    pub(in crate::ui) duration: Option<f64>,
    pub(in crate::ui) place: Place,
    /// Play and seek answer.
    enabled: bool,
}

impl<'a> Transport<'a> {
    /// The controls of `source` in `pane`; `known` is its length before a player told.
    pub(in crate::ui) fn new(
        s: &'a State,
        t: &'a Theme,
        pane: Pane,
        source: ClipSource,
        name: String,
        known: Option<f64>,
    ) -> Transport<'a> {
        let view = s.source_view(pane, &source);
        let duration = view.duration.or(known);
        Transport {
            s,
            t,
            pane,
            source,
            name,
            view,
            duration,
            place: Place::Inline,
            enabled: true,
        }
    }

    /// The controls of the bar, on the clip under way, whatever workspace is active.
    pub(in crate::ui) fn of_bar(s: &'a State, t: &'a Theme, strip: Strip<'_>) -> Transport<'a> {
        Transport {
            s,
            t,
            pane: strip.pane,
            source: strip.source.clone(),
            name: strip.bar.title,
            duration: strip.bar.clip.duration,
            view: strip.bar.clip,
            place: Place::Bar,
            enabled: true,
        }
    }

    fn in_bar(&self) -> bool {
        self.place == Place::Bar
    }

    /// Without it Play and the position bar are off.
    pub(in crate::ui) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The key of control `part`, its own in each pane and place.
    pub(in crate::ui) fn id(&self, part: &str) -> String {
        control_key(self.place, self.pane, &self.source, part)
    }

    /// The press of the play button, `None` while nothing may play.
    pub(in crate::ui) fn press(&self) -> Option<impl Fn(&mut State) + 'static + use<>> {
        let (pane, source) = (self.pane, self.source.clone());
        let free = self.enabled && !self.s.mic_busy();
        let bar = self.in_bar();
        let press = move |s: &mut State| {
            if bar {
                s.press_bar_clip();
            } else {
                s.press_clip(pane, &source);
            }
        };
        free.then_some(press)
    }

    /// "Play bench-run.mp4", or Pause or Stop loading, and its glyph.
    pub(in crate::ui) fn play_parts(&self) -> (String, &'static Icon) {
        let (verb, glyph) = match self.view.phase {
            ClipPhase::Playing => ("Pause", &icons::PAUSE),
            ClipPhase::Loading => ("Stop loading", &icons::SPINNER),
            _ => ("Play", &icons::PLAY),
        };
        (format!("{verb} {}", self.name), glyph)
    }

    /// The round play button. While the file loads it shows the ring, and a press stops the
    /// load.
    pub(in crate::ui) fn play_button(
        &self,
        size: f32,
        glyph_size: f32,
        fill: Color,
        hover: Color,
        key: String,
    ) -> El {
        let (label, glyph) = self.play_parts();
        let b = row()
            .key(key)
            .label(label.clone())
            .size(size, size)
            .radius(size / 2.0)
            .fill(fill)
            .center()
            .child(self.glyph(glyph, glyph_size));
        self.playing_button(b.role("button"), label, hover)
    }

    /// `b` as the button that plays, pauses or, under the ring, stops the load.
    pub(in crate::ui) fn playing_button(&self, b: El, label: String, hover: Color) -> El {
        let (tip, hover) = match self.view.phase {
            ClipPhase::Loading => ("Stop loading".to_string(), Color::TRANSPARENT),
            _ => (label, hover),
        };
        clickable(b.help(tip), hover, self.press())
    }

    /// A play button's glyph; the loading ring turns.
    pub(in crate::ui) fn glyph(&self, glyph: &'static Icon, size: f32) -> El {
        let e = icon(glyph, size).color(Color::WHITE);
        if self.view.phase == ClipPhase::Loading {
            e.key(self.id("ring")).looping(Motion::spin())
        } else {
            e
        }
    }

    /// Tells the state when this clip's control keyed `control` has the focus, so it can move
    /// when the control goes.
    pub(in crate::ui) fn tracked(&self, b: El, control: String) -> El {
        // The bar tracks the focus of all of its own.
        if self.in_bar() {
            return b;
        }
        let (pane, source) = (self.pane, self.source.clone());
        b.on_focus_change(move |s: &mut State, focused, tx: &mut Tx| {
            s.clip_control_focus(pane, &source, &control, focused, tx.focus_visible());
        })
    }

    /// The bar's `controls`: while the video plays they show only for the pointer or the
    /// keyboard in the hover group, unless the pointer cannot hover.
    pub(in crate::ui) fn hiding(&self, controls: El) -> El {
        let playing = self.view.phase == ClipPhase::Playing;
        let rest = if playing && !self.s.frame.hoverless.get() {
            0.0
        } else {
            1.0
        };
        let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
        controls
            .group_opacity(rest, 1.0)
            .group_motion(fade, fade)
            .opacity_motion(fade)
    }

    /// A slider over `visual`, whose knob is `knob` wide: click and drag seek, Left and Right
    /// step. Disabled while the length is unknown.
    pub(in crate::ui) fn slider(&self, visual: El, knob: f32) -> El {
        let position = self.view.position;
        let e = visual
            .key(self.id("seek"))
            .role("slider")
            .label(control_name(
                &position_name(position, self.duration),
                &self.name,
            ))
            .range_value(position, 0.0, self.duration.unwrap_or(0.0))
            .range_step(SEEK_STEP)
            .a11y_value(time_label(position));
        let Some(length) = self.duration.filter(|_| self.enabled) else {
            return e.disabled(true);
        };
        // A slider takes Space for itself: in the large view it plays or pauses.
        let e = if self.place == Place::Viewer {
            e.on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
                let space = is_space(ev);
                if space {
                    s.toggle_large_clip();
                }
                space
            })
        } else {
            e
        };
        let (pane, source) = (self.pane, self.source.clone());
        let (step_source, limit_source) = (source.clone(), source.clone());
        let bar = self.in_bar();
        self.tracked(e, self.id("seek"))
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .on_drag(move |s: &mut State, d: &mut Drag, _| {
                if !d.cancelled() {
                    let to = seek_at(d.x, d.w, knob, length);
                    if bar {
                        s.drag_bar_clip(to);
                    } else {
                        s.drag_clip(pane, &source, to);
                    }
                }
                if d.phase == Phase::Up {
                    s.end_clip_drag();
                }
            })
            .on_step(move |s: &mut State, delta, _| {
                if bar {
                    s.step_bar_clip(delta > 0);
                } else {
                    s.step_source(pane, &step_source, delta > 0);
                }
            })
            .on_step_limit(move |s: &mut State, to_end, _| {
                let to = if to_end { length } else { 0.0 };
                if bar {
                    s.seek_bar_clip(to);
                } else {
                    s.seek_source(pane, &limit_source, to);
                }
            })
    }

    /// The waveform, seekable.
    pub(in crate::ui) fn waveform(&self, heights: &[f32]) -> El {
        let played = fraction(self.view.position, self.duration) * heights.len() as f32;
        self.slider(bars(heights, played, self.t), 0.0)
    }

    /// A glyph button of the bar, named for what it plays.
    pub(in crate::ui) fn glyph_control<M>(
        &self,
        part: &str,
        tip: &str,
        glyph: &'static Icon,
        action: Option<impl rune::IntoPressHandler<M>>,
    ) -> El {
        let name = control_name(tip, &self.name);
        // The bar lies on the pane, a video's controls on the picture.
        let color = if self.in_bar() {
            self.t.text_secondary
        } else {
            Color::WHITE
        };
        let b = glyph_box(&self.id(part), &name, icon(glyph, z(14.0)).color(color))
            .help(tip.to_string());
        let (b, hover) = if self.in_bar() {
            (b, self.t.hover_pane)
        } else {
            (dark_ring(b, GLYPH_RADIUS, self.t), bar_hover())
        };
        self.tracked(clickable(b, hover, action), self.id(part))
    }

    /// The position bar: a track, its played part and a knob.
    pub(in crate::ui) fn track(&self, rest: Color, done: Color) -> El {
        let played = fraction(self.view.position, self.duration);
        // The press area is 24 px high around the KNOB high drawing.
        let room = (24.0 - KNOB) / 2.0;
        let drawn = el()
            .pin(Some(0.0), Some(room), Some(0.0), None)
            .h(KNOB)
            .child(
                el().pin(Some(0.0), Some((KNOB - TRACK_H) / 2.0), Some(0.0), None)
                    .h(TRACK_H)
                    .radius(TRACK_H / 2.0)
                    .fill(rest),
            )
            .child(
                row()
                    .pin(Some(0.0), Some(0.0), Some(0.0), None)
                    .h(KNOB)
                    .center_y()
                    .child(
                        el().grow(played)
                            .h(TRACK_H)
                            .radius(TRACK_H / 2.0)
                            .fill(done),
                    )
                    .child(el().size(KNOB, KNOB).radius(KNOB / 2.0).fill(done))
                    .child(el().grow(1.0 - played)),
            );
        let visual = el()
            .grow(1.0)
            .shrink()
            .min_w(KNOB)
            .h(24.0)
            .my(-room)
            .child(drawn);
        self.slider(visual, KNOB)
    }

    /// A video's controls: play or pause, time, position and sound, then `end`.
    pub(in crate::ui) fn bar(&self, end: Option<El>) -> El {
        let (label, glyph) = self.play_parts();
        let (sound, sound_glyph) = if self.view.muted {
            ("Turn sound on", &icons::SOUND_OFF)
        } else {
            ("Turn sound off", &icons::SOUND)
        };
        let play = glyph_box(&self.id("play"), &label, self.glyph(glyph, z(14.0)));
        let mut play = self.tracked(
            self.playing_button(dark_ring(play, GLYPH_RADIUS, self.t), label, bar_hover()),
            self.id("play"),
        );
        // Enter in the message box sends: here it presses.
        if matches!(self.source, ClipSource::Recording(_)) {
            play = play.press_on_return();
        }
        let time = if self.place == Place::Viewer {
            time_of(self.view.position, self.duration)
        } else {
            time_label(self.view.position)
        };
        let (pane, source) = (self.pane, self.source.clone());
        let mute = move |s: &mut State| s.toggle_source_sound(pane, &source);
        row()
            .key(self.id("bar"))
            .gap(z(4.0))
            .center_y()
            .child(play)
            .child(time_text(time, Color::WHITE))
            .child(el().w(z(2.0)))
            .child(dark_ring(
                self.track(Color::srgba(0xffffff59), Color::WHITE),
                0.0,
                self.t,
            ))
            .child(el().w(z(2.0)))
            .child(self.glyph_control("sound", sound, sound_glyph, Some(mute)))
            .children(end)
    }

    /// The round play button over a video that does not play.
    pub(in crate::ui) fn big_play(&self) -> El {
        let play = self.play_button(
            BIG_PLAY,
            z(20.0),
            overlay_button_fill(),
            Color::srgba(0xffffff1f),
            self.id("big"),
        );
        self.tracked(dark_ring(play, BIG_PLAY / 2.0, self.t), self.id("big"))
    }
}

/// A plain Space press.
pub(in crate::ui) fn is_space(ev: &KeyEvent) -> bool {
    ev.mods == Mods::NONE && matches!(&ev.key, Key::Text(k) if k == " ")
}

pub(in crate::ui) fn time_text(s: String, color: Color) -> El {
    text(s)
        .font(TextStyle::new(SECONDARY_FONT, 600.0))
        .color(color)
        .nowrap()
}
