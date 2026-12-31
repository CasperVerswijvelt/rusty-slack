//! The recorder inside the message box: what `slack_core::record` says a composer's recording
//! is, drawn.

mod video;

pub(super) use video::BIN_FROM_RIGHT;

use super::{
    ClipPhase, ClipSource, Pane, State, clickable::clickable, clips, files::card_button, icons,
    motion::Motion, recorder, switcher, theme::*,
};
use rune::{Color, El, Icon, TextStyle, Tx, col, el, icon, row, text};
use slack_core::clip::{ClipLayout, audio_time};
use slack_core::record::{
    self, CardButton, DISMISS_LABEL, Fault, RecordEvent, RecordKind, RecordPhase, RecordView,
    STOP_LABEL,
};

const PANEL_PAD: f32 = 12.0;
const DOT: f32 = z(8.0);
const CARD_PAD_Y: f32 = z(8.0);
const CARD_GAP: f32 = z(8.0);
const GLYPH: f32 = z(16.0);
const REFUSED_GLYPH: f32 = z(18.0);
const REFUSED_GAP: f32 = z(6.0);
const CLOSE: f32 = z(20.0);
const CLOSE_GLYPH: f32 = z(12.0);
const CLOSE_RADIUS: f32 = z(4.0);

/// The block between the composer's text and what is attached: empty without a recording. It
/// stays in the tree, so it grows and shrinks.
pub(super) fn panel(s: &State, t: &Theme, pane: Pane, composer: &str) -> El {
    let pre = pane.prefix();
    let slot = col()
        .key(format!("{pre}record-slot"))
        .w_full()
        .frame_motion(Motion::size(Motion::MEDIUM));
    let Some(view) = s.recording_view(composer) else {
        return slot;
    };
    let (state, card) = card(s, t, (pane, composer), &view);
    let body = col()
        .w_full()
        .items_start()
        .gap(CARD_GAP)
        .child(card)
        .children(progress(s, t, pane, composer, &view))
        .children(view.note.clone().map(|note| {
            text(note)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                .w_full()
                .wrap()
        }));
    slot.child(switcher::fade_in_out(
        col()
            .key(format!("{pre}record-panel"))
            .w_full()
            .px(PANEL_PAD)
            .pb(PANEL_PAD)
            .child(switcher::fade_through(format!("{pre}record-{state}"), body).w_full()),
    ))
}

/// The card of `view`, with the name of its state: a change of name fades through.
fn card(
    s: &State,
    t: &Theme,
    (pane, composer): (Pane, &str),
    view: &RecordView,
) -> (&'static str, El) {
    use RecordPhase as P;
    let pre = pane.prefix();
    let shell = row()
        .role("group")
        .label(view.label.clone())
        .w_full()
        .max_w(clips::CARD_W)
        .px(clips::CARD_INSET)
        .py(CARD_PAD_Y)
        .gap(CARD_GAP)
        .center_y()
        .radius(clips::CARD_RADIUS)
        .border(HAIRLINE, t.divider)
        .child(mark(view));
    let bin = bin((pre, composer), view, t.text_secondary, t.hover_pane);
    match view.phase {
        P::Asking => (
            "asking",
            shell
                .child(
                    text(view.label.clone())
                        .font(TextStyle::new(SECONDARY_FONT, 400.0))
                        .color(t.text_secondary)
                        .grow(1.0)
                        .truncate(),
                )
                .child(bin),
        ),
        P::Recording | P::Finishing if view.kind == RecordKind::Video => {
            ("recording", video::camera(s, t, (pre, composer), view))
        }
        P::Recording | P::Finishing => (
            "recording",
            shell
                .child(red_dot(t))
                .child(time(&view.time, t.text_secondary))
                .child(clips::bars(&view.live_bars, view.live_bars.len() as f32, t))
                .child(bin)
                .child(stop(t, (pre, composer), view)),
        ),
        P::Preview | P::Sending | P::Failed(_) => {
            let name = match view.phase {
                P::Failed(_) => "failed",
                _ => "preview",
            };
            let playable = !matches!(view.phase, P::Sending);
            if view.kind == RecordKind::Video {
                return (name, video::preview(s, t, (pane, composer), view, playable));
            }
            // A recording without levels (restored after a crash) shows a flat line.
            let flat = [0.0; 32];
            let heights: &[f32] = if view.preview_bars.is_empty() {
                &flat
            } else {
                &view.preview_bars
            };
            let shell = shell.key(format!("{pre}record-card"));
            let card = preview(s, t, shell, pane, view, heights, playable);
            (name, card.child(bin))
        }
        P::Refused(fault) => (
            "refused",
            refused(s, t, shell, (pre, composer), view, fault),
        ),
    }
}

