//! The profile popover (slack-ui.md "Profile popover"), the clickable author name and avatar that
//! open it, and the status emoji next to names (D11). The popover draws `ViewState::profile`;
//! it shows at once and fades out over `Motion::SHORT`. Esc or a press outside closes it.

use super::{
    Pane, State,
    avatar::{self, Dot},
    clickable::clickable,
    emoji_picker, icons, modal,
    switcher::appear_now,
    theme::*,
};
use rune::{Color, El, TextStyle, Tx, col, icon, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{Command, EmojiRef, MessageRow, Presence, ProfileView, initial};

/// Pixels at 100% (slack-ui.md "Profile popover", "Status emoji size next to names").
const WIDTH: f32 = 300.0;
const PAD: f32 = 12.0;
const RADIUS: f32 = 8.0;
const NAME_FONT: f32 = 18.0;
const TEXT_FONT: f32 = 15.0;
const STATUS_EMOJI: f32 = 20.0;
const NAME_STATUS_EMOJI: f32 = 16.0;
/// Between a name and its status emoji.
const NAME_STATUS_GAP: f32 = 8.0;

/// A status emoji at the size next to names, keyed `key`.
pub(super) fn status_chip(s: &State, e: &EmojiRef, key: String, t: &Theme) -> El {
    row()
        .size(NAME_STATUS_EMOJI, NAME_STATUS_EMOJI)
        .center()
        .child(emoji_picker::glyph(s, e, NAME_STATUS_EMOJI, &key, t))
        .key(key)
}

impl State {
    /// A press on an author's name or avatar: the popover opens beside element `anchor`.
    fn open_profile(&mut self, user_id: &str, anchor: String) {
        self.profile_anchor = Some(anchor);
        self.command(Command::OpenProfile {
            user_id: user_id.to_string(),
        });
    }
}

fn author_key(what: &str, pane: Pane, ts: &str) -> String {
    format!("{what}-{}{ts}", pane.prefix())
}

/// The avatar of a message row; a press opens the author's profile.
pub(super) fn avatar_lead(s: &State, m: &MessageRow, pane: Pane, size: f32, t: &Theme) -> El {
    let tile = avatar::tile(
        s,
        m.avatar.as_ref(),
        initial(&m.author),
        size,
        AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
    );
    let Some(id) = m.author_id.clone() else {
        return tile;
    };
    let key = author_key("author-avatar", pane, &m.ts);
    let anchor = key.clone();
    clickable(
        row()
            .key(key)
            .role("button")
            .label(m.author.clone())
            .child(tile),
        Color::TRANSPARENT,
        Some(move |s: &mut State| s.open_profile(&id, anchor.clone())),
    )
}

/// A message row's author name (a press opens the profile) and the author's status emoji.
pub(super) fn author_name(s: &State, m: &MessageRow, pane: Pane, t: &Theme) -> El {
    let name = text(m.author.clone())
        .font(TextStyle::new(BODY_FONT, 700.0).lh(BODY_LINE_H))
        .color(t.text_strong);
    let name = match m.author_id.clone() {
        Some(id) => {
            let key = author_key("author", pane, &m.ts);
            let anchor = key.clone();
            clickable(
                row().key(key).role("button").child(name),
                Color::TRANSPARENT,
                Some(move |s: &mut State| s.open_profile(&id, anchor.clone())),
            )
        }
        None => name,
    };
    row().gap(NAME_STATUS_GAP).center_y().child(name).children(
        m.author_status
            .as_ref()
            .map(|e| status_chip(s, e, author_key("author-status", pane, &m.ts), t)),
    )
}

/// The popover beside the element that opened it, while a profile is open.
pub(super) fn popover(s: &State, t: &Theme) -> Option<El> {
    let p = s.view.profile.as_ref()?;
    let anchor = s.profile_anchor.as_ref()?;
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
                .color(t.text_strong),
        )
        .children(p.title.as_ref().map(|title| {
            text(title.clone())
                .key("profile-title")
                .font(TextStyle::new(TEXT_FONT, 400.0))
                .color(t.text_secondary)
        }));
    if let Some((e, status, until)) = &p.status {
        let label = if until.is_empty() {
            status.clone()
        } else {
            format!("{status} · {until}")
        };
        body = body.child(
            row()
                .key("profile-status")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .size(STATUS_EMOJI, STATUS_EMOJI)
                        .center()
                        .child(emoji_picker::glyph(s, e, STATUS_EMOJI, "profile", t)),
                )
                .child(
                    text(label)
                        .font(TextStyle::new(TEXT_FONT, 400.0))
                        .color(t.text_strong),
                ),
        );
    }
    if !p.local_time_label.is_empty() {
        body = body.child(info_row(
            "profile-local-time",
            icon(&icons::CLOCK, 16.0).color(t.text_secondary),
            &p.local_time_label,
            t,
        ));
    }
    if let Some(presence) = p.presence {
        let d = Dot {
            size: 10.0,
            ring: 0.0,
            ring_color: t.popup_bg,
            away_ink: t.text_secondary,
        };
        let label = match presence {
            Presence::Active => "Active",
            Presence::Away => "Away",
        };
        body = body.child(info_row(
            "profile-presence",
            avatar::dot(&p.user_id, presence, d, t),
            label,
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
        .child(tile)
        .child(body)
        .child(button(p, t))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.command(Command::CloseProfile));
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(4.0)
        .apply(surface, anchor);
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
                .color(t.text_secondary),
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
