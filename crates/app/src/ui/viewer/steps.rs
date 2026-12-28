//! Previous and next in the large view: the side buttons, Left and Right, what a step changes
//! and where the view closes to. The sequence itself is `slack_core::Gallery`.

use super::super::{
    State, clickable::clickable, icons, motion::Motion, theme::Theme, views::files::file_row_key,
};
use super::controls::{BUTTON, EDGE, bar_hover, dark_ring, glyph_box};
use super::{CLOSE_KEY, MENU_KEY, PANEL_KEY};
use rune::{Color, El, ElementInfo, Key, KeyEvent, LiveRegion, Mods, Tx, el, icon};
use slack_core::{Gallery, GalleryButton, GalleryList, GalleryStep, ImageViewer, Toward};

/// The dark disc a side button sits on, so its glyph reads over a white picture.
const DISC: u32 = 0x000000b3;
const GLYPH: f32 = 16.0;

const SIDES: [Toward; 2] = [Toward::Previous, Toward::Next];

/// The open viewer's place in the list it was opened from.
pub(in crate::ui) struct Steps {
    gallery: Gallery,
    /// What the viewer was opened on: where it closes to when the shown one is not on screen.
    opener: ImageViewer,
    /// A step was taken: the image no longer shares an id with a thumbnail, or it would fly.
    stepped: bool,
    /// It closes onto the shown thumbnail: the shared id is back for that one commit.
    closing: bool,
    /// What a screen reader is still to be told.
    said: Option<String>,
    /// The direction last pressed.
    toward: Toward,
}

fn side_key(toward: Toward) -> &'static str {
    match toward {
        Toward::Previous => "viewer-prev",
        Toward::Next => "viewer-next",
    }
}

/// Whether the element keyed `key`, under `within` when given, shows some part of itself.
fn on_screen(elements: &[ElementInfo], key: &str, within: Option<&str>) -> bool {
    elements.iter().any(|e| {
        !e.exiting
            && e.key.as_deref() == Some(key)
            && within.is_none_or(|w| e.path.split('/').any(|p| p == w))
            && e.visible[2] > 0.0
            && e.visible[3] > 0.0
    })
}

impl State {
    /// Takes the sequence of `list` around the viewer just opened.
    pub(super) fn open_steps(&mut self, list: &[GalleryList]) {
        let view = self.view.clone();
        let Some(v) = self.viewer.clone() else { return };
        let links = self.settings.link_previews;
        let gallery = list
            .iter()
            .find_map(|l| Gallery::open(*l, &v, &view, links));
        self.steps = gallery.map(|gallery| {
            Box::new(Steps {
                gallery,
                opener: v,
                stepped: false,
                closing: false,
                said: None,
                toward: Toward::Next,
            })
        });
    }

    /// The thumbnail that stays out of the chat while the view is open: after a step, the one
    /// it was opened from, so that none mounts and takes the flight.
    pub(super) fn flight_home(&self) -> Option<&str> {
        let steps = self.steps.as_ref().filter(|s| s.stepped && !s.closing);
        let shown = self.viewer.as_ref()?;
        Some(steps.map_or(&shown.file_id, |s| &s.opener.file_id))
    }

    /// The shown image shares no id with a thumbnail now.
    pub(in crate::ui) fn stepping(&self) -> bool {
        self.steps.as_ref().is_some_and(|s| s.stepped && !s.closing)
    }

    /// The view closes onto a thumbnail: nothing more is taken.
    pub(super) fn closing_on_step(&self) -> bool {
        self.steps.as_ref().is_some_and(|s| s.closing)
    }

    /// A side button or an arrow key.
    pub(super) fn step_viewer(&mut self, toward: Toward, tx: &mut Tx) {
        if self.closing_on_step() {
            return;
        }
        let Some(steps) = self.steps.as_mut() else {
            return;
        };
        steps.toward = toward;
        let step = steps.gallery.press(toward);
        self.take_step(step);
        self.say_step(tx);
    }

    fn take_step(&mut self, step: GalleryStep) {
        match step {
            GalleryStep::Show(v) => self.show_step(*v),
            GalleryStep::Load(command) => self.command(command),
            GalleryStep::Stay => {}
        }
    }

    /// Gives up a press that waits for its page.
    pub(in crate::ui) fn stop_step_wait(&mut self) {
        if let Some(steps) = self.steps.as_mut() {
            steps.gallery.cancel_wait();
        }
    }

