//! Video and audio files in a message: what each phase of a clip draws. The player and what
//! stops it are `clip_player`'s; the texts and numbers are `slack_core::clip`'s. Sizes are the
//! approved look (issue #105).

use super::{
    ClipPhase, ClipView, Pane, State,
    attachments::IMAGE_RADIUS,
    clickable::{DISABLED, clickable},
    clip_player::fold_key,
    files::{card_button, fallback_buttons, overlay_button_fill, overlay_dark, overlay_download},
    icons,
    motion::Motion,
    picture::file_title,
    theme::*,
    viewer::glyph_button,
};
use rune::{Color, El, Icon, SurfaceFit, TextStyle, col, el, icon, row, text};
use slack_core::clip::{
    ClipLayout, SEEK_STEP, audio_time, fraction, position_name, seek_at, speed_label, time_label,
};
use slack_core::{ClipKey, ClipRow, FileRow, MessageRow};
use std::time::Duration;

/// The box of a voice clip or audio file, as wide as the file card.
const CARD_W: f32 = z(288.0);
const CARD_RADIUS: f32 = z(8.0);
const CARD_INSET: f32 = z(12.0);
const CARD_GAP: f32 = z(8.0);
const PLAY: f32 = z(32.0);
/// The play button over a video.
const BIG_PLAY: f32 = z(44.0);
const WAVE_H: f32 = z(24.0);
const TRACK_H: f32 = z(3.2);
const KNOB: f32 = z(10.0);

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
    // A thread whose rows are still loading has no channel of its own: the open one is it.
    let channel = s.pane_channel(pane).or(s.view_state().selected.as_deref());
    let key = ClipKey {
        channel: channel.unwrap_or_default().to_string(),
        ts: m.ts.clone(),
        file_id: f.id.clone(),
    };
    let view = s.clip_view(pane, &key);
    let duration = view.duration.or(c.duration);
    let clip = Clip {
        s,
        m,
        f,
        t,
        pane,
        key,
        view,
        duration,
    };
    match c.layout() {
        ClipLayout::Video => clip.video(c),
        layout => vec![clip.audio(&layout)],
    }
}

