//! The profile popover (slack-ui.md "Profile popover"), the clickable author name and avatar that
//! open it, and the status emoji next to names (D11). The popover draws `ViewState::profile`;
//! it shows at once and fades out over `Motion::SHORT`. Esc or a press outside closes it.

use super::{
    Pane, State,
    avatar::{self, Dot, Place},
    bounds,
    clickable::clickable,
    emoji_picker, fit, icons, modal,
    switcher::appear_now,
    theme::*,
    tooltip,
};
use rune::{Color, El, TextStyle, Tx, col, icon, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{Command, EmojiRef, MessageRow, ProfileView, StatusChip, initial};

/// Pixels at 100% (slack-ui.md "Profile popover", "Status emoji size next to names").
const WIDTH: f32 = 300.0;
const PAD: f32 = 12.0;
/// Room kept between the card and the window's edges, top and bottom together.
const WINDOW_GAP: f32 = 16.0;
const RADIUS: f32 = 8.0;
const NAME_FONT: f32 = 18.0;
const TEXT_FONT: f32 = 15.0;
const STATUS_EMOJI: f32 = 20.0;
const NAME_STATUS_EMOJI: f32 = 16.0;
/// Between a name and its status emoji.
const NAME_STATUS_GAP: f32 = 8.0;

/// A status emoji `size` square, keyed `key`. `label` is what a pointer resting on it and a
/// screen reader tell; empty where the status is written beside it.
pub(super) fn status_chip(
    s: &State,
    e: &EmojiRef,
    label: &str,
    size: f32,
    key: String,
    t: &Theme,
) -> El {
    let chip = row()
        .size(size, size)
        .center()
        .child(emoji_picker::glyph(s, e, size, &key, t))
        .key(key);
    if label.is_empty() {
        chip
    } else {
        tooltip::tip(chip.role("img").label(label.to_string()), label, Vec::new())
    }
}

/// Someone's status beside their name.
pub(super) fn name_chip(s: &State, c: &StatusChip, key: String, t: &Theme) -> El {
    status_chip(s, &c.emoji, &c.label, NAME_STATUS_EMOJI, key, t)
}

impl State {
    /// A press on an author's name or avatar: the popover opens beside element `anchor`.
    pub(super) fn open_profile(&mut self, user_id: &str, anchor: String) {
        self.profile_anchor = Some(anchor);
        self.profile_anchor_rect = None;
        self.command(Command::OpenProfile {
            user_id: user_id.to_string(),
        });
    }

    /// Closes the popover when it is open and, with `thread_only`, was opened from the thread.
    pub(super) fn close_profile_from(&mut self, thread_only: bool) {
        let from_thread = self
            .profile_anchor
            .as_ref()
            .is_some_and(|a| a.contains(Pane::Thread.prefix()));
        if self.view.profile.is_some() && (from_thread || !thread_only) {
            self.profile_anchor = None;
            self.profile_anchor_rect = None;
            self.command(Command::CloseProfile);
        }
    }
}

fn author_key(what: &str, pane: Pane, ts: &str) -> String {
    format!("{what}-{}{ts}", pane.prefix())
}

/// While `key` is the opener of the open profile, it reports where it sits, so the card can be
/// placed against that rect.
pub(super) fn track(e: El, s: &State, key: &str) -> El {
    report_anchor(e, s.profile_anchor.as_deref() == Some(key))
}

/// [`track`] for a caller that already knows whether `e` is the opener.
pub(super) fn report_anchor(e: El, opener: bool) -> El {
    if opener {
        e.on_layout(|s: &mut State, r: [f32; 4]| s.profile_anchor_rect = Some(r))
    } else {
        e
    }
}

/// The avatar of a message row; a press opens the author's profile.
pub(super) fn avatar_lead(s: &State, m: &MessageRow, pane: Pane, size: f32, t: &Theme) -> El {
    let tile = avatar::of_message(s, m, size, AVATAR_RADIUS, BODY_FONT, t);
    let Some(id) = m.author_id.clone() else {
        return tile;
    };
    let key = author_key("author-avatar", pane, &m.ts);
    let anchor = key.clone();
    clickable(
        track(
            row()
                .key(key.clone())
                .role("button")
                .label(m.author.clone())
                .child(tile),
            s,
            &key,
        ),
        Color::TRANSPARENT,
        Some(move |s: &mut State| s.open_profile(&id, anchor.clone())),
    )
}

/// `name` with the status emoji after it, if any. A long name truncates, the emoji does not.
pub(super) fn with_status(
    s: &State,
    name: El,
    c: Option<&StatusChip>,
    key: String,
    t: &Theme,
) -> El {
    fit::fit(row().gap(NAME_STATUS_GAP).center_y())
        .child(name)
        .children(c.map(|c| name_chip(s, c, key, t)))
}

/// A message row's author name (a press opens the profile) and the author's status emoji.
pub(super) fn author_name(s: &State, m: &MessageRow, pane: Pane, t: &Theme) -> El {
    let name = fit::name(
        m.author.clone(),
        TextStyle::new(BODY_FONT, 900.0).lh(NAME_LINE_H),
        t.text_strong,
    );
    let name = match m.author_id.clone() {
        Some(id) => {
            let key = author_key("author", pane, &m.ts);
            let anchor = key.clone();
            fit::fit(clickable(
                track(row().key(key.clone()).role("button").child(name), s, &key),
                Color::TRANSPARENT,
                Some(move |s: &mut State| s.open_profile(&id, anchor.clone())),
            ))
        }
        None => name,
    };
    fit::fit(row().gap(NAME_STATUS_GAP).center_y())
        .child(name)
        .children(
            m.author_status
                .as_ref()
                .map(|c| name_chip(s, c, author_key("author-status", pane, &m.ts), t)),
        )
        .children(m.app.then(|| avatar::app_badge(t)))
}

/// The popover beside the element that opened it, while a profile is open.
pub(super) fn popover(s: &State, t: &Theme, window_h: f32) -> Option<El> {
    let p = s.view.profile.as_ref()?;
    s.profile_anchor.as_ref()?;
    let opener = s.profile_anchor_rect?;
    let tile = avatar::tile(
        s,
        p.avatar.as_ref(),
        initial(&p.name),
        WIDTH - 2.0 * PAD,
        RADIUS,
        96.0,
        (t.badge_text, t.badge_bg),
    );
    let mut body = col()
        .w_full()
        .gap(6.0)
        .child(
            text(p.name.clone())
                .key("profile-name")
                .font(TextStyle::new(NAME_FONT, 900.0))
                .color(t.text_strong)
                // One line: the name gives way to the card's width, never its height.
                .truncate()
                .w_full(),
        )
        .children(p.title.as_ref().map(|title| {
            text(title.clone())
                .key("profile-title")
                .font(TextStyle::new(TEXT_FONT, 400.0))
                .color(t.text_secondary)
                .wrap_anywhere()
                .w_full()
        }));
    if let Some((e, status, until)) = &p.status {
        let line = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(status_chip(
                s,
                e,
                &p.status_label,
                STATUS_EMOJI,
                "profile-status-emoji".into(),
                t,
            ))
            .child(
                text(status.clone())
                    .font(TextStyle::new(TEXT_FONT, 400.0))
                    .color(t.text_strong)
                    .wrap_anywhere()
                    .shrink(),
            );
        body = body.child(
            col()
                .key("profile-status")
                .w_full()
                .gap(2.0)
                .child(line)
                .children((!until.is_empty()).then(|| {
                    text(until.clone())
                        .key("profile-status-until")
                        .font(TextStyle::new(TEXT_FONT, 400.0))
                        .color(t.text_secondary)
                        .wrap_anywhere()
                        .w_full()
                })),
        );
    }
    if !p.local_time_label.is_empty() {
        body = body.child(info_row(
            "profile-local-time",
            icon(&icons::CLOCK_16, 16.0).color(t.text_secondary),
            &p.local_time_label,
            t,
        ));
    }
    if let Some(presence) = p.presence {
        let d = Dot {
            place: Place::Pane,
            size: 10.0,
            ring: 0.0,
            ring_color: t.popup_bg,
            away_ink: t.text_secondary,
        };
        body = body.child(info_row(
            "profile-presence",
            avatar::dot(&p.user_id, presence, d, t),
            avatar::presence_word(presence),
            t,
        ));
    }
    let surface = col()
        .key("profile-popover")
        .role("dialog")
        .label(p.name.clone())
        .w(WIDTH)
        .padding(PAD)
        .gap(PAD)
        .radius(RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .shadow(8.0, 24.0, t.modal_shadow)
        // Never taller than the window: the photo and text scroll, the button stays.
        .max_h(window_h - WINDOW_GAP)
        .child(bounds::scrolling(
            col().w_full().gap(PAD).child(tile).child(body),
        ))
        .child(button(p, t))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.command(Command::CloseProfile));
    // Beside the opener, top aligned, so the clicked name stays visible: to its right, or to its
    // left where there is no room. The vertical clamp shifts the card to keep it whole inside the
    // window. No fit: shrinking would cut its padding, border and shadow.
    let placed = FloatingPlacement::new(Placement::RightStart)
        .gap(8.0)
        .flip(true)
        .fit(false)
        .apply_rect(surface, opener);
    Some(appear_now(placed))
}

/// A line with a small leading mark.
fn info_row(key: &str, lead: El, label: &str, t: &Theme) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .gap(8.0)
        .center_y()
        .child(row().w(16.0).center().child(lead))
        .child(
            text(label.to_string())
                .font(TextStyle::new(TEXT_FONT, 400.0))
                .color(t.text_secondary)
                .wrap_anywhere()
                .shrink(),
        )
}

/// Message (opens the direct message) or, on yourself, Set a status.
fn button(p: &ProfileView, t: &Theme) -> El {
    if p.is_self {
        return modal::button(
            "profile-set-status",
            "Set a status",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, tx: &mut Tx| {
                s.command(Command::CloseProfile);
                s.open_status_modal(tx);
            },
        )
        .w_full();
    }
    let user = p.user_id.clone();
    modal::button(
        "profile-message",
        "Message",
        modal::Kind::Outline,
        modal::MEDIUM,
        t,
        move |s: &mut State, _: &mut Tx| {
            s.command(Command::OpenDm {
                users: vec![user.clone()],
            })
        },
    )
    .w_full()
}