    /// What to show in place of the shown file, about to be deleted; `None` when there is
    /// nothing beside it.
    pub(in crate::ui) fn step_off_viewer(&mut self) -> Option<ImageViewer> {
        self.steps.as_mut()?.gallery.step_off()
    }

    /// Puts `v` in the view in place of what it shows. It comes fitted and unturned.
    pub(in crate::ui) fn show_step(&mut self, v: ImageViewer) {
        // A video stops; `stop_clip` would close the view with it.
        if self.viewer.as_ref().is_some_and(|v| v.is_video()) {
            self.free_clip();
        }
        self.close_menu_keyed(MENU_KEY);
        self.viewer = Some(v);
        if let Some(steps) = self.steps.as_mut() {
            steps.stepped = true;
            steps.said = Some(steps.gallery.announcement());
        }
    }

    /// Says where a step landed, and moves the focus off a control the step removed, or off a
    /// side button that can do no more.
    pub(in crate::ui) fn say_step(&mut self, tx: &mut Tx) {
        let video = self.viewer.as_ref().is_some_and(|v| v.is_video());
        let Some(steps) = self.steps.as_mut() else {
            return;
        };
        let can =
            |t: Toward| steps.gallery.steps() && steps.gallery.button(t) != GalleryButton::Disabled;
        if let Some(said) = steps.said.take() {
            // A page that arrived by itself fades too.
            tx.animated();
            tx.announce(said, LiveRegion::Polite);
            // A video's bar, and a picture's rotate and zoom, go with what they belong to.
            let stays = |k: &str| {
                let always = [CLOSE_KEY, PANEL_KEY, "viewer-download", "viewer-more"];
                let zoom = k == "viewer-rotate" || k.starts_with("viewer-zoom");
                always.contains(&k) || SIDES.iter().any(|t| side_key(*t) == k) || (zoom && !video)
            };
            if tx.focused().is_some_and(|k| !stays(k)) {
                let other = match steps.toward {
                    Toward::Previous => Toward::Next,
                    Toward::Next => Toward::Previous,
                };
                let to = [steps.toward, other].into_iter().find(|t| can(*t));
                tx.focus(to.map_or(PANEL_KEY, side_key), tx.focus_visible());
                return;
            }
        }
        if SIDES
            .iter()
            .any(|t| tx.focused() == Some(side_key(*t)) && !can(*t))
        {
            tx.focus(PANEL_KEY, tx.focus_visible());
        }
    }

    /// A workspace took a changed view: the sequence follows it.
    pub(in crate::ui) fn steps_view_taken(&mut self) {
        if self.viewer.is_none() {
            self.steps = None;
            return;
        }
        let view = self.view.clone();
        if let Some(steps) = self.steps.as_mut() {
            let step = steps.gallery.update(&view);
            self.take_step(step);
        }
    }

