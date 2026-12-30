//! The viewer's chrome: the header, close, rotate and zoom, download and the menu, and the
//! glyph buttons they are made of (the clip bar uses them too).

use super::super::{
    State, avatar,
    clickable::{clickable, waiting},
    file_actions::edit_item,
    file_delete::{self, AskedAt},
    files::{download_parts, download_waits, open_command},
    icons,
    menu::{Anchor, Item, Menu},
    theme::*,
};
use super::{CLOSE_KEY, MENU_KEY, white};
use rune::{Color, Drag, El, Icon, Phase, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::Placement;
use slack_core::{Command, ImageViewer, ViewerKind, initial};
use std::time::{SystemTime, UNIX_EPOCH};

/// Sizes in logical px at 100%, as measured in `docs/reference/viewer.md`: no `z()`.
pub(super) const EDGE: f32 = 12.5;
const AVATAR: f32 = 36.0;
const AVATAR_RADIUS: f32 = 6.0;
const HEADER_GAP: f32 = 8.0;
const NAME_FONT: f32 = 14.0;
const SUB_FONT: f32 = 12.0;
/// A glyph button's box.
pub(super) const BUTTON: f32 = 32.0;
const CLOSE_GLYPH: f32 = 14.0;
/// Close's inset from the right edge.
const CLOSE_RIGHT: f32 = 10.5;
const GLYPH: f32 = 16.0;
const BOTTOM: f32 = 10.5;
const BOX_H: f32 = 31.5;
const ROTATE_W: f32 = 35.0;
const ZOOM_W: f32 = 126.0;
const BOX_GAP: f32 = 8.0;
pub(in crate::ui) const GLYPH_RADIUS: f32 = 6.0;
const SLIDER_W: f32 = 54.0;
const KNOB: f32 = 12.5;
const TRACK_H: f32 = 1.0;
const MENU_W: f32 = 221.0;
/// The height of the gradient behind the header and behind the controls.
const SCRIM_H: f32 = 96.0;
/// The dark line around the white ring.
pub(in crate::ui) const RING_EDGE: f32 = 1.0;

/// The wash of a glyph button under the pointer.
pub(in crate::ui) fn bar_hover() -> Color {
    white(0x26)
}

/// A plain glyph button over the image: no fill, a light wash on hover. No action renders it
/// disabled.
pub(super) fn glyph_button<M>(
    t: &Theme,
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    action: Option<impl rune::IntoPressHandler<M>>,
) -> El {
    let b = glyph_box(key, label, icon(glyph, size).color(Color::WHITE));
    clickable(
        dark_ring(b.help(label.to_string()), GLYPH_RADIUS, t),
        bar_hover(),
        action,
    )
}

/// The ring on the viewer's dark surfaces and over a picture: white, with a dark line outside
/// it for a white picture. `radius` is the corner radius of `e`.
pub(in crate::ui) fn dark_ring(e: El, radius: f32, t: &Theme) -> El {
    // An element has one ring: the line is a second one, on a part that covers `e`.
    let edge = el()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .a11y_hidden()
        .focus_ring(RING_EDGE, t.ring_offset + RING_W, Color::srgba(0x000000ff));
    e.focus_ring(RING_W, t.ring_offset, Color::WHITE)
        .child(edge)
}

/// The box of a glyph button around `glyph`.
pub(in crate::ui) fn glyph_box(key: &str, label: &str, glyph: El) -> El {
    row()
        .key(key.to_string())
        .role("button")
        .label(label)
        .size(BUTTON, BUTTON)
        .radius(GLYPH_RADIUS)
        .center()
        .child(glyph)
}

/// A rounded box with a hairline edge around controls.
fn boxed(key: &str, w: f32) -> El {
    row()
        .key(key.to_string())
        .w(w)
        .h(BOX_H)
        .radius(GLYPH_RADIUS)
        .border(1.0, white(0x2e))
        .center_y()
}

/// A black gradient at the top or bottom edge, so the header and the controls stay readable over
/// a zoomed image. `6.png` does not show one clearly, so this is a subtle one of our own.
pub(super) fn scrim(top: bool) -> El {
    let (clear, dark) = (Color::srgba(0x00000000), Color::srgba(0x00000099));
    let e = el().key(if top {
        "viewer-scrim-top"
    } else {
        "viewer-scrim-bottom"
    });
    if top {
        e.pin(Some(0.0), Some(0.0), Some(0.0), None)
            .h(SCRIM_H)
            .gradient(dark, clear)
    } else {
        e.pin(Some(0.0), None, Some(0.0), Some(0.0))
            .h(SCRIM_H)
            .gradient(clear, dark)
    }
}

/// Sender, then how long ago and the file name, top left.
pub(super) fn header(s: &State, v: &ImageViewer, t: &Theme) -> El {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    row()
        .key("viewer-header")
        // It ends before Close, so a long name is cut there.
        .pin(
            Some(EDGE),
            Some(EDGE),
            Some(CLOSE_RIGHT + BUTTON + HEADER_GAP),
            None,
        )
        .gap(HEADER_GAP)
        .center_y()
        .child(match &v.avatar_emoji {
            Some(e) => avatar::of_emoji(s, e, AVATAR, &v.ts, t),
            None => avatar::tile(
                s,
                v.avatar.as_ref(),
                initial(&v.sender),
                AVATAR,
                AVATAR_RADIUS,
                NAME_FONT,
                (t.badge_text, t.badge_bg),
            ),
        })
        .child(
            col()
                .shrink()
                .min_w(0.0)
                .child(
                    text(v.sender.clone())
                        .font(TextStyle::new(NAME_FONT, 700.0))
                        .color(Color::WHITE)
                        .truncate(),
                )
                .child(
                    row()
                        .min_w(0.0)
                        .gap(HEADER_GAP)
                        .child(
                            text(v.subtitle(now))
                                .font(TextStyle::new(SUB_FONT, 400.0))
                                .color(Color::WHITE)
                                .shrink()
                                .min_w(0.0)
                                .truncate(),
                        )
                        .children(s.step_count().map(|count| {
                            text(count)
                                .key("viewer-count")
                                .font(TextStyle::new(SUB_FONT, 400.0))
                                .color(Color::WHITE)
                        })),
                ),
        )
}

pub(super) fn close_button(t: &Theme) -> El {
    glyph_button(
        t,
        CLOSE_KEY,
        "Close",
        &icons::CLOSE_14,
        CLOSE_GLYPH,
        Some(|s: &mut State, tx: &mut Tx| s.close_viewer(tx)),
    )
    .pin(None, Some(9.75), Some(CLOSE_RIGHT), None)
}

/// Rotate (not for a PDF), and zoom out, the slider and zoom in, bottom left. Zoom out and in
/// are disabled where they would change nothing.
pub(super) fn controls(v: &ImageViewer, room: (f32, f32), t: &Theme) -> El {
    let out = (!v.zoom.is_fit(room)).then_some(move |s: &mut State, tx: &mut Tx| {
        s.edit_viewer(tx, true, |v| v.zoom.step(-1, room));
    });
    let into = v
        .zoom
        .can_zoom_in(room)
        .then_some(move |s: &mut State, tx: &mut Tx| {
            s.edit_viewer(tx, true, |v| v.zoom.step(1, room));
        });
    let travel = SLIDER_W - KNOB;
    let pdf = v.kind == ViewerKind::Pdf;
    let knob = el()
        .key("viewer-zoom-knob")
        .absolute(v.zoom.fraction(room) * travel, (BUTTON - KNOB) / 2.0)
        .size(KNOB, KNOB)
        .radius(KNOB / 2.0)
        .fill(Color::srgba(0x1c99ceff));
    let (min, max) = v.zoom.percent_range(room);
    let slider = dark_ring(el(), 0.0, t)
        .key("viewer-zoom-slider")
        .role("slider")
        .label("Zoom")
        .size(SLIDER_W, BUTTON)
        .range_value(v.zoom.percent(room).into(), min.into(), max.into())
        .a11y_value(v.zoom.percent_text(room))
        // On a PDF Page Up and Page Down turn the page, here as anywhere in the view.
        .on_step(move |s: &mut State, delta, tx| {
            if pdf && delta.abs() > 1 {
                s.turn_pdf(-delta.signum());
            } else {
                s.edit_viewer(tx, true, |v| v.zoom.step_key(delta, room));
            }
        })
        .on_step_limit(move |s: &mut State, to_end, tx| {
            let end = if to_end { 1.0 } else { 0.0 };
            s.edit_viewer(tx, true, |v| v.zoom.zoom_to_fraction(end, room));
        })
        // A drag does not leave the focus on it.
        .keyboard_focus_only()
        .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
            if d.phase != Phase::Up {
                let t = ((d.x - KNOB / 2.0) / travel).clamp(0.0, 1.0);
                s.edit_viewer(tx, false, |v| v.zoom.zoom_to_fraction(t, room));
            }
        })
        .child(
            el().absolute(0.0, (BUTTON - TRACK_H) / 2.0)
                .size(SLIDER_W, TRACK_H)
                .fill(Color::srgba(0x35363aff)),
        )
        .child(knob);
    row()
        .key("viewer-controls")
        .pin(Some(EDGE), None, None, Some(BOTTOM))
        .gap(BOX_GAP)
        .children((!pdf).then(|| {
            boxed("viewer-rotate-box", ROTATE_W)
                .center()
                .child(glyph_button(
                    t,
                    "viewer-rotate",
                    "Rotate",
                    &icons::ROTATE,
                    GLYPH,
                    Some(move |s: &mut State, tx: &mut Tx| {
                        s.edit_viewer(tx, true, |v| v.zoom.rotate(room));
                    }),
                ))
        }))
        .child(
            boxed("viewer-zoom-box", ZOOM_W)
                .child(glyph_button(
                    t,
                    "viewer-zoom-out",
                    "Zoom out",
                    &icons::MINUS,
                    GLYPH,
                    out,
                ))
                .child(slider)
                .child(glyph_button(
                    t,
                    "viewer-zoom-in",
                    "Zoom in",
                    &icons::PLUS,
                    GLYPH,
                    into,
                )),
        )
}

