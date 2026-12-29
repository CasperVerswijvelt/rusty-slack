//! The bar of a clip whose message is away: a row of the window's column under the rail and the
//! card. What it shows and does is `clip_player`'s.

use super::{
    State,
    attachments::long_side,
    clip_player::{BAR_H, ClipBar, Strip},
    clips::{PLAY, Transport},
    files::{card_button, overlay_dark},
    icons,
    theme::*,
};
use rune::{El, SurfaceFit, TextStyle, Tx, col, el, row, text};
use slack_core::ClipKind;
use slack_core::clip::{speed_label, speed_name, time_of};

/// A video's picture.
const PICTURE_W: f32 = 64.0;
const PICTURE_H: f32 = 36.0;
/// The widest the sender's name gets, and the least the position bar does.
const NAME_W: f32 = z(176.0);
const TRACK_MIN_W: f32 = z(64.0);
/// A window narrower than this has no room for the time under the name.
const TIME_MIN_W: f32 = 480.0;
/// The fold the bar is in.
const FOLD_KEY: &str = "clip-bar-fold";

/// The bar, while there is one or one is shutting.
pub(super) fn view(s: &State, t: &Theme, window_w: f32) -> Option<El> {
    let strip = s.strip()?;
    let (open, going) = (strip.open, strip.going);
    let content = bar(s, t, strip, window_w);
    let content = if going { content.inert() } else { content };
    Some(super::switcher::fold(FOLD_KEY, open, content))
}

/// A video's still frame, as its message shows it.
fn poster(s: &State, bar: &ClipBar) -> Option<El> {
    let p = bar.poster.as_ref()?;
    let at = s
        .workspaces
        .iter()
        .position(|w| w.view.team_id == bar.team)?;
    let img = s.image_in(at, &p.key, long_side(p.display_w, p.display_h))?;
    Some(
        el().key("clip-bar-poster")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .pixels_fit(img.pixels(), SurfaceFit::Fit),
    )
}

fn bar(s: &State, t: &Theme, strip: Strip<'_>, window_w: f32) -> El {
    let (kind, sender) = (strip.bar.kind, strip.bar.sender.clone());
    let poster = poster(s, &strip.bar);
    let transport = Transport::of_bar(s, t, strip);
    let view = &transport.view;
    let picture = (kind == ClipKind::Video).then(|| {
        // Never dropped: a video that no element draws does not start.
        let b = el()
            .key("clip-bar-picture")
            .size(PICTURE_W, PICTURE_H)
            .shrink_by(0.0)
            .radius(z(4.0))
            .clip_rounded(z(4.0))
            .fill(overlay_dark())
            .a11y_hidden()
            // The video draws nothing until its first frame.
            .children(poster);
        match &view.player {
            Some(player) => b.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .key(transport.id("surface"))
                    .video(player, SurfaceFit::Fit),
            ),
            None => b,
        }
    });
    let play = transport.play_button(
        PLAY,
        z(16.0),
        t.accent_blue,
        t.hover_accent,
        transport.id("play"),
    );
    let time = (window_w >= TIME_MIN_W).then(|| {
        text(time_of(view.position, transport.duration))
            .key("clip-bar-time")
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(t.text_tertiary)
            .nowrap()
    });
    let name = col()
        .key("clip-bar-name")
        .shrink()
        .min_w(0.0)
        .max_w(NAME_W)
        .child(
            text(sender)
                .font(TextStyle::new(SECONDARY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .children(time);
    let track = row()
        .grow(1.0)
        .shrink()
        .min_w(TRACK_MIN_W)
        .center_y()
        .child(transport.track(t.track_rest, t.track_played));
    // As inline: speed for a voice clip or audio file, sound for a video.
    let option = match kind {
        ClipKind::Video => {
            let (tip, glyph) = if view.muted {
                ("Turn sound on", &icons::SOUND_OFF)
            } else {
                ("Turn sound off", &icons::SOUND)
            };
            transport.glyph_control("sound", tip, glyph, Some(State::toggle_bar_sound))
        }
        ClipKind::Audio => card_button(
            transport.id("speed"),
            &speed_label(view.speed),
            t,
            Some(State::next_bar_speed),
        )
        .label(speed_name(view.speed, &transport.name)),
    };
    let go = transport.glyph_control(
        "go",
        "Go to message",
        &icons::ARROW_RIGHT_16,
        Some(State::go_to_clip_message),
    );
    let close = transport.glyph_control(
        "close",
        "Close",
        &icons::CLOSE_14,
        Some(State::close_clip_bar),
    );
    let controls = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(z(10.0))
        .gap(z(8.0))
        .center_y()
        .children(picture)
        .child(t.off_fill(play).shrink_by(0.0))
        .child(name)
        .child(track)
        .child(option)
        .child(row().gap(z(2.0)).child(go).child(close));
    col()
        .key("clip-bar")
        // A landmark of its own, after the card: F6 stops at it.
        .role("region")
        .label("Clip player")
        .w_full()
        .h(BAR_H)
        .shrink_by(0.0)
        .fill(t.pane_bg)
        .on_focus_within_change(|s: &mut State, within, tx: &mut Tx| {
            s.bar_focus(within.then(|| tx.focus_visible()));
        })
        .child(el().w_full().h(CHROME_BORDER).fill(t.divider))
        .child(controls)
}
