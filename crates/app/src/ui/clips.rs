//! Video and audio files in a message: what each phase of a clip draws. The player and what
//! stops it are `clip_player`'s; the texts and numbers are `slack_core::clip`'s. Sizes are the
//! approved look (issue #105). The large view (`clip_large`) takes its bar from here.

mod transport;

use super::{
    ClipPhase, ClipSource, Pane, State,
    attachments::IMAGE_RADIUS,
    clickable::clickable,
    clip_player::{Place, fold_key},
    files::{card_button, fallback_buttons, overlay_button_fill, overlay_dark, overlay_download},
    icons,
    motion::Motion,
    picture::file_title,
    theme::*,
    viewer,
};
use rune::{Color, El, SurfaceFit, TextStyle, Tx, col, el, row, text};
use slack_core::clip::{ClipLayout, audio_time, speed_label, speed_name, time_label};
use slack_core::{ClipKey, ClipRow, FileRow, MessageRow};
use std::time::Duration;
use transport::time_text;
pub(super) use transport::{PLAY, Transport, bars, is_space};

/// The box of a voice clip or audio file, as wide as the file card.
pub(super) const CARD_W: f32 = z(288.0);
pub(super) const CARD_RADIUS: f32 = z(8.0);
pub(super) const CARD_INSET: f32 = z(12.0);
const CARD_GAP: f32 = z(8.0);

/// One clip of a message in one pane.
struct Clip<'a> {
    transport: Transport<'a>,
    m: &'a MessageRow,
    f: &'a FileRow,
    key: ClipKey,
}

impl<'a> std::ops::Deref for Clip<'a> {
    type Target = Transport<'a>;

    fn deref(&self) -> &Transport<'a> {
        &self.transport
    }
}

/// "Can't play this here" under the name of what cannot.
pub(super) fn cant_play(name: &str, t: &Theme) -> El {
    col()
        .grow(1.0)
        .shrink()
        .gap(z(6.0))
        .child(
            text(name.to_string())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(
            text("Can't play this here")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        )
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
    let clip = new_clip(s, m, f, c, t, pane, Place::Inline);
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
    let clip = new_clip(s, m, f, c, t, pane, Place::Viewer);
    clip.hiding(col().key(clip.id("controls")))
        .h_full()
        .px(2.0)
        .radius(z(6.0))
        .border(1.0, Color::srgba(0xffffff2e))
        .justify_center()
        .child(clip.video_bar())
}

fn new_clip<'a>(
    s: &'a State,
    m: &'a MessageRow,
    f: &'a FileRow,
    c: &ClipRow,
    t: &'a Theme,
    pane: Pane,
    place: Place,
) -> Clip<'a> {
    // A thread whose rows are still loading has no channel of its own: the open one is it.
    let channel = s.pane_channel(pane).or(s.conv(pane).selected.as_deref());
    let key = ClipKey {
        channel: channel.unwrap_or_default().to_string(),
        ts: m.ts.clone(),
        file_id: f.id.clone(),
    };
    let source = ClipSource::Message(key.clone());
    let name = slack_core::file_said_name(&m.files, f);
    let mut transport = Transport::new(s, t, pane, source, name, c.duration);
    transport.place = place;
    Clip {
        transport,
        m,
        f,
        key,
    }
}

impl Clip<'_> {
    /// Runs `f` with this clip's pane and key when pressed.
    fn act(&self, f: fn(&mut State, Pane, &ClipKey)) -> impl Fn(&mut State) + 'static + use<> {
        let (pane, key) = (self.pane, self.key.clone());
        move |s: &mut State| f(s, pane, &key)
    }

    /// The title line with its fold caret, and unless folded the video.
    fn video(&self, c: &ClipRow) -> Vec<El> {
        let fold = fold_key(&self.m.ts, &self.f.id);
        let said = slack_core::file_said_name(&self.m.files, self.f);
        let words = (self.f.name.as_str(), said.as_str());
        let title = file_title(self.s, self.pane, &fold, words, self.t);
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
        // The whole box: a smaller still is fitted up to fill it.
        let pt = super::attachments::long_side(c.video_box().0, c.video_box().1);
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
                Some(p) => match self.s.image_sized(&p.key, pt) {
                    Some(img) => e.pixels_fit(img.pixels(), fit),
                    None => e.fill(self.t.pane_bg_raised),
                },
            }
        };
        // Stepped to in the viewer, a video that plays there draws only there.
        let large = self.s.viewer_shows(self.pane, &self.f.id)
            || self.view.player.is_some() && self.s.viewer_on(self.pane, &self.f.id);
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
                self.press_frame(),
            )
            .focusable(false)
            .a11y_hidden()
        };
        let b = el().key(format!("preview-{}", self.f.id));
        let b = super::attachments::sized(b, w, h)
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
                        .child(self.big_play()),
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
                .child(self.download("preview-download", z(8.0), false)),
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
                        .child(self.video_bar()),
                )
                .child(self.download("preview-download", z(8.0), false)),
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

    /// The video itself plays or pauses, and does not stop a load.
    fn press_frame(&self) -> Option<impl Fn(&mut State) + 'static + use<>> {
        (!self.s.mic_busy()).then(|| self.act(State::toggle_clip))
    }

    /// The bar of a message's video, which also opens it large.
    fn video_bar(&self) -> El {
        let (pane, key) = (self.pane, self.key.clone());
        // The large view is what it opens.
        let open = (self.place != Place::Viewer).then(|| {
            self.glyph_control(
                "large",
                "Open large",
                &icons::EXPAND,
                Some(move |s: &mut State, tx: &mut Tx| s.open_clip(pane, &key, tx)),
            )
        });
        self.bar(open)
    }

    /// The dark download button, shown while the pointer is on the clip. On an audio card it
    /// lies on the pane, not on a picture: `on_pane` gives it the pane's ring.
    fn download(&self, key: &str, top: f32, on_pane: bool) -> El {
        let button = overlay_download(
            self.s,
            format!("{key}-{}", self.f.id),
            (&self.key.channel, &self.m.ts, &self.f.id),
            &slack_core::file_said_name(&self.m.files, self.f),
            self.t,
        );
        let button = if on_pane {
            self.t.off_fill(button)
        } else {
            button
        };
        row()
            .pin(None, Some(top), Some(z(8.0)), None)
            .group_opacity(0.0, 1.0)
            .group_motion(
                Motion::fade(Motion::INSTANT, Duration::ZERO),
                Motion::fade(Motion::SHORT, Duration::ZERO),
            )
            .child(button)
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
            let fallback = fallback_buttons(self.s, self.m, self.f, t, self.pane);
            return card.child(cant_play(&self.f.name, t).child(fallback));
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
                        .child(self.track(t.track_rest, t.track_played))
                        .children(time),
                ),
        };
        let speed = speed_label(self.view.speed);
        let play = self.play_button(
            PLAY,
            z(16.0),
            t.accent_blue,
            t.hover_accent,
            self.id("play"),
        );
        card.child(self.tracked(t.off_fill(play), self.id("play")))
            .child(middle)
            .child(
                self.tracked(
                    card_button(
                        self.id("speed"),
                        &speed,
                        t,
                        Some(self.act(State::next_clip_speed)),
                    )
                    .label(speed_name(self.view.speed, &self.name)),
                    self.id("speed"),
                ),
            )
            // On the card's top edge, clear of the speed button.
            .child(self.download("clip-save", -z(20.0), true))
    }
}
