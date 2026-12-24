//! The image viewer (`docs/reference/viewer.md`; a video clip opens in it too, `clip_large`): a full-window dark scrim with the image fitted
//! to the window (never past its natural size). Over it: the sender and file at the top left,
//! close at the top right, rotate and a zoom slider at the bottom left, download and a menu at
//! the bottom right. They fade out when the pointer leaves the viewer. Which file is open, the
//! fit, the zoom, the pan and the turn are `slack_core`'s (`ImageViewer`); this draws them.
//!
//! The image flies between its place in the chat and its place here (`El::matched`,
//! `Motion::VIEWER`) while the scrim fades; with the chat image gone from the tree (scrolled
//! away), closing is the fade alone. A click on the image toggles fit and a zoom in (`Zoom::toggle_at`), scroll and pinch
//! zoom around the pointer, a drag pans. Esc, Close or a press on the scrim closes it and the
//! focus returns to the image it was opened from.

use super::{
    Pane, State, avatar,
    clickable::clickable,
    clip_large, clips,
    files::{download_parts, open_command, overlay_dark},
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    switcher::viewer_layer,
    theme::*,
};
use rune::{
    Color, Drag, El, Icon, Image, KeyEvent, MagnifyEvent, Phase, SurfaceFit, TextStyle, Tx,
    WheelEvent, col, el, icon, row, text,
};
use rune_kit::Placement;
use slack_core::{Command, ImageViewer, MediaKey, initial, pinch_factor, wheel_factor};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Sizes in logical px at 100%, as measured in `docs/reference/viewer.md`: no `z()`.
const EDGE: f32 = 12.5;
const AVATAR: f32 = 36.0;
const AVATAR_RADIUS: f32 = 6.0;
const HEADER_GAP: f32 = 8.0;
const NAME_FONT: f32 = 14.0;
const SUB_FONT: f32 = 12.0;
/// A glyph button's box.
const BUTTON: f32 = 32.0;
const CLOSE_GLYPH: f32 = 14.0;
const GLYPH: f32 = 16.0;
const BOTTOM: f32 = 10.5;
const BOX_H: f32 = 31.5;
const ROTATE_W: f32 = 35.0;
const ZOOM_W: f32 = 126.0;
const BOX_GAP: f32 = 8.0;
const BOX_RADIUS: f32 = 6.0;
const SLIDER_W: f32 = 54.0;
const KNOB: f32 = 12.5;
const TRACK_H: f32 = 1.0;
const MENU_W: f32 = 221.0;
/// Room kept clear of the chrome above and below the image, and at its sides.
const STAGE_PAD_Y: f32 = 56.0;
const STAGE_PAD_X: f32 = 24.0;

/// Key of the Close button.
pub(super) const CLOSE_KEY: &str = "viewer-close";
const MENU_KEY: &str = "viewer-menu";

/// The id the chat image and the viewer image share, so the one flies to the other. The pane is
/// in it: a file in both the channel and the thread flies from the image that was clicked.
pub(super) fn matched_id(pane: Pane, file_id: &str) -> String {
    format!("viewer-image-{}{file_id}", pane.prefix())
}

/// The panel is inset from the window by this on the left, right and bottom, and sits below the
/// title bar (`docs/reference/viewer.md`).
const PANEL_INSET: f32 = 27.0;
const PANEL_RADIUS: f32 = 12.0;
/// The height of the gradient behind the header and behind the controls.
const SCRIM_H: f32 = 96.0;

/// The panel's size in a window of `size`.
fn panel_size(size: (f32, f32)) -> (f32, f32) {
    (
        size.0 - 2.0 * PANEL_INSET,
        size.1 - TITLE_BAR_H - PANEL_INSET,
    )
}

/// The room the image fits in, for a window of `size`.
fn avail(size: (f32, f32)) -> (f32, f32) {
    let (w, h) = panel_size(size);
    (w - 2.0 * STAGE_PAD_X, h - 2.0 * STAGE_PAD_Y)
}

/// The wash of a glyph button under the pointer.
pub(super) fn bar_hover() -> Color {
    white(0x26)
}

/// White at `alpha` of 255.
fn white(alpha: u32) -> Color {
    Color::srgba(0xffffff00 | alpha)
}

impl State {
    /// Opens the viewer on `viewer`. Nothing opens over another modal.
    pub(super) fn open_viewer(&mut self, viewer: ImageViewer, pane: Pane, tx: &mut Tx) {
        if self.begin_modal().is_none() {
            return;
        }
        self.viewer = Some(viewer);
        self.viewer_pane = pane;
        // The ring shows only when the keyboard opened it.
        tx.focus(CLOSE_KEY, tx.focus_visible());
    }

