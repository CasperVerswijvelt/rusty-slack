//! The Scheduled view (D23): every scheduled message, soonest first. A row says when it goes, where
//! and what; on hover it offers Send now, Reschedule and Delete (which asks first). What the rows
//! hold is `slack-core` view data.

use super::{State, error_line, loading};
use crate::ui::{
    avatar,
    clickable::clickable,
    icons,
    inline::{NO_HITS, content},
    modal,
    motion::Motion,
    theme::*,
};
use rune::{El, Icon, TextStyle, Tx, col, el, icon, row, text};
use slack_core::{Command, ScheduledRow, ViewData, ViewKind, ViewStatus, initial};
use std::time::Duration;

/// The view's content and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let rows = data.scheduled().map(|v| v.rows.as_slice()).unwrap_or(&[]);
    if rows.is_empty() {
        return match &data.state {
            ViewStatus::Error(msg) => (
                "error",
                error_line("view-error", msg, ViewKind::Scheduled, t),
            ),
            ViewStatus::Ready => ("empty", empty(t)),
            _ => ("loading", loading(t)),
        };
    }
    let list = col()
        .key("scheduled-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .children(rows.iter().enumerate().map(|(n, r)| item(s, r, n > 0, t)));
    ("list", super::list_scroll("view-list").child(list))
}

/// Nothing scheduled: one centred line.
fn empty(t: &Theme) -> El {
    col().key("view-empty").w_full().grow(1.0).center().child(
        text("No scheduled messages")
            .font(TextStyle::new(BODY_FONT, 400.0))
            .color(t.text_secondary),
    )
}

fn item(s: &State, r: &ScheduledRow, rule: bool, t: &Theme) -> El {
    let id = &r.id;
    let words = content(
        s,
        r.spans.iter().map(|sp| (sp, NO_HITS)),
        false,
        false,
        false,
        t,
    );
    let header = row()
        .w_full()
        .min_w(0.0)
        .gap(z(5.0))
        .child(
            text(r.author.clone())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(
            text(r.destination.clone())
                .font(TextStyle::new(BODY_FONT, 400.0))
                .color(t.text_secondary)
                .truncate(),
        );
    let lines = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(format!("Scheduled for {}", r.when_label))
                .key(format!("scheduled-when-{id}"))
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary),
        )
        .child(header)
        .children(words);
    let face = avatar::tile(
        s,
        r.avatar.as_ref(),
        initial(&r.author),
        AVATAR,
        AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let (c, i) = (r.channel.clone(), r.id.clone());
    let actions = row()
        .key(format!("scheduled-actions-{id}"))
        .pin(
            None,
            Some(SCHEDULED_ROW_PAD_Y),
            Some(SCHEDULED_ROW_PAD_X),
            None,
        )
        .padding(TOOLBAR_PAD)
        .radius(TOOLBAR_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
        .child(action(
            format!("scheduled-send-{id}"),
            "Send now",
            &icons::SEND,
            t,
            {
                let (c, i) = (c.clone(), i.clone());
                move |s: &mut State, _: &mut Tx| {
                    s.command(Command::SendScheduledNow {
                        channel: c.clone(),
                        id: i.clone(),
                    })
                }
            },
        ))
        .child(action(
            format!("scheduled-reschedule-{id}"),
            "Reschedule",
            &icons::CLOCK,
            t,
            {
                let (c, i) = (c.clone(), i.clone());
                move |s: &mut State, tx: &mut Tx| s.open_reschedule_modal(c.clone(), i.clone(), tx)
            },
        ))
        .child(action(
            format!("scheduled-delete-{id}"),
            "Delete",
            &icons::TRASH,
            t,
            move |s: &mut State, tx: &mut Tx| s.ask_delete_scheduled(c.clone(), i.clone(), tx),
        ));
    col()
        .key(format!("scheduled-row-{id}"))
        .w_full()
        .hover_group()
        .hover_motion(fade, fade)
        // The rule sits over the row's top edge: a 1 px sibling between rows never drew.
        .children(rule.then(|| {
            el().key(format!("scheduled-divider-{id}"))
                .h(1.0)
                .fill(t.divider)
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
        }))
        .child(
            row()
                .w_full()
                .min_h(SCHEDULED_ROW_MIN_H)
                .items_start()
                .px(SCHEDULED_ROW_PAD_X)
                .py(SCHEDULED_ROW_PAD_Y)
                .gap(AVATAR_GAP)
                .child(face)
                .child(lines),
        )
        .child(actions)
}

fn action(
    key: String,
    label: &'static str,
    glyph: &'static Icon,
    t: &Theme,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .size(LATER_ACTION, LATER_ACTION)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, LATER_ACTION_GLYPH).color(t.toolbar_glyph)),
        t.hover_pane,
        Some(press),
    )
}

impl State {
    /// Opens the delete confirm, with Delete focused so Enter confirms.
    pub(in crate::ui) fn ask_delete_scheduled(&mut self, channel: String, id: String, tx: &mut Tx) {
        self.menu = None;
        self.confirm_scheduled = Some((channel, id));
        tx.focus(modal::DELETE_SCHEDULED_KEY, true);
    }

    pub(in crate::ui) fn scheduled_delete_confirmed(&mut self) {
        if let Some((channel, id)) = self.confirm_scheduled.take() {
            self.command(Command::DeleteScheduled { channel, id });
        }
    }

    pub(in crate::ui) fn cancel_scheduled_delete(&mut self) {
        self.confirm_scheduled = None;
    }
}
