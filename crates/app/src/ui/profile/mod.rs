//! Profiles: the clickable author name and avatar that open the card, the status emoji next to
//! names (D11), and what the card (`card`) and the full profile pane (`full`) both draw.

mod card;
mod edit;
mod full;

pub(super) use card::popover;
pub(super) use edit::ProfileEditUi;
pub(super) use full::{edit_dialog, pane};

use super::{
    Pane, Slot, State,
    avatar::{self, Dot, Place},
    clickable::{Grow, clickable, roomy_inner},
    emoji_picker, fit, icons,
    theme::*,
    tooltip,
};
use rune::{Color, El, TextStyle, col, icon, row, text};
use slack_core::{Command, EmojiRef, MediaKey, MessageRow, Presence, StatusChip, VipCommand};

/// Pixels at 100% (slack-ui.md "Profile popover", "Status emoji size next to names").
const TEXT_FONT: f32 = 15.0;
const STATUS_EMOJI: f32 = 20.0;
const NAME_STATUS_EMOJI: f32 = 16.0;
const VIP_FONT: f32 = 12.0;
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
    /// From a conversation's own window the full profile opens in the main one.
    pub(super) fn open_profile(&mut self, user_id: &str, anchor: String) {
        if !self.in_main() {
            let user = user_id.to_string();
            return self.hand_to_main(move |s, tx| s.open_full_profile(&user, tx));
        }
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
            .is_some_and(|a| a.contains(Slot::Thread.prefix()));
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
    if s.profile_anchor.as_deref() == Some(key) {
        e.on_layout(|s: &mut State, r: [f32; 4]| s.profile_anchor_rect = Some(r))
    } else {
        e
    }
}

/// `e` as a button that opens `user_id`'s card beside it, keyed `key`.
pub(super) fn opener(e: El, s: &State, user_id: String, key: String) -> El {
    roomy_opener(e, (0.0, 0.0), s, user_id, key)
}

/// [`opener`] pressed on `grow` px around `e`, for one lower or narrower than 24 pt.
pub(super) fn roomy_opener(
    e: El,
    grow: impl Into<Grow>,
    s: &State,
    user_id: String,
    key: String,
) -> El {
    let anchor = key.clone();
    let drawn = fit::fit(row().child(e)).grow(1.0);
    roomy_inner(
        track(row().key(key.clone()).role("button"), s, &key),
        drawn,
        grow,
        0.0,
        Color::TRANSPARENT,
        Some(move |s: &mut State| s.open_profile(&user_id, anchor.clone())),
    )
}

/// Half of what an author's name is pressed on above it, to make 24 pt without reaching into the
/// text under it.
const NAME_GROW: f32 = z(1.5);

/// The avatar of a message row; a press opens the author's profile. The name does the same for
/// the keyboard and a screen reader, so the avatar is neither a Tab stop nor in the tree.
pub(super) fn avatar_lead(s: &State, m: &MessageRow, pane: Pane, size: f32, t: &Theme) -> El {
    let tile = avatar::of_message(s, m, size, AVATAR_RADIUS, BODY_FONT, t);
    let Some(id) = m.author_id.clone() else {
        return tile;
    };
    let key = author_key("author-avatar", pane, &m.ts);
    opener(tile, s, id, key).focusable(false).a11y_hidden()
}

/// `name` with the status emoji after it, if any. A long name truncates, the emoji does not.
pub(super) fn with_status(
    s: &State,
    name: El,
    c: Option<&StatusChip>,
    key: String,
    t: &Theme,
) -> El {
    status_after(name, c.map(|c| name_chip(s, c, key, t)))
}

fn status_after(name: El, chip: Option<El>) -> El {
    fit::fit(row().gap(NAME_STATUS_GAP).center_y())
        .child(name)
        .children(chip)
}

/// A message row's author name (a press opens the profile) and the author's status emoji.
/// `quiet` (a view row, whose name says the author): the name stays a button, its texts are not
/// read.
pub(super) fn author_name(s: &State, m: &MessageRow, pane: Pane, quiet: bool, t: &Theme) -> El {
    let name = fit::name(
        m.author.clone(),
        TextStyle::new(BODY_FONT, 900.0).lh(NAME_LINE_H),
        t.text_strong,
    );
    let name = if quiet { name.a11y_hidden() } else { name };
    let name = match m.author_id.clone() {
        Some(id) => {
            let key = author_key("author", pane, &m.ts);
            let grow = Grow {
                left: 0.0,
                right: 0.0,
                top: 2.0 * NAME_GROW,
                bottom: 0.0,
            };
            let open = roomy_opener(name, grow, s, id, key);
            fit::fit(if quiet {
                open.label(m.author.clone())
            } else {
                open
            })
        }
        None => name,
    };
    let key = author_key("author-status", pane, &m.ts);
    let chip = m.author_status.as_ref().map(|c| {
        let chip = name_chip(s, c, key, t);
        if quiet { chip.a11y_hidden() } else { chip }
    });
    status_after(name, chip).children(m.app.then(|| {
        let badge = avatar::app_badge(t);
        if quiet { badge.a11y_hidden() } else { badge }
    }))
}

