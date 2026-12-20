//! Rows only you see: a command's reply or error, or an ephemeral message from an app (slack-ui.md
//! "Slash command reply (ephemeral)"). They close the message list or the thread, under the last
//! message. No toolbar, no reactions: only "Dismiss message", which removes the row at once.

use super::{
    Pane, State,
    avatar::tile,
    clickable::clickable,
    icons,
    inline::{NO_HITS, content},
    theme::*,
};
use rune::{El, TextStyle, col, icon, row, text};
use slack_core::{Command, EphemeralRow, initial};

/// The ephemeral rows of the channel list (`thread` is `None`) or of one thread, at the end of it.
pub(super) fn rows(s: &State, t: &Theme, pane: Pane, thread: Option<&str>) -> El {
    let own: Vec<_> = s
        .view_state()
        .ephemerals
        .iter()
        .filter(|r| r.thread.as_deref() == thread)
        .collect();
    col()
        .key(format!("{}ephemerals", pane.prefix()))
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
    let avatar = tile(
        s,
        None,
        initial(&r.from),
        AVATAR,
        AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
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
    let body = col()
        .grow(1.0)
        .shrink()
        .child(
            row()
                .gap(TIMESTAMP_GAP)
                .center_y()
                .child(
                    text(r.from.clone())
                        .font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
                        .color(t.text_strong),
                )
                .child(
                    text(r.time_label.clone())
                        .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
                        .color(t.text_tertiary),
                ),
        )
        .children(content(
            s,
            r.spans.iter().map(|sp| (sp, NO_HITS)),
            false,
            false,
            false,
            t,
        ))
        .child(dismiss);
    col()
        .key(format!("{pre}ephemeral-{id}"))
        .w_full()
        .label(r.a11y_label.clone())
        .child(label)
        .child(
            row()
                .w_full()
                .items_start()
                .px(GUTTER)
                .gap(AVATAR_GAP)
                .pt(z(2.0))
                .pb(z(6.0))
                .child(avatar)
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