    /// Closes the viewer; the focus goes back to what it was opened from.
    fn close_viewer(&mut self, tx: &mut Tx) {
        self.close_menu_keyed(MENU_KEY);
        if let Some(v) = self.viewer.take() {
            if v.video {
                tx.focus(self.clip_return_key(&v), tx.focus_visible());
            } else {
                tx.focus(format!("preview-open-{}", v.file_id), false);
            }
        }
    }

    /// Changes the viewer. A button or a click eases the size; a scroll, a pinch or a drag
    /// follows the pointer at once.
    fn edit_viewer(&mut self, tx: &mut Tx, eased: bool, f: impl FnOnce(&mut ImageViewer)) {
        if let Some(v) = self.viewer.as_mut() {
            f(v);
        }
        if eased {
            tx.motion_curve(Motion::size(Motion::MEDIUM));
        } else {
            tx.instant();
        }
    }

    /// Whether the viewer is open on file `id`, opened from `pane`.
    pub(super) fn viewer_shows(&self, pane: Pane, id: &str) -> bool {
        self.viewer_pane == pane && self.viewer.as_ref().is_some_and(|v| v.file_id == id)
    }

    /// The open viewer's file (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_file(&self) -> Option<&str> {
        self.viewer.as_ref().map(|v| v.file_id.as_str())
    }

    /// The open viewer's zoom in percent for a window of `size` (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_percent(&self, size: (f32, f32)) -> Option<u32> {
        self.viewer.as_ref().map(|v| v.zoom.percent(avail(size)))
    }

    /// The key of the image the open viewer draws from, if any is decoded (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_drawn_key(&self, size: (f32, f32)) -> Option<String> {
        let v = self.viewer.as_ref()?;
        picture(self, v, avail(size)).map(|(k, _)| k.0)
    }

    /// Whether the open viewer's own (not original) image is decoded now (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_thumbnail_decoded(&self) -> bool {
        let v = self.viewer.as_ref();
        v.is_some_and(|v| self.image_if_loaded(&v.key).is_some())
    }

    /// Gives the open viewer its own image, an original to swap in and a loaded size (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_set_images(&mut self, key: &str, original: Option<&str>, loaded: (u32, u32)) {
        if let Some(v) = self.viewer.as_mut() {
            v.key = MediaKey(key.into());
            v.placeholder = None;
            v.original = original.map(|k| MediaKey(k.into()));
            v.loaded = loaded;
        }
    }

    /// The open viewer's turn in quarter turns clockwise (tests).
    #[cfg(feature = "test-support")]
    pub fn viewer_turns(&self) -> Option<i32> {
        self.viewer
            .as_ref()
            .map(|v| (v.zoom.radians() / std::f32::consts::FRAC_PI_2).round() as i32)
    }
}

/// A plain glyph button over the image: no fill, a light wash on hover. No action renders it
/// disabled.
pub(super) fn glyph_button<M>(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    action: Option<impl rune::IntoPressHandler<M>>,
) -> El {
    let b = glyph_box(key, label, icon(glyph, size).color(Color::WHITE));
    clickable(b.help(label.to_string()), bar_hover(), action)
}

/// The box of a glyph button around `glyph`.
pub(super) fn glyph_box(key: &str, label: &str, glyph: El) -> El {
    row()
        .key(key.to_string())
        .role("button")
        .label(label)
        .size(BUTTON, BUTTON)
        .radius(BOX_RADIUS)
        .center()
        .child(glyph)
}

/// A rounded box with a hairline edge around controls.
fn boxed(key: &str, w: f32) -> El {
    row()
        .key(key.to_string())
        .w(w)
        .h(BOX_H)
        .radius(BOX_RADIUS)
        .border(1.0, white(0x2e))
        .center_y()
}