/// A person's picture.
fn photo(
    s: &State,
    key: Option<&MediaKey>,
    label: String,
    size: f32,
    radius: f32,
    font: f32,
    t: &Theme,
) -> El {
    avatar::tile(
        s,
        key,
        label,
        size,
        radius,
        font,
        (t.badge_text, t.badge_bg),
    )
}

/// The status, local time and presence lines of the card and the full profile, keyed
/// `<prefix>-...`.
#[allow(clippy::too_many_arguments)]
fn facts(
    s: &State,
    prefix: &str,
    user_id: &str,
    status: Option<(&EmojiRef, &str, &str)>,
    status_label: &str,
    local_time_label: &str,
    presence: Option<Presence>,
    ring: Color,
    t: &Theme,
) -> Vec<El> {
    let mut out = Vec::new();
    if let Some((e, status, until)) = status {
        let line = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(status_chip(
                s,
                e,
                status_label,
                STATUS_EMOJI,
                format!("{prefix}-status-emoji"),
                t,
            ))
            .child(
                text(status.to_string())
                    .font(TextStyle::new(TEXT_FONT, 400.0))
                    .color(t.text_strong)
                    .wrap_anywhere()
                    .shrink(),
            );
        out.push(
            col()
                .key(format!("{prefix}-status"))
                .w_full()
                .gap(2.0)
                .child(line)
                .children((!until.is_empty()).then(|| {
                    text(until.to_string())
                        .key(format!("{prefix}-status-until"))
                        .font(TextStyle::new(TEXT_FONT, 400.0))
                        .color(t.text_secondary)
                        .wrap_anywhere()
                        .w_full()
                })),
        );
    }
    if !local_time_label.is_empty() {
        out.push(info_row(
            &format!("{prefix}-local-time"),
            icon(&icons::CLOCK_16, 16.0).color(t.text_secondary),
            local_time_label,
            t,
        ));
    }
    if let Some(presence) = presence {
        let d = Dot {
            place: Place::Pane,
            size: 10.0,
            ring: 0.0,
            ring_color: ring,
            away_ink: t.text_secondary,
        };
        out.push(info_row(
            &format!("{prefix}-presence"),
            avatar::dot(user_id, presence, d, t),
            avatar::presence_word(presence),
            t,
        ));
    }
    out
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

/// The "VIP" toggle of a profile; without writes a quiet tag on a VIP, else nothing. `key` is
/// the toggle's, `{key}-tag` the tag's.
fn vip_control(key: &str, user: &str, vip: bool, can_change: bool, t: &Theme) -> Option<El> {
    if !can_change {
        return vip.then(|| {
            row().h(MODAL_BUTTON_H).center_y().child(
                row()
                    .key(format!("{key}-tag"))
                    .px(6.0)
                    .py(2.0)
                    .radius(4.0)
                    .fill(t.tile_bg)
                    .child(
                        text("VIP")
                            .font(TextStyle::new(VIP_FONT, 700.0))
                            .color(t.text_secondary),
                    ),
            )
        });
    }
    let label = if vip {
        "Remove from VIPs"
    } else {
        "Add to VIPs"
    };
    let (ink, glyph) = if vip {
        (Color::WHITE, &icons::STAR_FILLED_14)
    } else {
        (t.text_strong, &icons::STAR_14)
    };
    let mut button = row()
        .key(key.to_string())
        .role("button")
        .label(label)
        .help(label)
        .h(MODAL_BUTTON_H)
        .px(MODAL_BUTTON_PAD_X)
        .gap(z(4.0))
        .radius(MODAL_BUTTON_RADIUS)
        .center()
        .child(icon(glyph, z(12.0)).color(ink))
        .child(
            text("VIP")
                .font(TextStyle::new(MODAL_BUTTON_FONT, 700.0))
                .color(ink)
                // Named by the button.
                .a11y_hidden(),
        );
    // Pressed: filled. The border stays so the two are one size.
    button = if vip {
        t.off_fill(button)
            .fill(t.accent_blue)
            .border(z(0.8), t.accent_blue)
    } else {
        button.fill(t.pane_bg).border(z(0.8), t.composer_border)
    };
    let user = user.to_string();
    let toggle = move |s: &mut State| {
        s.command(Command::Vip(VipCommand::Set {
            user: user.clone(),
            vip: !vip,
        }))
    };
    let hover = if vip { t.hover_send } else { t.hover_pane };
    Some(clickable(button, hover, Some(toggle)).press_on_return())
}
