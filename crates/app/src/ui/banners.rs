//! The status banners under the channel header: one slot, the most important notice.

use super::{
    Slot, State,
    clickable::{clickable, roomy_inner, tall},
    icons,
    switcher::fade_through_slot,
    theme::*,
};
use rune::{Color, El, TextStyle, Tx, icon, row, spacer, text};
use slack_core::{Status, UpdateNotice, ViewState, session_ended_text};

/// The slot holding the banner to show, if any.
pub(super) fn slot(s: &State, v: &ViewState, t: &Theme) -> El {
    let banner = match &v.status {
        _ if s.signin_failed => Some((
            "banner-signin",
            banner(
                "banner-signin",
                "alert",
                s.signin_failed_text,
                t.danger_fill,
                t.on_danger,
                Some((
                    "Dismiss",
                    Some(|s: &mut State, tx: &mut Tx| {
                        s.signin_failed = false;
                        s.focus_rest(s.pane(Slot::Channel), tx);
                    }),
                )),
                t,
            ),
        )),
        // One of several workspaces: the only one gets the sign-in screen.
        Status::SignedOut { by_user: false } => Some((
            "banner-ended",
            banner(
                "banner-ended",
                "alert",
                &session_ended_text(&v.workspace_name),
                t.danger_fill,
                t.on_danger,
                Some((
                    "Sign in again",
                    s.can_add_workspace()
                        .then_some(|s: &mut State, _: &mut Tx| s.add_workspace()),
                )),
                t,
            ),
        )),
        Status::Offline => Some((
            "banner-offline",
            banner(
                "banner-offline",
                "alert",
                "Offline, showing cached messages",
                t.highlight_yellow,
                t.text_body,
                RETRY,
                t,
            ),
        )),
        Status::Error(msg) => Some((
            "banner-error",
            banner(
                "banner-error",
                "alert",
                msg,
                t.danger_fill,
                t.on_danger,
                RETRY,
                t,
            ),
        )),
        // The live connection is down: the same banner, no button (D21).
        _ if v.connecting_banner => Some((
            "banner-connecting",
            banner(
                "banner-connecting",
                "status",
                "Connecting to Slack",
                t.highlight_yellow,
                t.text_body,
                None,
                t,
            ),
        )),
        // Lowest priority: the notice only shows when nothing else needs the slot (D3).
        _ => s
            .updates
            .as_ref()
            .and_then(|u| u.notice())
            .map(|n| ("banner-update", update_banner(n, t))),
    };
    fade_through_slot(banner.map(|(id, b)| (id.to_string(), b)))
        .key("banner-slot")
        .w_full()
}