/// Where a video's bar sits: from the left edge to the actions.
pub(super) fn clip_slot(bar: El) -> El {
    col()
        .key("viewer-controls")
        .pin(
            Some(EDGE),
            None,
            Some(14.5 + 2.0 * BUTTON + BOX_GAP),
            Some(BOTTOM),
        )
        .h(BOX_H)
        .child(bar)
}

/// Download and the menu, bottom right.
pub(super) fn actions(s: &State, v: &ImageViewer, t: &Theme) -> El {
    row()
        .key("viewer-actions")
        .pin(None, None, Some(14.5), Some(10.25))
        .children(action_buttons(s, v, t))
}

/// The Download and More buttons. A text's sit at the top, so its menu opens downwards.
pub(super) fn action_buttons(s: &State, v: &ImageViewer, t: &Theme) -> [El; 2] {
    let (label, glyph, action) = download_parts(s, &v.channel, &v.ts, &v.file_id);
    // A picture from a link or a block has no file: Download would only fail.
    let action = action.filter(|_| v.downloadable && s.can_still_download(v));
    let viewer = v.clone();
    let placement = if v.kind == ViewerKind::Text {
        Placement::BottomEnd
    } else {
        Placement::TopEnd
    };
    let download = match download_waits(s, &v.channel, &v.ts, &v.file_id) {
        true => {
            let face = icon(glyph, GLYPH).color(Color::WHITE);
            let b = glyph_box("viewer-download", label, face).help(label);
            waiting(dark_ring(b, GLYPH_RADIUS, t)).opacity(DISABLED_OPACITY)
        }
        false => glyph_button(t, "viewer-download", label, glyph, GLYPH, action),
    };
    [
        download,
        glyph_button(
            t,
            "viewer-more",
            "More actions",
            &icons::MORE,
            GLYPH,
            Some(move |s: &mut State| {
                let menu = more_menu(s, &viewer, placement);
                s.open_menu(menu);
            }),
        )
        .has_popup(rune::HasPopup::Menu),
    ]
}

