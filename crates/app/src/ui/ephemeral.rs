//! Rows only you see: a command's reply or error, or an ephemeral message from an app (slack-ui.md
//! "Slash command reply (ephemeral)"). They close the message list or the thread, under the last
//! message. No toolbar, no reactions: the message with its controls (`blocks.rs`), and
//! "Dismiss message", which removes the row at once.

use super::{
    Pane, State, attachments,
    clickable::{roomy_inner, tall},
    compact_row, icons,
    inline::{NO_HITS, named},
    profile,
    theme::*,
};
use rune::{El, TextStyle, Tx, col, icon, row, text};
use slack_core::{Command, EphemeralRow, MessageLayout, starts_with_paragraph};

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
        .pb(EPHEMERAL_END_GAP)
        .children(own.into_iter().map(|r| line(s, r, pane, t)))
}

fn line(s: &State, r: &EphemeralRow, pane: Pane, t: &Theme) -> El {
    let id = r.id;
    let pre = pane.prefix();
    let label = row()
        .key(format!("{pre}ephemeral-label-{id}"))
        .w_full()
        .pl(content_inset(s.settings.layout, s.settings.clock))
        .pt(z(6.0))
        .gap(z(4.0))
        .center_y()
        .child(icon(&icons::EYE, z(10.4)).color(t.text_secondary))
        .child(
            text("Only visible to you")
                .font(TextStyle::new(z(10.4), 400.0))
                .color(t.text_secondary),
        );
    let dismiss = roomy_inner(
        row()
            .key(format!("{pre}ephemeral-dismiss-{id}"))
            .role("button")
            .label("Dismiss message"),
        row()
            .child(
                text("Dismiss message")
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.link),
            )
            .grow(1.0)
            .shrink()
            .min_w(0.0),
        tall(),
        z(3.0),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| {
            s.dismiss_ephemeral(id);
            tx.instant();
        }),
    );
    let m = &r.message;
    let compact = s.settings.layout == MessageLayout::Compact;
    let inline_name = compact && starts_with_paragraph(&m.spans);
    // The name, and in clean the time beside it.
    let header = (!inline_name).then(|| {
        let name = row()
            .gap(TIMESTAMP_GAP)
            .center_y()
            .child(profile::author_name(s, m, pane, false, t));
        if compact {
            name
        } else {
            name.child(
                text(m.time_label.clone())
                    .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
                    .color(t.text_tertiary)
                    .a11y_hidden(),
            )
        }
    });
    let words = if inline_name {
        let spans = m.spans.iter().map(|sp| (sp, NO_HITS));
        named(s, m, pane, spans, false, t)
    } else {
        attachments::spans(s, &m.spans, t)
    };
    let lead = if compact {
        let line = if inline_name {
            BODY_LINE_H
        } else {
            NAME_LINE_H
        };
        compact_row::stamp(s, line, Some(compact_row::time_text(m, t)))
    } else {
        profile::avatar_lead(s, m, pane, AVATAR, t)
    };
    let body = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .children(header)
        .children(words)
        .children(attachments::rich(s, m, t, pane, false))
        .child(dismiss);
    col()
        .key(format!("{pre}ephemeral-{id}"))
        .w_full()
        .label(r.a11y_label())
        .child(label)
        .child(
            row()
                .w_full()
                .items_start()
                .px(GUTTER)
                .gap(AVATAR_GAP)
                .pt(z(2.0))
                .pb(z(6.0))
                .child(lead)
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