/// Marks the place where `State::check_capture` looks for the card or bar it is a child of.
fn mark(view: &RecordView) -> El {
    let id = view.id.clone();
    el().key(recorder::card_key(&view.id))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .on_layout_tx(move |s: &mut State, rect, tx: &mut Tx| {
            s.recorder_drawn(&id, rect);
            tx.live_only();
        })
}

fn red_dot(t: &Theme) -> El {
    el().size(DOT, DOT)
        .shrink_by(0.0)
        .radius(DOT / 2.0)
        .fill(t.danger_fill)
}

/// Under a recording that is being sent, or was not: how that goes, and Retry.
fn progress(s: &State, t: &Theme, pane: Pane, composer: &str, view: &RecordView) -> Option<El> {
    let line = |words: String, color: Color| {
        text(words)
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(color)
            .w_full()
            .wrap()
    };
    match &view.phase {
        RecordPhase::Sending => Some(line("Sending".into(), t.text_secondary)),
        RecordPhase::Failed(why) => {
            // Another file here may hold the send back.
            let free = s.record_can_send(composer, s.files_gate(composer), false);
            let id = view.id.clone();
            let retry = move |s: &mut State, tx: &mut Tx| s.resend_recording(pane, &id, tx);
            let key = format!("{}record-retry", pane.prefix());
            let button = card_button(key, "Retry", t, free.then_some(retry));
            Some(
                col()
                    .w_full()
                    .items_start()
                    .gap(CARD_GAP)
                    .child(line(why.clone(), t.danger))
                    .child(button.press_on_return()),
            )
        }
        _ => None,
    }
}

/// The finished recording: play or pause, its waveform, which seeks, and the time, as a voice
/// clip of a message.
fn preview(
    s: &State,
    t: &Theme,
    shell: El,
    pane: Pane,
    view: &RecordView,
    heights: &[f32],
    playable: bool,
) -> El {
    let source = ClipSource::Recording(view.id.clone());
    let name = view.name.to_string();
    let clip = clips::Transport::new(s, t, pane, source, name, view.duration).enabled(playable);
    if clip.view.phase == ClipPhase::CantPlay {
        return shell
            .focusable(true)
            .child(clips::cant_play(view.label.as_str(), t));
    }
    let play = clip.play_button(
        clips::PLAY,
        GLYPH,
        t.accent_blue,
        t.hover_accent,
        clip.id("play"),
    );
    let layout = ClipLayout::Waveform(Vec::new());
    let at = audio_time(&layout, clip.view.position, clip.duration);
    shell
        // Takes the focus where Play cannot.
        .focusable(clip.press().is_none())
        .child(clip.tracked(
            t.off_fill(play).shrink_by(0.0).press_on_return(),
            clip.id("play"),
        ))
        .child(clip.waveform(heights))
        .child(time(at.as_deref().unwrap_or(&view.time), t.text_tertiary))
}