/// The `...` menu: View thread (for a message in a thread), Open (once downloaded) and Copy
/// link to file (when Slack gave the file's page).
fn more_menu(s: &State, v: &ImageViewer, placement: Placement) -> Menu {
    let mut items = Vec::new();
    if let Some(root) = v.thread_ts.clone() {
        let channel = v.channel.clone();
        items.push(Item::new("viewer-menu-thread", "View thread").on(
            move |s: &mut State, tx: &mut Tx| {
                s.close_viewer(tx);
                s.command(Command::OpenThread {
                    channel: channel.clone(),
                    ts: root.clone(),
                });
            },
        ));
    }
    let mut open = Item::new("viewer-menu-open", "Open");
    if let Some(command) = open_command(s, &v.channel, &v.ts, &v.file_id) {
        open = open.on(move |s: &mut State, _: &mut Tx| s.command(command.clone()));
    }
    items.push(open);
    items.push(Item::separator());
    let mut copy = Item::new("viewer-menu-copy", "Copy link to file");
    if let Some(link) = v.permalink.clone().filter(|_| !s.viewer_deleted(v)) {
        copy = copy.on(move |s: &mut State, tx: &mut Tx| {
            s.copy_text(link.clone(), tx);
            s.command(Command::ShowToast {
                text: "Link copied".into(),
            });
        });
    }
    items.push(copy);
    if let Some(image) = v.copy.clone().filter(|_| !s.viewer_deleted(v)) {
        items.push(
            Item::new("viewer-menu-copy-image", "Copy image")
                .on(move |s: &mut State, tx: &mut Tx| s.copy_image(image.clone(), tx)),
        );
    }
    if let Some(url) = s.view_state().edit_url(&v.file_id) {
        items.push(edit_item(
            "viewer-menu-edit",
            "Edit in browser",
            url.to_string(),
        ));
    }
    if let Some(name) = s.view_state().own_file_name(&v.file_id) {
        items.push(Item::separator());
        items.push(file_delete::item(
            "viewer-menu-delete",
            "Delete file",
            &v.file_id,
            name,
            AskedAt::Viewer,
        ));
    }
    Menu::new(
        MENU_KEY,
        Anchor::Element {
            key: "viewer-more".into(),
            placement,
            gap: 2.0,
        },
        items,
    )
    .width(MENU_W)
}
