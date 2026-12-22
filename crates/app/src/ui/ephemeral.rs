//! Rows only you see: a command's reply or error, or an ephemeral message from an app (slack-ui.md
//! "Slash command reply (ephemeral)"). They close the message list or the thread, under the last
//! message. No toolbar, no reactions: the app's buttons, and
//! "Dismiss message", which removes the row at once.

use super::{
    Pane, State, attachments,
    clickable::clickable,
    icons,
    modal::{self, Kind},
    profile,
    theme::*,
};
use rune::{El, TextStyle, Tx, col, icon, row, text};
use slack_core::{Command, EphemeralRow};

/// The key of the list row that holds the ephemeral rows.
pub(super) fn key(pane: Pane) -> String {
    format!("{}ephemerals", pane.prefix())
}

/// The ephemeral rows of the channel list (`thread` is `None`) or of one thread, at the end of it.
pub(super) fn rows(s: &State, t: &Theme, pane: Pane, thread: Option<&str>) -> El {
    let own: Vec<_> = s
        .view_state()
        .ephemerals
        .iter()
        .filter(|r| r.thread.as_deref() == thread)
        .collect();
    col()
        .key(key(pane))
        .w_full()
        .pb(if own.is_empty() {
            0.0
        } else {
            EPHEMERAL_END_GAP
        })
        .children(own.into_iter().map(|r| line(s, r, pane, t)))
}

fn line(s: &State, r: &EphemeralRow, pane: Pane, t: &Theme) -> El {
    let id = r.id;
    let rev = r.rev;
    let pre = pane.prefix();
    let label = row()
        .key(format!("{pre}ephemeral-label-{id}"))
        .w_full()
        .pl(GUTTER + AVATAR + AVATAR_GAP)
        .pt(z(6.0))
        .gap(z(4.0))
        .center_y()
        .child(icon(&icons::EYE, z(10.4)).color(t.text_secondary))
        .child(
            text("Only visible to you")
                .font(TextStyle::new(z(10.4), 400.0))
                .color(t.text_secondary),
        );
    let dismiss = clickable(
        row()
            .key(format!("{pre}ephemeral-dismiss-{id}"))
            .role("button")
            .label("Dismiss message")
            .radius(z(3.0))
            .child(
                text("Dismiss message")
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.link),
            ),
        t.hover_pane,
        Some(move |s: &mut State| s.dismiss_ephemeral(id)),
    );
    let m = &r.message;
    let buttons = r.buttons.iter().enumerate().map(|(button, b)| {
        let kind = match (b.primary, b.danger) {
            (true, _) => Kind::Primary,
            (_, true) => Kind::Danger,
            _ => Kind::Outline,
        };
        modal::button_opt(
            &format!("{pre}ephemeral-button-{id}-{button}"),
            &b.label,
            kind,
            modal::SMALL,
            t,
            (!r.busy && b.enabled).then_some(move |s: &mut State, _: &mut Tx| {
                s.command(Command::PressEphemeral { id, rev, button })
            }),
        )
    });
    let body = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            row()
                .gap(TIMESTAMP_GAP)
                .center_y()
                .child(profile::author_name(s, m, pane, t))
                .child(
                    text(m.time_label.clone())
                        .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
                        .color(t.text_tertiary),
                ),
        )
        .children(attachments::spans(s, &m.spans, t))
        .children(attachments::rich(s, m, t, pane))
        .children((!r.buttons.is_empty()).then(|| {
            row()
                .flex_wrap()
                .gap(EDIT_BUTTON_GAP)
                .mb(z(4.8))
                .children(buttons)
        }))
        .child(dismiss);
    col()
        .key(format!("{pre}ephemeral-{id}"))
        .w_full()
        .label(m.a11y_label.clone())
        .child(label)
        .child(
            row()
                .w_full()
                .items_start()
                .px(GUTTER)
                .gap(AVATAR_GAP)
                .pt(z(2.0))
                .pb(z(6.0))
                .child(profile::avatar_lead(s, m, pane, AVATAR, t))
                .child(body),
        )
}

impl State {
    /// "Dismiss message": the row goes at once, the core forgets it.
    pub(super) fn dismiss_ephemeral(&mut self, id: u64) {
        std::sync::Arc::make_mut(&mut self.view)
            .ephemerals
            .retain(|r| r.id != id);
        self.command(Command::DismissEphemeral(id));
    }
}
