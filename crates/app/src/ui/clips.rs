//! Video and audio files in a message: what each phase of a clip draws. The player and what
//! stops it are `clip_player`'s; the texts and numbers are `slack_core::clip`'s. Sizes are the
//! approved look (issue #105). The large view (`clip_large`) takes its bar from here.

use super::{
    ClipPhase, ClipView, Pane, State,
    attachments::IMAGE_RADIUS,
    clickable::clickable,
    clip_player::{fold_key, video_key},
    files::{card_button, fallback_buttons, overlay_button_fill, overlay_dark, overlay_download},
    icons,
    motion::Motion,
    picture::file_title,
    theme::*,
    viewer::{self, bar_hover, glyph_box},
};
use rune::{
    Color, Drag, El, Icon, Key, KeyEvent, Mods, Phase, SurfaceFit, TextStyle, Tx, col, el, icon,
    row, text,
};
use slack_core::clip::{
    ClipLayout, SEEK_STEP, audio_time, control_name, fraction, position_name, seek_at, speed_label,
    time_label, time_of,
};
use slack_core::{ClipKey, ClipRow, FileRow, MessageRow};
use std::time::Duration;

/// The box of a voice clip or audio file, as wide as the file card.
pub(super) const CARD_W: f32 = z(288.0);
pub(super) const CARD_RADIUS: f32 = z(8.0);
pub(super) const CARD_INSET: f32 = z(12.0);
const CARD_GAP: f32 = z(8.0);
pub(super) const PLAY: f32 = z(32.0);
/// The play button over a video.
const BIG_PLAY: f32 = z(44.0);
const WAVE_H: f32 = z(24.0);
const TRACK_H: f32 = z(3.2);
const KNOB: f32 = z(10.0);

/// One bar per height (0 to 1), the first `played` of them in the accent colour.
pub(super) fn bars(heights: &[f32], played: f32, t: &Theme) -> El {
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

/// One clip of a message in one pane.
struct Clip<'a> {
    s: &'a State,
    m: &'a MessageRow,
    f: &'a FileRow,
    t: &'a Theme,
    pane: Pane,
    key: ClipKey,
    view: ClipView,
    /// The player's once it told, else Slack's.
    duration: Option<f64>,
    /// In the large view.
    large: bool,
}

/// File `f`, a clip, as the items it adds to its message.
pub(super) fn clip(
    s: &State,
    m: &MessageRow,
    f: &FileRow,
    c: &ClipRow,
    t: &Theme,
    pane: Pane,
) -> Vec<El> {
    let clip = new_clip(s, m, f, c, t, pane, false);
    match c.layout() {
        ClipLayout::Video => clip.video(c),
        layout => vec![clip.audio(&layout)],
    }
}

/// The large view's bar of video `f`, where rotate and zoom sit for a picture.
pub(super) fn large_bar(
    s: &State,
    m: &MessageRow,
    f: &FileRow,
    c: &ClipRow,
    t: &Theme,
    pane: Pane,
) -> El {
    let clip = new_clip(s, m, f, c, t, pane, true);
    clip.hiding(col().key(clip.id("controls")))
        .h_full()
        .px(2.0)
        .radius(z(6.0))
        .border(1.0, Color::srgba(0xffffff2e))
        .justify_center()
        .child(clip.bar())
}

fn new_clip<'a>(
    s: &'a State,
    m: &'a MessageRow,
    f: &'a FileRow,
    c: &ClipRow,
    t: &'a Theme,
    pane: Pane,
    large: bool,
) -> Clip<'a> {
    // A thread whose rows are still loading has no channel of its own: the open one is it.
    let channel = s.pane_channel(pane).or(s.view_state().selected.as_deref());
    let key = ClipKey {
        channel: channel.unwrap_or_default().to_string(),
        ts: m.ts.clone(),
        file_id: f.id.clone(),
    };
    let view = s.clip_view(pane, &key);
    let duration = view.duration.or(c.duration);
    Clip {
        s,
        m,
        f,
        t,
        pane,
        key,
        view,
        duration,
        large,
    }
}

