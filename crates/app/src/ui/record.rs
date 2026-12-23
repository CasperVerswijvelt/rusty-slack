//! The recorder inside the message box: what `slack_core::record` says a composer's recording
//! is, drawn. A refusal shows its title and the bin; its buttons come with a later task.

use super::{
    Pane, State,
    clickable::{DISABLED, clickable},
    clips, icons,
    motion::Motion,
    switcher,
    theme::*,
};
use rune::{Color, El, Icon, TextStyle, col, el, icon, row, text};
use slack_core::record::{self, PLAY_LABEL, RecordEvent, RecordPhase, RecordView, STOP_LABEL};

const PANEL_PAD: f32 = 12.0;
const DOT: f32 = z(8.0);
const CARD_PAD_Y: f32 = z(8.0);
const CARD_GAP: f32 = z(8.0);
const GLYPH: f32 = z(16.0);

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
    let (state, card) = card(t, pre, &view);
    let body = col()
        .w_full()
        .items_start()
        .gap(CARD_GAP)
        .child(card)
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
fn card(t: &Theme, pre: &str, view: &RecordView) -> (&'static str, El) {
    use RecordPhase as P;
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
        .border(HAIRLINE, t.divider);
    let bin = discard(t, pre, view);
    match view.phase {
        P::Asking => (
            "asking",
            shell
                .child(
                    text("Waiting for permission")
                        .font(TextStyle::new(SECONDARY_FONT, 400.0))
                        .color(t.text_secondary)
                        .grow(1.0)
                        .truncate(),
                )
                .child(bin),
        ),
        P::Recording | P::Finishing => (
            "recording",
            shell
                .child(
                    el().size(DOT, DOT)
                        .shrink_by(0.0)
                        .radius(DOT / 2.0)
                        .fill(t.danger),
                )
                .child(time(&view.time, t.text_secondary))
                .child(clips::bars(&view.live_bars, view.live_bars.len() as f32, t))
                .child(bin)
                .child(stop(t, pre, view)),
        ),
        P::Preview | P::Sending | P::Failed(_) => {
            // A recording without levels (restored after a crash) shows a flat line.
            let flat = [0.0; 32];
            let heights: &[f32] = if view.preview_bars.is_empty() {
                &flat
            } else {
                &view.preview_bars
            };
            (
                "preview",
                shell
                    .child(play(t, pre))
                    .child(clips::bars(heights, 0.0, t))
                    .child(time(&view.time, t.text_tertiary))
                    .child(bin),
            )
        }
        P::Refused(fault) => (
            "refused",
            shell
                .child(
                    text(record::card(fault).title)
                        .font(TextStyle::new(SECONDARY_FONT, 400.0))
                        .color(t.text_secondary)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap(),
                )
                .child(bin),
        ),
    }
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
        .center()
        .child(icon(glyph, GLYPH).color(color))
}

/// A press that feeds `event` to recording `id`.
fn send(id: &str, event: RecordEvent) -> impl Fn(&mut State, &mut rune::Tx) + 'static {
    let id = id.to_string();
    move |s: &mut State, tx: &mut rune::Tx| s.record_event(&id, event.clone(), tx)
}

fn discard(t: &Theme, pre: &str, view: &RecordView) -> El {
    let b = button(
        format!("{pre}record-discard"),
        view.remove_label,
        &icons::TRASH,
        t.text_secondary,
    );
    clickable(b, t.hover_pane, Some(send(&view.id, RecordEvent::Discard)))
}

fn stop(t: &Theme, pre: &str, view: &RecordView) -> El {
    let b = button(
        format!("{pre}record-stop"),
        STOP_LABEL,
        &icons::CHECK,
        Color::WHITE,
    )
    .fill(t.accent_blue);
    let action = (view.phase == RecordPhase::Recording).then(|| send(&view.id, RecordEvent::Stop));
    clickable(b, t.hover_accent, action)
}

/// Disabled until the preview can play.
fn play(t: &Theme, pre: &str) -> El {
    let b = button(
        format!("{pre}record-play"),
        PLAY_LABEL,
        &icons::PLAY,
        Color::WHITE,
    )
    .fill(t.accent_blue);
    clickable(b, t.hover_accent, DISABLED)
}
