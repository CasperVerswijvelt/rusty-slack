//! The status banners under the channel header: one slot, the most important notice.

use super::{State, clickable::clickable, icons, switcher::fade_through_slot, theme::*};
use rune::{Color, El, TextStyle, Tx, icon, row, spacer, text};
use slack_core::{Status, UpdateNotice, ViewState};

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
                Some(("Dismiss", |s: &mut State| s.signin_failed = false)),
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

/// A banner's button: its label and what it does.
type BannerButton = Option<(&'static str, fn(&mut State))>;

const RETRY: BannerButton = Some(("Try again", |s| s.retry()));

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
    bar.child(clickable(
        row()
            .key(format!("{key}-retry"))
            .role("button")
            .focus_ring(RING_W, offset, ring)
            .px(z(8.0))
            .py(z(2.0))
            .radius(z(4.0))
            .fill(t.pane_bg)
            .child(
                text(label)
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.text_strong),
            ),
        t.hover_pane,
        Some(action),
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
        t.hover_accent,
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
        t.hover_accent,
        Some(move |s: &mut State| {
            if let Some(u) = &s.updates {
                u.dismiss(&version);
            }
        }),
    );
    banner("banner-update", "status", &msg, t.accent_blue, ink, None, t)
        .child(link)
        .child(spacer())
        .child(dismiss)
}