/// The viewer over a window of `size`, while one is open.
pub(super) fn view(s: &State, t: &Theme, size: (f32, f32)) -> Option<El> {
    let v = s.viewer.as_ref()?;
    let room = avail(size);
    let (w, h) = v.zoom.size(room);
    let (ox, oy) = v.zoom.offset(room);
    let panel = panel_size(size);
    let mut image = el()
        .key("viewer-image")
        .matched(matched_id(s.viewer_pane, &v.file_id))
        .matched_motion(Motion::viewer_flight())
        .absolute((panel.0 - w) / 2.0 + ox, (panel.1 - h) / 2.0 + oy)
        .w(w)
        .h(h)
        .radius(z(4.0))
        .center()
        .rotate(v.zoom.radians())
        .rotate_motion(Motion::size(Motion::MEDIUM));
    // A video does not zoom or pan: a click plays or pauses it.
    if !v.video {
        image = image.on_drag(
            move |s: &mut State, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Down => s.edit_viewer(tx, false, |v| v.zoom.begin_pan(room)),
                Phase::Move => s.edit_viewer(tx, false, |v| v.zoom.pan_to((d.dx, d.dy), room)),
                // Core says whether the pointer stayed near its start the whole way.
                Phase::Up
                    if !d.escaped && s.viewer.as_ref().is_some_and(|v| v.zoom.was_click()) =>
                {
                    s.edit_viewer(tx, true, |v| v.zoom.toggle_at((d.x, d.y), room));
                }
                _ => {}
            },
        );
    }
    // A video without a still has nothing to load.
    let shown = (!v.key.0.is_empty())
        .then(|| picture(s, v, room).map(|(_, img)| img))
        .flatten();
    image = match shown {
        Some(img) => image.pixels_fit(img.pixels(), SurfaceFit::Fill),
        None if v.video => image.fill(overlay_dark()),
        None => image.fill(t.pane_bg_raised),
    };
    if v.video {
        image = clip_large::video(s, v, image);
    } else if s.image_failed(&v.key) {
        image = image.child(
            text("Could not load the full image")
                .font(TextStyle::new(SECONDARY_FONT, 600.0))
                .color(Color::WHITE)
                .px(z(10.0))
                .py(z(6.0))
                .radius(z(6.0))
                .fill(white(0x26)),
        );
    }
    // A scroll or a pinch anywhere zooms around the pointer: the event's point is in the stage's
    // own coordinates, so measured from the panel's centre.
    let centre = (panel.0 / 2.0, panel.1 / 2.0);
    let around = move |x: f32, y: f32| (x - centre.0, y - centre.1);
    let mut stage = el()
        .key("viewer-stage")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .clip_soft(0.0)
        .on_press(|s: &mut State, tx: &mut Tx| s.close_viewer(tx));
    if !v.video {
        stage = stage
            .on_wheel(move |s: &mut State, e: WheelEvent, tx: &mut Tx| {
                s.edit_viewer(tx, false, |v| {
                    v.zoom.zoom_by(wheel_factor(e.dy), around(e.x, e.y), room);
                });
                true
            })
            .on_magnify(move |s: &mut State, e: MagnifyEvent, tx: &mut Tx| {
                s.edit_viewer(tx, false, |v| {
                    v.zoom
                        .zoom_by(pinch_factor(e.delta), around(e.x, e.y), room);
                });
                true
            });
    }
    let stage = stage.child(image);
    // The chrome rests invisible and shows while the pointer (or the keyboard) is in the viewer.
    let kept = s.menu_is_keyed(MENU_KEY);
    let chrome = move |e: El| {
        e.group_opacity(if kept { 1.0 } else { 0.0 }, 1.0)
            .group_motion(
                Motion::fade(Motion::SHORT, Duration::ZERO),
                Motion::fade(Motion::SHORT, Duration::ZERO),
            )
    };
    let panel_el = el()
        .key("viewer-panel")
        .pin(
            Some(PANEL_INSET),
            Some(TITLE_BAR_H),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .fill(Color::srgba(0x070910ff))
        .radius(PANEL_RADIUS)
        .clip_rounded(PANEL_RADIUS)
        .child(stage)
        .child(chrome(scrim(true)))
        .child(chrome(scrim(false)))
        .child(chrome(header(s, v, t)))
        .child(chrome(close_button()))
        // A video's bar shows with the video, not with the whole layer.
        .children(if v.video {
            clip_large::controls(s, v, t).map(clip_slot)
        } else {
            Some(chrome(controls(v, room)))
        })
        .child(chrome(actions(s, v)))
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(PANEL_RADIUS)
                .border(1.0, white(0x21)),
        );
    // The dimmed backdrop covers the window; a press on it closes the viewer.
    let layer = el()
        .key("viewer")
        .role("dialog")
        .label(format!(
            "{} {}",
            if v.video { "Video" } else { "Image" },
            v.name
        ))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::srgba(0x000000b3))
        .hover_group()
        .on_press(|s: &mut State, tx: &mut Tx| s.close_viewer(tx))
        .child(panel_el);
    let layer = if v.video {
        // Space, unless a focused button took it.
        layer.key_layer(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let space = clips::is_space(ev);
            if space {
                s.toggle_large_clip();
            }
            space
        })
    } else {
        layer
    };
    Some(viewer_layer(
        layer.modal_tx(true, |s: &mut State, tx: &mut Tx| s.close_viewer(tx)),
    ))
}

/// What the image draws from, with its key. The original, once it is decoded, stays the picture
/// however far the zoom drops: the thumbnail and the inline preview may be evicted by then (an
/// original is large), and a flat box would flash. It loads only while the zoom wants it. Else
/// the full image, else the inline preview that stands in while it loads.
fn picture(s: &State, v: &ImageViewer, room: (f32, f32)) -> Option<(MediaKey, Image)> {
    let original = v.original.as_ref().and_then(|k| {
        let img = if v.wants_original(room).is_some() {
            s.image(k)
        } else {
            s.image_if_loaded(k)
        };
        img.map(|img| (k.clone(), img))
    });
    original
        .or_else(|| s.image(&v.key).map(|img| (v.key.clone(), img)))
        .or_else(|| {
            let k = v.placeholder.as_ref()?;
            s.image(k).map(|img| (k.clone(), img))
        })
}