impl Clip<'_> {
    /// Runs `f` with this clip's pane and key when pressed.
    fn act(&self, f: fn(&mut State, Pane, &ClipKey)) -> impl Fn(&mut State) + 'static + use<> {
        let (pane, key) = (self.pane, self.key.clone());
        move |s: &mut State| f(s, pane, &key)
    }

    /// The key of this clip's control `part`, its own in each pane and in the large view.
    fn id(&self, part: &str) -> String {
        video_key(self.large, self.pane, part, &self.f.id)
    }

    fn toggle(&self) -> impl Fn(&mut State) + 'static + use<> {
        self.act(State::toggle_clip)
    }

    /// "Play bench-run.mp4", or Pause or Stop loading, and its glyph.
    fn play_parts(&self) -> (String, &'static Icon) {
        let (verb, glyph) = match self.view.phase {
            ClipPhase::Playing => ("Pause", &icons::PAUSE),
            ClipPhase::Loading => ("Stop loading", &icons::SPINNER),
            _ => ("Play", &icons::PLAY),
        };
        (format!("{verb} {}", self.f.name), glyph)
    }

    /// The round play button. While the file loads it shows the ring, and a press stops the
    /// load.
    fn play_button(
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
    fn playing_button(&self, b: El, label: String, hover: Color) -> El {
        let (tip, hover) = match self.view.phase {
            ClipPhase::Loading => ("Stop loading".to_string(), Color::TRANSPARENT),
            _ => (label, hover),
        };
        clickable(b.help(tip), hover, Some(self.act(State::press_clip)))
    }

    /// A glyph button of the bar, named for this clip.
    fn glyph_control<M>(
        &self,
        part: &str,
        tip: &str,
        glyph: &'static Icon,
        action: Option<impl rune::IntoPressHandler<M>>,
    ) -> El {
        let name = control_name(tip, &self.f.name);
        let b = glyph_box(
            &self.id(part),
            &name,
            icon(glyph, z(14.0)).color(Color::WHITE),
        );
        self.tracked(
            clickable(b.help(tip.to_string()), bar_hover(), action),
            self.id(part),
        )
    }

    /// A play button's glyph; the loading ring turns.
    fn glyph(&self, glyph: &'static Icon, size: f32) -> El {
        let e = icon(glyph, size).color(Color::WHITE);
        if self.view.phase == ClipPhase::Loading {
            e.key(self.id("ring")).looping(Motion::spin())
        } else {
            e
        }
    }

    /// Tells the state when this clip's control keyed `control` has the focus, so it can move
    /// when the control goes.
    fn tracked(&self, b: El, control: String) -> El {
        let (pane, key) = (self.pane, self.key.clone());
        b.on_focus_change(move |s: &mut State, focused, tx: &mut Tx| {
            s.clip_control_focus(pane, &key, &control, focused, tx.focus_visible());
        })
    }

    /// The bar's `controls`: while the video plays they show only for the pointer or the
    /// keyboard in the hover group, unless the pointer cannot hover.
    fn hiding(&self, controls: El) -> El {
        let playing = self.view.phase == ClipPhase::Playing;
        let rest = if playing && !self.s.hoverless.get() {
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
    fn slider(&self, visual: El, knob: f32) -> El {
        let position = self.view.position;
        let e = visual
            .key(self.id("seek"))
            .role("slider")
            .label(control_name(
                &position_name(position, self.duration),
                &self.f.name,
            ))
            .range_value(position, 0.0, self.duration.unwrap_or(0.0))
            .range_step(SEEK_STEP)
            .a11y_value(time_label(position));
        let Some(length) = self.duration else {
            return e.disabled(true);
        };
        // A slider takes Space for itself: in the large view it plays or pauses.
        let e = if self.large {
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
        let (pane, key) = (self.pane, self.key.clone());
        let (step_key, limit_key) = (key.clone(), key.clone());
        self.tracked(e, self.id("seek"))
            .focusable(true)
            .cursor(rune::Cursor::Pointer)
            .on_drag(move |s: &mut State, d: &mut Drag, _| {
                if !d.cancelled() {
                    s.drag_clip(pane, &key, seek_at(d.x, d.w, knob, length));
                }
                if d.phase == Phase::Up {
                    s.end_clip_drag();
                }
            })
            .on_step(move |s: &mut State, delta, _| s.step_clip(pane, &step_key, delta > 0))
            .on_step_limit(move |s: &mut State, to_end, _| {
                s.seek_clip(pane, &limit_key, if to_end { length } else { 0.0 })
            })
    }

    /// The position bar: a track, its played part and a knob.
    fn track(&self, rest: Color, done: Color) -> El {
        let played = fraction(self.view.position, self.duration);
        let visual = el()
            .grow(1.0)
            .shrink()
            .min_w(KNOB)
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
        self.slider(visual, KNOB)
    }

    /// The waveform, seekable.
    fn waveform(&self, heights: &[f32]) -> El {
        let played = fraction(self.view.position, self.duration) * heights.len() as f32;
        self.slider(bars(heights, played, self.t), 0.0)
    }

    /// The title line with its fold caret, and unless folded the video.
    fn video(&self, c: &ClipRow) -> Vec<El> {
        let fold = fold_key(&self.m.ts, &self.f.id);
        let title = file_title(self.s, self.pane, &fold, &self.f.name, self.t);
        if self.s.is_folded(&fold, self.pane) {
            return vec![title];
        }
        vec![title, self.picture(c)]
    }

    /// The video in a picture's box: the poster, the frames over it, and what the phase puts on
    /// top.
    fn picture(&self, c: &ClipRow) -> El {
        let (w, h) = c.video_box();
        let (w, h) = (w as f32, h as f32);
        // A box wider or taller than the video shows it whole, on a dark ground.
        let fit = if c.padded() {
            SurfaceFit::Fit
        } else {
            SurfaceFit::Fill
        };
        let full = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        let poster = || {
            let e = full().radius(IMAGE_RADIUS);
            match &c.poster {
                None => e.fill(overlay_dark()),
                Some(p) => match self.s.image(&p.key) {
                    Some(img) => e.pixels_fit(img.pixels(), fit),
                    None => e.fill(self.t.pane_bg_raised),
                },
            }
        };
        let large = self.s.viewer_shows(self.pane, &self.f.id);
        let mut frame = full().radius(IMAGE_RADIUS);
        if c.padded() {
            frame = frame.fill(overlay_dark());
        }
        frame = frame.child(poster());
        // Its own element over the poster: it leaves while the video is large, so the large one
        // flies out of its place and back.
        if !large {
            let mut flight = full()
                .key(self.id("flight"))
                .matched(viewer::matched_id(self.pane, &self.f.id))
                .matched_motion(Motion::viewer_flight())
                .radius(IMAGE_RADIUS)
                .child(poster());
            // Draws nothing until its first frame, so the poster shows till then.
            if let Some(player) = &self.view.player {
                flight = flight.child(
                    full()
                        .key(self.id("surface"))
                        .radius(IMAGE_RADIUS)
                        .video(player, fit),
                );
            }
            frame = frame.child(flight);
        }
        let edge = full().key(format!("clip-edge-{}", self.f.id));
        let frame = frame.child(edge.radius(IMAGE_RADIUS).border(1.0, self.t.preview_edge));
        let cant = self.view.phase == ClipPhase::CantPlay;
        let frame = if cant {
            frame
        } else {
            // A second way to press Play or Pause, for the pointer only.
            clickable(
                frame.key(format!("clip-frame-{}", self.f.id)),
                Color::TRANSPARENT,
                Some(self.toggle()),
            )
            .focusable(false)
            .a11y_hidden()
        };
        let b = el()
            .key(format!("preview-{}", self.f.id))
            .size(z(w), z(h))
            .aspect_fit(w / h.max(1.0))
            .max_w(z(w))
            .max_h(z(h))
            .hover_group()
            .mt(z(4.0))
            .child(frame);
        match self.view.phase {
            // While large the row keeps the poster alone.
            _ if large => b,
            ClipPhase::Idle | ClipPhase::Loading => b
                .child(
                    row()
                        .key(format!("clip-middle-{}", self.f.id))
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .center()
                        .child(self.tracked(
                            self.play_button(
                                BIG_PLAY,
                                z(20.0),
                                overlay_button_fill(),
                                Color::srgba(0xffffff1f),
                                self.id("big"),
                            ),
                            self.id("big"),
                        )),
                )
                .children(self.duration.map(|d| {
                    row()
                        .key(format!("clip-length-{}", self.f.id))
                        .pin(Some(z(8.0)), None, None, Some(z(8.0)))
                        .px(z(6.0))
                        .py(z(2.0))
                        .radius(z(4.0))
                        .fill(overlay_button_fill())
                        .child(time_text(time_label(d), Color::WHITE))
                }))
                .child(self.download("preview-download", z(8.0))),
            ClipPhase::Playing | ClipPhase::Paused => b
                .child(
                    self.hiding(col().key(self.id("controls")))
                        .pin(Some(z(6.0)), None, Some(z(6.0)), Some(z(6.0)))
                        .px(z(2.0))
                        .radius(z(6.0))
                        .fill(overlay_button_fill())
                        // A press on the bar, or on a disabled control in it, is not one on the
                        // video.
                        .on_drag(|_: &mut State, _, _| {})
                        .child(self.bar()),
                )
                .child(self.download("preview-download", z(8.0))),
            // The buttons are the file card's, in the dark theme over the dimmed poster.
            ClipPhase::CantPlay => b.child(
                col()
                    .key(format!("clip-cant-{}", self.f.id))
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .radius(IMAGE_RADIUS)
                    .fill(Color::srgba(0x000000b3))
                    .center()
                    .gap(z(8.0))
                    .px(z(8.0))
                    .child(
                        text("Can't play this here")
                            .font(TextStyle::new(BODY_FONT, 700.0))
                            .color(Color::WHITE),
                    )
                    .child(fallback_buttons(
                        self.s,
                        self.m,
                        self.f,
                        &Theme::new(true),
                        self.pane,
                    )),
            ),
        }
    }

    /// A video's controls: play or pause, time, position, sound and open large.
    fn bar(&self) -> El {
        let (label, glyph) = self.play_parts();
        let (sound, sound_glyph) = if self.view.muted {
            ("Turn sound on", &icons::SOUND_OFF)
        } else {
            ("Turn sound off", &icons::SOUND)
        };
        let play = glyph_box(&self.id("play"), &label, self.glyph(glyph, z(14.0)));
        let play = self.tracked(
            self.playing_button(play, label, bar_hover()),
            self.id("play"),
        );
        let time = if self.large {
            time_of(self.view.position, self.duration)
        } else {
            time_label(self.view.position)
        };
        let (pane, key) = (self.pane, self.key.clone());
        // The large view is what it opens.
        let open = (!self.large).then(|| {
            self.glyph_control(
                "large",
                "Open large",
                &icons::EXPAND,
                Some(move |s: &mut State, tx: &mut Tx| s.open_clip(pane, &key, tx)),
            )
        });
        row()
            .key(self.id("bar"))
            .gap(z(4.0))
            .center_y()
            .child(play)
            .child(time_text(time, Color::WHITE))
            .child(el().w(z(2.0)))
            .child(self.track(Color::srgba(0xffffff59), Color::WHITE))
            .child(el().w(z(2.0)))
            .child(self.glyph_control(
                "sound",
                sound,
                sound_glyph,
                Some(self.act(State::toggle_clip_sound)),
            ))
            .children(open)
    }

    /// The dark download button, shown while the pointer is on the clip.
    fn download(&self, key: &str, top: f32) -> El {
        row()
            .pin(None, Some(top), Some(z(8.0)), None)
            .group_opacity(0.0, 1.0)
            .group_motion(
                Motion::fade(Motion::INSTANT, Duration::ZERO),
                Motion::fade(Motion::SHORT, Duration::ZERO),
            )
            .child(overlay_download(
                self.s,
                format!("{key}-{}", self.f.id),
                &self.key.channel,
                &self.m.ts,
                &self.f.id,
            ))
    }

    /// A voice clip (waveform) or an audio file (name over a position bar), in a card.
    fn audio(&self, layout: &ClipLayout) -> El {
        let (t, id) = (self.t, &self.f.id);
        let card = row()
            .key(format!("file-{id}"))
            .hover_group()
            .w_full()
            .max_w(CARD_W)
            .my(CARD_GAP)
            .px(CARD_INSET)
            .py(CARD_INSET)
            .gap(z(8.0))
            .center_y()
            .radius(CARD_RADIUS)
            .border(HAIRLINE, t.divider);
        let name = || {
            text(self.f.name.clone())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate()
        };
        if self.view.phase == ClipPhase::CantPlay {
            return card.child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(z(6.0))
                    .child(name())
                    .child(
                        text("Can't play this here")
                            .font(TextStyle::new(SECONDARY_FONT, 400.0))
                            .color(t.text_tertiary),
                    )
                    .child(fallback_buttons(self.s, self.m, self.f, t, self.pane)),
            );
        }
        let time = audio_time(layout, self.view.position, self.duration)
            .map(|at| time_text(at, t.text_tertiary));
        let middle = match layout {
            ClipLayout::Waveform(bars) => row()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(z(8.0))
                .center_y()
                .child(self.waveform(bars))
                .children(time),
            _ => col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(z(4.0))
                .child(name())
                .child(
                    row()
                        .gap(z(8.0))
                        .center_y()
                        .child(self.track(t.divider, t.accent_blue))
                        .children(time),
                ),
        };
        let speed = speed_label(self.view.speed);
        card.child(self.tracked(
            self.play_button(
                PLAY,
                z(16.0),
                t.accent_blue,
                t.hover_accent,
                self.id("play"),
            ),
            self.id("play"),
        ))
        .child(middle)
        .child(
            self.tracked(
                card_button(
                    self.id("speed"),
                    &speed,
                    t,
                    Some(self.act(State::next_clip_speed)),
                )
                .label(control_name(&format!("Speed {speed}"), &self.f.name)),
                self.id("speed"),
            ),
        )
        // On the card's top edge, clear of the speed button.
        .child(self.download("clip-save", -z(20.0)))
    }
}

/// A plain Space press.
pub(super) fn is_space(ev: &KeyEvent) -> bool {
    ev.mods == Mods::NONE && matches!(&ev.key, Key::Text(k) if k == " ")
}

fn time_text(s: String, color: Color) -> El {
    text(s)
        .font(TextStyle::new(SECONDARY_FONT, 600.0))
        .color(color)
        .nowrap()
}
