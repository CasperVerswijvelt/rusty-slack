//! The profile popover (slack-ui.md "Profile popover"). It draws `ViewState::profile`; it shows
//! at once and fades out over `Motion::SHORT`. Esc or a press outside closes it.

use super::{facts, photo, vip_control};
use crate::ui::{State, bounds, modal, switcher::appear_now, theme::*};
use rune::{El, TextStyle, Tx, col, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{Command, ProfileView, initial};

/// Pixels at 100% (slack-ui.md "Profile popover").
const WIDTH: f32 = 300.0;
const PAD: f32 = 12.0;
/// Room kept between the card and the window's edges, top and bottom together.
const WINDOW_GAP: f32 = 16.0;
const RADIUS: f32 = 8.0;
const NAME_FONT: f32 = 18.0;
const TEXT_FONT: f32 = 15.0;
/// What the card keeps around the photo so the name shows without a scroll: the gap to the
/// window, paddings, gaps, the name and two rows of buttons.
const BESIDE_PHOTO: f32 = 190.0;
const PHOTO_MIN: f32 = 96.0;

/// The popover beside the element that opened it, while a profile is open.
pub(crate) fn popover(s: &State, t: &Theme, window_h: f32) -> Option<El> {
    let p = s.view.profile.as_ref()?;
    s.profile_anchor.as_ref()?;
    let opener = s.profile_anchor_rect?;
    let tile = photo(
        s,
        p.avatar.as_ref(),
        initial(&p.name),
        // Smaller in a low window.
        (window_h - BESIDE_PHOTO).clamp(PHOTO_MIN, WIDTH - 2.0 * PAD),
        RADIUS,
        96.0,
        t,
    );
    let tile = row().w_full().center().child(tile);
    let body = col()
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
        }))
        .children(facts(
            s,
            "profile",
            &p.user_id,
            p.status
                .as_ref()
                .map(|(e, text, until)| (e, text.as_str(), until.as_str())),
            &p.status_label,
            &p.local_time_label,
            p.presence,
            t.popup_bg,
            t,
        ));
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
        // Never taller than the window: the photo and text scroll, the buttons stay.
        .max_h(window_h - WINDOW_GAP)
        .child(bounds::scrolling(
            col().w_full().gap(PAD).child(tile).child(body),
        ))
        .child(buttons(p, t))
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

/// Message (opens the direct message) or, on yourself, Update your status; and the full profile.
fn buttons(p: &ProfileView, t: &Theme) -> El {
    let main = if p.is_self {
        modal::button(
            "profile-set-status",
            "Update your status",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, tx: &mut Tx| {
                s.command(Command::CloseProfile);
                s.open.pins_open = None;
                s.open_status_modal(tx);
            },
        )
    } else {
        let user = p.user_id.clone();
        let open = move |s: &mut State, _: &mut Tx| {
            s.command(Command::OpenDm {
                users: vec![user.clone()],
            })
        };
        modal::button_opt(
            "profile-message",
            "Message",
            modal::Kind::Outline,
            modal::MEDIUM,
            t,
            (!p.deactivated).then_some(open),
        )
    };
    let user = p.user_id.clone();
    let full = modal::button(
        "profile-full",
        "View full profile",
        modal::Kind::Outline,
        modal::MEDIUM,
        t,
        move |s: &mut State, tx: &mut Tx| {
            s.open_full_profile(&user, tx);
            // The card goes: to the first control of the profile.
            if tx.focus_visible() {
                tx.focus_when_shown("full-profile-close", true);
            }
        },
    );
    let top = row().w_full().gap(8.0).child(main.grow(1.0));
    match vip_control("profile-vip", &p.user_id, p.vip, p.vip_can_change, t) {
        // Three do not fit the card in one line.
        Some(vip) => col()
            .w_full()
            .gap(8.0)
            .child(top.child(vip))
            .child(full.w_full()),
        None => top.child(full.grow(1.0)),
    }
}