/// A black gradient at the top or bottom edge, so the header and the controls stay readable over
/// a zoomed image. `6.png` does not show one clearly, so this is a subtle one of our own.
fn scrim(top: bool) -> El {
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
fn header(s: &State, v: &ImageViewer, t: &Theme) -> El {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    row()
        .key("viewer-header")
        .pin(Some(EDGE), Some(EDGE), None, None)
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
                .child(
                    text(v.sender.clone())
                        .font(TextStyle::new(NAME_FONT, 700.0))
                        .color(Color::WHITE)
                        .truncate(),
                )
                .child(
                    text(v.subtitle(now))
                        .font(TextStyle::new(SUB_FONT, 400.0))
                        .color(Color::WHITE)
                        .truncate(),
                ),
        )
}

fn close_button() -> El {
    glyph_button(
        CLOSE_KEY,
        "Close",
        &icons::CLOSE_14,
        CLOSE_GLYPH,
        Some(|s: &mut State, tx: &mut Tx| s.close_viewer(tx)),
    )
    .pin(None, Some(9.75), Some(10.5), None)
}

/// Rotate, and zoom out, the slider and zoom in, bottom left. Zoom out and in are disabled
/// where they would change nothing.
fn controls(v: &ImageViewer, room: (f32, f32)) -> El {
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
    let knob = el()
        .key("viewer-zoom-knob")
        .absolute(v.zoom.fraction(room) * travel, (BUTTON - KNOB) / 2.0)
        .size(KNOB, KNOB)
        .radius(KNOB / 2.0)
        .fill(Color::srgba(0x1c99ceff));
    let slider = el()
        .key("viewer-zoom-slider")
        .role("slider")
        .label("Zoom")
        .size(SLIDER_W, BUTTON)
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
        .child(
            boxed("viewer-rotate-box", ROTATE_W)
                .center()
                .child(glyph_button(
                    "viewer-rotate",
                    "Rotate",
                    &icons::ROTATE,
                    GLYPH,
                    Some(move |s: &mut State, tx: &mut Tx| {
                        s.edit_viewer(tx, true, |v| v.zoom.rotate(room));
                    }),
                )),
        )
        .child(
            boxed("viewer-zoom-box", ZOOM_W)
                .child(glyph_button(
                    "viewer-zoom-out",
                    "Zoom out",
                    &icons::MINUS,
                    GLYPH,
                    out,
                ))
                .child(slider)
                .child(glyph_button(
                    "viewer-zoom-in",
                    "Zoom in",
                    &icons::PLUS,
                    GLYPH,
                    into,
                )),
        )
}

/// Where a video's bar sits: from the left edge to the actions.
fn clip_slot(bar: El) -> El {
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
fn actions(s: &State, v: &ImageViewer) -> El {
    let (label, glyph, action) = download_parts(s, &v.channel, &v.ts, &v.file_id);
    // A picture from a link or a block has no file: Download would only fail.
    let action = action.filter(|_| v.downloadable);
    let viewer = v.clone();
    row()
        .key("viewer-actions")
        .pin(None, None, Some(14.5), Some(10.25))
        .child(glyph_button("viewer-download", label, glyph, GLYPH, action))
        .child(
            glyph_button(
                "viewer-more",
                "More actions",
                &icons::MORE,
                GLYPH,
                Some(move |s: &mut State| {
                    let menu = more_menu(s, &viewer);
                    s.open_menu(menu);
                }),
            )
            .has_popup(rune::HasPopup::Menu),
        )
}

/// The `...` menu: View thread (for a message in a thread), Open (once downloaded) and Copy
/// link to file (when Slack gave the file's page).
fn more_menu(s: &State, v: &ImageViewer) -> Menu {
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
    if let Some(link) = v.permalink.clone() {
        copy = copy.on(move |s: &mut State, tx: &mut Tx| {
            tx.copy(link.clone());
            s.command(Command::ShowToast {
                text: "Link copied".into(),
            });
        });
    }
    items.push(copy);
    Menu::new(
        MENU_KEY,
        Anchor::Element {
            key: "viewer-more".into(),
            placement: Placement::TopEnd,
            gap: 2.0,
        },
        items,
    )
    .width(MENU_W)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same file in the channel and in the thread pane flies from the image that was clicked.
    #[test]
    fn the_matched_id_names_the_pane() {
        assert_ne!(
            matched_id(Pane::Channel, "F1"),
            matched_id(Pane::Thread, "F1")
        );
    }
}