/// A banner's button: its label and what it does, `None` while it cannot.
type BannerButton = Option<(&'static str, Option<fn(&mut State, &mut Tx)>)>;

const RETRY: BannerButton = Some(("Try again", Some(|s, _| s.retry())));

/// `role` is `alert` for a failure the user must hear (sign-in, offline, error), `status` for
/// a notice.
fn banner(
    key: &'static str,
    role: &'static str,
    msg: &str,
    fill: Color,
    color: Color,
    button: BannerButton,
    t: &Theme,
) -> El {
    let font = TextStyle::new(SECONDARY_FONT, 400.0);
    let bar = row()
        .key(key)
        .w_full()
        .px(GUTTER)
        .py(z(4.0))
        .gap(z(12.0))
        .center_y()
        .fill(fill)
        .role(role)
        .label(msg.to_string())
        .child(
            text(msg.to_string())
                .font(font)
                .color(color)
                .wrap()
                .min_w(0.0)
                .grow(1.0),
        );
    let Some((label, action)) = button else {
        return bar;
    };
    // On the red bar the theme's blue ring would not show.
    // There the white ring stands off the button, which is white too.
    let (ring, offset) = if fill == t.danger_fill {
        (t.on_danger, RING_GAP)
    } else {
        (t.focus_ring, t.ring_offset)
    };
    let drawn = row().px(z(8.0)).py(z(2.0)).fill(t.pane_bg).child(
        text(label)
            .font(TextStyle::new(SECONDARY_FONT, 600.0))
            .color(t.text_strong)
            .a11y_hidden(),
    );
    let target = row()
        .key(format!("{key}-retry"))
        .role("button")
        .label(label)
        .focus_ring(RING_W, offset, ring);
    bar.child(roomy_inner(
        target,
        drawn,
        tall(),
        z(4.0),
        t.hover_pane,
        action,
    ))
}

/// The update notice: the text, a "View release" link and a dismiss X, in a neutral blue bar.
fn update_banner(n: UpdateNotice, t: &Theme) -> El {
    let ink = t.on_accent;
    let msg = n.text();
    let (version, url) = (n.version, n.url);
    let link = clickable(
        row()
            .key("banner-update-link")
            .role("link")
            .focus_ring(RING_W, t.ring_offset, ink)
            .px(z(4.0))
            .radius(z(4.0))
            .child(
                text("View release")
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(ink),
            ),
        t.hover_on_accent,
        Some(move |_: &mut State, tx: &mut Tx| {
            let _ = tx.open_url(&url);
        }),
    );
    let dismiss = clickable(
        row()
            .key("banner-update-dismiss")
            .role("button")
            .focus_ring(RING_W, t.ring_offset, ink)
            .label("Dismiss update notice")
            .help("Dismiss update notice")
            .size(z(20.0), z(20.0))
            .radius(z(4.0))
            .center()
            .child(icon(&icons::CLOSE_14, z(10.0)).color(ink)),
        t.hover_on_accent,
        Some(move |s: &mut State, tx: &mut Tx| {
            if let Some(u) = &s.updates {
                u.dismiss(&version);
                s.focus_rest(s.pane(Slot::Channel), tx);
            }
        }),
    );
    banner("banner-update", "status", &msg, t.accent_blue, ink, None, t)
        .child(link)
        .child(spacer())
        .child(dismiss)
}

#[cfg(test)]
mod tests {
    use super::super::{Signin, view};
    use super::*;
    use rune::{ElementInfo, Env, Runtime};

    fn find(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
        let mut els = rt.elements().into_iter();
        els.find(|e| e.key.as_deref() == Some(key) && !e.exiting)
    }

    /// The banner that stays keeps the focus on its button when the status changes under it.
    #[test]
    fn a_banner_button_still_on_screen_keeps_the_focus() {
        let mut s = State::demo(None, false, chrono_tz::Tz::UTC, None);
        s.signin_failed = true;
        s.edit_view(|v| v.status = Status::Offline);
        let mut rt = Runtime::new(s, view, (1200.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.5);
        rt.update(|_, tx| tx.focus("banner-signin-retry", true));
        rt.frame(0.1);
        rt.update(|s, tx| {
            let mut v = s.view_state().clone();
            v.status = Status::Ready;
            s.wake_with(v, tx);
        });
        rt.frame(0.1);
        rt.frame(0.5);
        let dismiss = find(&rt, "banner-signin-retry").expect("the banner stays");
        assert!(dismiss.focused);
    }

    /// One of two workspaces ended: the banner names it and its button starts the sign-in.
    #[test]
    fn an_ended_session_offers_to_sign_in_again() {
        let mut s = State::demo(None, false, chrono_tz::Tz::UTC, None);
        s.edit_view(|v| v.status = Status::SignedOut { by_user: false });
        let name = s.view_state().workspace_name.clone();
        let mut rt = Runtime::new(s, view, (1200.0, 800.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.5);
        let bar = find(&rt, "banner-ended").expect("the banner");
        assert_eq!(bar.role, "alert");
        let says = format!("Your Slack session for {name} has ended.");
        assert_eq!(bar.accessible_name, Some(says));
        // The demo has no account to sign in to.
        assert!(find(&rt, "banner-ended-retry").unwrap().disabled);

        rt.state.demo = false;
        rt.invalidate();
        rt.frame(0.1);
        rt.click("banner-ended-retry");
        rt.frame(0.1);
        assert!(rt.state.signin == Signin::Running);
        assert!(
            find(&rt, "banner-ended-retry").unwrap().disabled,
            "one sign-in at a time"
        );
    }
}