    /// Left and Right step through the list.
    pub(super) fn step_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let toward = match ev.key {
            Key::Left => Toward::Previous,
            Key::Right => Toward::Next,
            _ => return false,
        };
        let steps = self.steps.as_ref().is_some_and(|s| s.gallery.steps());
        if ev.mods != Mods::NONE || !steps {
            return false;
        }
        self.step_viewer(toward, tx);
        true
    }

    /// Closes a view that stepped: onto the shown picture's thumbnail when it is on screen,
    /// else it fades and the focus goes to what opened it.
    pub(super) fn close_stepped(&mut self, tx: &mut Tx) {
        let opener = self.steps.as_ref().map(|s| s.opener.clone());
        let (Some(v), Some(opener)) = (self.viewer.clone(), opener) else {
            return;
        };
        self.close_menu_keyed(MENU_KEY);
        self.pause_unseen_clip(&v, tx);
        if let Some(back) = self.viewer_return.clone() {
            let row = file_row_key(&v.file_id);
            tx.read_elements(move |s: &mut State, elements, tx| {
                let to = if on_screen(elements, &row, None) {
                    row
                } else {
                    back
                };
                s.drop_viewer();
                tx.focus(to, tx.focus_visible());
            });
            return;
        }
        let pane = self.viewer_pane;
        let list = self
            .pane_info(pane)
            .map_or_else(String::new, |p| p.list_key);
        // The key to focus, and whether it shows the ring as the keyboard would.
        let focus = |s: &State, v: &ImageViewer| match v.is_video() {
            true => (s.clip_return_key(v), true),
            false => (format!("preview-open-{}", v.file_id), false),
        };
        let shown = (format!("preview-{}", v.file_id), focus(self, &v));
        let opened = (format!("preview-{}", opener.file_id), focus(self, &opener));
        tx.read_elements(move |s: &mut State, elements, tx| {
            let ring = tx.focus_visible();
            let there = |key: &str| on_screen(elements, key, Some(&list));
            if there(&shown.0) {
                if let Some(steps) = s.steps.as_mut() {
                    steps.closing = true;
                }
                // The thumbnail leaves the chat in this commit and comes back in the next,
                // which is the flight.
                let (key, keyed) = shown.1;
                tx.after_presented(move |s: &mut State, _, tx: &mut Tx| {
                    s.drop_viewer();
                    tx.animated();
                    tx.focus_in(list, key, keyed && ring);
                });
                return;
            }
            s.drop_viewer();
            if there(&opened.0) {
                let (key, keyed) = opened.1;
                tx.focus_in(list, key, keyed && ring);
            } else {
                s.focus_composer(pane);
            }
        });
    }

    /// A video that would play on with its message out of sight has no control to stop it:
    /// called as the view closes, it pauses then.
    pub(super) fn pause_unseen_clip(&self, v: &ImageViewer, tx: &mut Tx) {
        if !v.is_video() {
            return;
        }
        let list = self
            .pane_info(self.viewer_pane)
            .map_or_else(String::new, |p| p.list_key);
        let (file, preview) = (v.file_id.clone(), format!("preview-{}", v.file_id));
        tx.read_elements(move |s: &mut State, elements, _| {
            if !on_screen(elements, &preview, Some(&list)) {
                s.pause_clip_of(&file);
            }
        });
    }

    pub(in crate::ui) fn drop_viewer(&mut self) {
        self.viewer = None;
        self.viewer_return = None;
        self.steps = None;
    }

    /// "3 of 7", while there is something to step to.
    pub(super) fn step_count(&self) -> Option<String> {
        self.steps.as_ref()?.gallery.count_label()
    }

    /// Loads each neighbour's image ahead, and keeps it decoded.
    pub(super) fn fetch_ahead(&self) {
        for key in self.steps.iter().flat_map(|s| s.gallery.fetch_ahead()) {
            let _ = self.image(&key);
        }
    }

    /// The round buttons at the sides of a panel of `panel`, while the list has more than one.
    pub(super) fn side_buttons(&self, panel: (f32, f32), t: &Theme) -> Vec<El> {
        let Some(steps) = self.steps.as_ref().filter(|s| s.gallery.steps()) else {
            return Vec::new();
        };
        SIDES
            .into_iter()
            .map(|toward| {
                let state = steps.gallery.button(toward);
                let (label, x, turn) = match toward {
                    Toward::Previous => ("Previous", EDGE, std::f32::consts::PI),
                    Toward::Next => ("Next", panel.0 - EDGE - BUTTON, 0.0),
                };
                let glyph = match state {
                    GalleryButton::Loading => icon(&icons::SPINNER, GLYPH)
                        .key(format!("{}-ring", side_key(toward)))
                        .looping(Motion::spin()),
                    _ => icon(&icons::CHEVRON_RIGHT, GLYPH).rotate(turn),
                };
                let label = match state {
                    GalleryButton::Loading => format!("{label}, loading"),
                    _ => label.to_string(),
                };
                let button = glyph_box(side_key(toward), &label, glyph.color(Color::WHITE))
                    .radius(BUTTON / 2.0)
                    .help(label.clone());
                let press = (state != GalleryButton::Disabled)
                    .then_some(move |s: &mut State, tx: &mut Tx| s.step_viewer(toward, tx));
                // The disc takes the presses its button does not, or they would close the view.
                el().key(format!("{}-disc", side_key(toward)))
                    .absolute(x, (panel.1 - BUTTON) / 2.0)
                    .size(BUTTON, BUTTON)
                    .radius(BUTTON / 2.0)
                    .fill(Color::srgba(DISC))
                    .on_press(|_: &mut State| {})
                    .role("group")
                    .child(clickable(
                        dark_ring(button, BUTTON / 2.0, t),
                        bar_hover(),
                        press,
                    ))
            })
            .collect()
    }
}