/// The card of a refusal: why, what to do about it and Dismiss.
fn refused(
    s: &State,
    t: &Theme,
    shell: El,
    (pre, composer): (&str, &str),
    view: &RecordView,
    fault: Fault,
) -> El {
    let card = record::card(std::env::consts::OS, fault);
    let kind = view.kind;
    let glyph = match kind {
        RecordKind::Voice => &icons::MIC_22,
        RecordKind::Video => &icons::VIDEO_22,
    };
    // A video needs the microphone too.
    let asks = fault.kind().unwrap_or(kind);
    let actions = card.buttons.iter().filter_map(|button| {
        let label = button.label(std::env::consts::OS);
        let el = match button {
            CardButton::OpenSettings => card_button(
                format!("{pre}record-settings"),
                label,
                t,
                Some(move |s: &mut State| s.open_record_settings(asks)),
            ),
            CardButton::Retry => {
                let free = s.can_record(composer);
                let (composer, id) = (composer.to_string(), view.id.clone());
                let retry =
                    move |s: &mut State, tx: &mut rune::Tx| s.retry_recording(&composer, &id, tx);
                // Another composer may hold the microphone.
                let action = free.then_some(retry);
                card_button(format!("{pre}record-retry"), label, t, action)
            }
            // The cross.
            CardButton::Dismiss => return None,
        };
        Some(el.label(label).press_on_return())
    });
    let body = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(REFUSED_GAP)
        .child(
            text(card.title)
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .w_full()
                .wrap(),
        )
        .children(card.detail.map(|detail| {
            text(detail)
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                .w_full()
                .wrap()
        }))
        .child(row().w_full().gap(CARD_GAP).children(actions));
    let close = row()
        .key(format!("{pre}record-dismiss"))
        .role("button")
        .label(DISMISS_LABEL)
        .help(DISMISS_LABEL)
        .size(CLOSE, CLOSE)
        .shrink_by(0.0)
        .radius(CLOSE_RADIUS)
        .press_on_return()
        .center()
        .child(icon(&icons::CLOSE_16, CLOSE_GLYPH).color(t.text_secondary));
    let dismiss = send(composer, &view.id, RecordEvent::Dismiss);
    shell
        .py(clips::CARD_INSET)
        .items_start()
        .child(icon(glyph, REFUSED_GLYPH).color(t.danger))
        .child(body)
        .child(clickable(close, t.hover_pane, Some(dismiss)))
}

fn time(time: &str, color: Color) -> El {
    text(time.to_string())
        .font(TextStyle::new(SECONDARY_FONT, 600.0))
        .color(color)
        .nowrap()
}

/// A round button of the card, as big as a clip's play button.
fn button(key: String, label: &'static str, glyph: &'static Icon, color: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .help(label)
        .size(clips::PLAY, clips::PLAY)
        .shrink_by(0.0)
        .radius(clips::PLAY / 2.0)
        .press_on_return()
        .center()
        .child(icon(glyph, GLYPH).color(color))
}

/// A press that feeds `event` to recording `id` of `composer`.
fn send(
    composer: &str,
    id: &str,
    event: RecordEvent,
) -> impl Fn(&mut State, &mut rune::Tx) + 'static {
    let (composer, id) = (composer.to_string(), id.to_string());
    move |s: &mut State, tx: &mut rune::Tx| s.record_press(&composer, &id, event.clone(), tx)
}

fn bin((pre, composer): (&str, &str), view: &RecordView, color: Color, hover: Color) -> El {
    let key = format!("{pre}record-discard");
    let b = button(key, view.remove_label, &icons::TRASH_20, color);
    // Not while it is being sent.
    let action = (view.phase != RecordPhase::Sending)
        .then(|| send(composer, &view.id, RecordEvent::Discard));
    clickable(b, hover, action)
}

fn stop(t: &Theme, (pre, composer): (&str, &str), view: &RecordView) -> El {
    let b = button(
        format!("{pre}record-stop"),
        STOP_LABEL,
        &icons::CHECK,
        Color::WHITE,
    )
    .fill(t.accent_blue);
    let b = t.off_fill(b);
    let action =
        (view.phase == RecordPhase::Recording).then(|| send(composer, &view.id, RecordEvent::Stop));
    clickable(b, t.hover_accent, action)
}