impl Clip<'_> {
    /// Runs `f` with this clip's pane and key when pressed.
    fn act(&self, f: fn(&mut State, Pane, &ClipKey)) -> impl Fn(&mut State) + 'static + use<> {
        let (pane, key) = (self.pane, self.key.clone());
        move |s: &mut State| f(s, pane, &key)
    }

    fn toggle(&self) -> impl Fn(&mut State) + 'static + use<> {
        self.act(State::toggle_clip)
    }

    /// "Play bench-run.mp4", or Pause or Loading, and its glyph.
    fn play_parts(&self) -> (String, &'static Icon) {
        let (verb, glyph) = match self.view.phase {
            ClipPhase::Playing => ("Pause", &icons::PAUSE),
            ClipPhase::Loading => ("Loading", &icons::SPINNER),
            _ => ("Play", &icons::PLAY),
        };
        (format!("{verb} {}", self.f.name), glyph)
    }

    /// The round play button. While the file loads it only shows the ring: it keeps the focus,
    /// and there is nothing to press.
    fn play_button(
        &self,
        key: String,
        size: f32,
        glyph_size: f32,
        fill: Color,
        hover: Color,
    ) -> El {
        let (label, glyph) = self.play_parts();
        let b = row()
            .key(key)
            .label(label.clone())
            .size(size, size)
            .radius(size / 2.0)
            .fill(fill)
            .center()
            .child(icon(glyph, glyph_size).color(Color::WHITE));
        if self.view.phase == ClipPhase::Loading {
            b.role("progressbar").focusable(true)
        } else {
            clickable(b.role("button").help(label), hover, Some(self.toggle()))
        }
    }

    /// A slider over `visual`, whose knob is `knob` wide: click and drag seek, Left and Right
    /// step. Disabled while the length is unknown.
    fn slider(&self, visual: El, knob: f32) -> El {
        let position = self.view.position;
        let e = visual
            .key(format!("clip-seek-{}", self.f.id))
            .role("slider")
            .label(position_name(position, self.duration))
            .range_value(position, 0.0, self.duration.unwrap_or(0.0))
            .range_step(SEEK_STEP)
            .a11y_value(time_label(position));
        let Some(length) = self.duration else {
            return e.disabled(true);
        };
        let (pane, key) = (self.pane, self.key.clone());
        let (step_key, limit_key) = (key.clone(), key.clone());
        e.focusable(true)
            .cursor(rune::Cursor::Pointer)
            .on_drag(move |s: &mut State, d, _| {
                if !d.cancelled() {
                    s.seek_clip(pane, &key, seek_at(d.x, d.w, knob, length));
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

    /// One bar per height, the played ones in the accent colour.
    fn waveform(&self, bars: &[f32]) -> El {
        let played = fraction(self.view.position, self.duration) * bars.len() as f32;
        let visual = row()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h(WAVE_H)
            .gap(1.0)
            .center_y()
            .children(bars.iter().enumerate().map(|(i, v)| {
                let done = (i as f32) < played;
                el().grow(1.0)
                    .h((WAVE_H * v).max(z(2.0)))
                    .radius(1.0)
                    .fill(if done {
                        self.t.accent_blue
                    } else {
                        self.t.border_strong
                    })
            }));
        self.slider(visual, 0.0)
    }

    /// The title line with its fold caret, and unless folded the video.
    fn video(&self, c: &ClipRow) -> Vec<El> {
        let fold = fold_key(&self.m.ts, &self.f.id);
        let title = file_title(self.s, self.pane, &fold, &self.f.name, self.t);
        if self.s.is_folded(&fold) {
            return vec![title];
        }
        vec![title, self.picture(c)]
    }

    /// The video in a picture's box: the poster, the frames over it, and what the phase puts on
    /// top.
    fn picture(&self, c: &ClipRow) -> El {
        let (w, h) = c.video_box();
        let (w, h) = (w as f32, h as f32);
        let full = || el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        let poster = full().radius(IMAGE_RADIUS);
        let poster = match &c.poster {
            None => poster.fill(overlay_dark()),
            Some(p) => match self.s.image(&p.key) {
                Some(img) => poster.pixels_fit(img.pixels(), SurfaceFit::Fill),
                None => poster.fill(self.t.pane_bg_raised),
            },
        };
        let mut frame = full().radius(IMAGE_RADIUS).child(poster);
        // Draws nothing until its first frame, so the poster shows till then.
        if let Some(player) = &self.view.player {
            frame = frame.child(
                full()
                    .key(format!("clip-surface-{}", self.f.id))
                    .radius(IMAGE_RADIUS)
                    .video(player, SurfaceFit::Fill),
            );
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
            ClipPhase::Idle | ClipPhase::Loading => b
                .child(
                    row()
                        .key(format!("clip-middle-{}", self.f.id))
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .center()
                        .child(self.play_button(
                            format!("clip-big-{}", self.f.id),
                            BIG_PLAY,
                            z(20.0),
                            overlay_button_fill(),
                            Color::srgba(0xffffff1f),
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
                    col()
                        .key(format!("clip-controls-{}", self.f.id))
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
        let id = &self.f.id;
        row()
            .key(format!("clip-bar-{id}"))
            .gap(z(4.0))
            .center_y()
            .child(glyph_button(
                &format!("clip-play-{id}"),
                &label,
                glyph,
                z(14.0),
                Some(self.toggle()),
            ))
            .child(time_text(time_label(self.view.position), Color::WHITE))
            .child(el().w(z(2.0)))
            .child(self.track(Color::srgba(0xffffff59), Color::WHITE))
            .child(el().w(z(2.0)))
            .child(glyph_button(
                &format!("clip-sound-{id}"),
                sound,
                sound_glyph,
                z(14.0),
                Some(self.act(State::toggle_clip_sound)),
            ))
            // The large view is not there yet.
            .child(glyph_button(
                &format!("clip-large-{id}"),
                "Open large",
                &icons::EXPAND,
                z(14.0),
                DISABLED,
            ))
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
        card.child(self.play_button(
            format!("clip-play-{id}"),
            PLAY,
            z(16.0),
            t.accent_blue,
            t.hover_accent,
        ))
        .child(middle)
        .child(
            card_button(
                format!("clip-speed-{id}"),
                &speed,
                t,
                Some(self.act(State::next_clip_speed)),
            )
            .label(format!("Speed {speed}")),
        )
        // On the card's top edge, clear of the speed button.
        .child(self.download("clip-save", -z(20.0)))
    }
}

fn time_text(s: String, color: Color) -> El {
    text(s)
        .font(TextStyle::new(SECONDARY_FONT, 600.0))
        .color(color)
        .nowrap()
}
