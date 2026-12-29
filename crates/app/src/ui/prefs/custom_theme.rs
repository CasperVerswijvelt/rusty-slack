//! The custom theme part of Appearance: a colour well and a hex field per colour, the picker,
//! the sidebar switch, and theme strings. What an edit does is `slack_core`'s. The popover of the
//! picker is `theme_picker.rs`.

use super::{
    FIELD_H, FONT, Prefs, heading,
    rows::{escape_closes_prefs, input_box, switch_row},
};
use crate::ui::{State, clickable::clickable, form_modal::error_line, modal, theme::*};
use rune::{El, TextEdit, TextStyle, Tx, col, edit_access_opt, el, row, text, text_input};
use rune_kit::Hsv;
use slack_core::{
    HexInput, Rgb, ThemeChoice, ThemeSlot, can_import, hex_input, parse_theme, theme_string,
};

const IMPORT_KEY: &str = "theme-import";
const LABEL_W: f32 = 110.0;
const FIELD_W: f32 = 140.0;
const IMPORT_W: f32 = 320.0;
/// Around the colour in its well.
const WELL_INSET: f32 = 3.0;
/// The keys of a colour's well, field and error line.
pub(super) fn keys(slot: ThemeSlot) -> [&'static str; 3] {
    match slot {
        ThemeSlot::Navigation => [
            "theme-well-navigation",
            "theme-hex-navigation",
            "theme-hex-error-navigation",
        ],
        ThemeSlot::Selected => [
            "theme-well-selected",
            "theme-hex-selected",
            "theme-hex-error-selected",
        ],
        ThemeSlot::Presence => [
            "theme-well-presence",
            "theme-hex-presence",
            "theme-hex-error-presence",
        ],
        ThemeSlot::Badge => [
            "theme-well-badge",
            "theme-hex-badge",
            "theme-hex-error-badge",
        ],
    }
}

/// What the open Preferences keep for the custom theme.
pub(super) struct CustomState {
    hex: [TextEdit; 4],
    /// The field holds text that is not a colour.
    bad: [bool; 4],
    import: TextEdit,
    import_error: Option<String>,
    pub(super) picker: Option<Picker>,
    /// Where each well is laid out, for the picker to open at.
    wells: [[f32; 4]; 4],
}

/// The open colour picker.
pub(super) struct Picker {
    pub(super) slot: ThemeSlot,
    /// The well's rect at the opening. The popover stays there while lines around the well
    /// come and go, so the colour under a held pointer does not jump.
    pub(super) anchor: [f32; 4],
    /// Kept while open, so the hue survives a grey.
    pub(super) hsv: Hsv,
    /// The colour of a running drag: drawn, never saved.
    preview: Option<Rgb>,
    /// The tiles of [`saved_tiles`] as at the opening. An edit adds one only after the close,
    /// else the wrapped row would move the wells away from the pinned popover.
    tiles: [bool; 2],
}

/// Whether the custom theme and the one it replaced have a tile.
fn saved_tiles(choice: &ThemeChoice) -> [bool; 2] {
    [choice.custom.is_some(), choice.previous.is_some()]
}

fn field_text(choice: &ThemeChoice, slot: ThemeSlot) -> TextEdit {
    TextEdit::new(choice.color(slot).to_hex())
}

impl CustomState {
    /// Which of the two saved themes have a tile now.
    pub(super) fn tiles(&self, choice: &ThemeChoice) -> [bool; 2] {
        self.picker
            .as_ref()
            .map_or_else(|| saved_tiles(choice), |p| p.tiles)
    }

    pub(super) fn new(choice: &ThemeChoice) -> Self {
        CustomState {
            hex: ThemeSlot::ALL.map(|slot| field_text(choice, slot)),
            bad: [false; 4],
            import: TextEdit::new(""),
            import_error: None,
            picker: None,
            wells: [[0.0; 4]; 4],
        }
    }
}

fn rgb(hsv: Hsv) -> Rgb {
    let [r, g, b] = hsv.to_srgb8();
    Rgb(r, g, b)
}

impl State {
    /// The theme on screen: the saved one, with the colour of a running drag over it.
    pub(in crate::ui) fn drawn_theme(&self) -> ThemeChoice {
        let choice = *self.theme_choice();
        let picker = self.prefs.as_ref().and_then(|p| p.custom.picker.as_ref());
        match picker.and_then(|p| Some((p.slot, p.preview?))) {
            Some((slot, c)) => choice.with_color(slot, c),
            None => choice,
        }
    }

    /// The fields show the colours on screen again, but for the one being typed in.
    fn sync_theme_fields(&mut self, typed: Option<ThemeSlot>) {
        let choice = self.drawn_theme();
        let Some(p) = &mut self.prefs else { return };
        for slot in ThemeSlot::ALL {
            if Some(slot) != typed {
                p.custom.hex[slot as usize] = field_text(&choice, slot);
                p.custom.bad[slot as usize] = false;
            }
        }
    }

    /// The theme changed from outside the fields (a tile, the workspace): the picker's colour
    /// is no longer the one it opened on.
    pub(in crate::ui) fn prefs_theme_moved(&mut self) {
        if let Some(p) = &mut self.prefs {
            p.custom.picker = None;
        }
        self.sync_theme_fields(None);
    }

    /// Changes the theme on screen, saves it and lets the fields follow.
    pub(super) fn edit_theme(&mut self, f: impl FnOnce(&mut ThemeChoice)) {
        self.change_theme(f);
        self.sync_theme_fields(None);
    }

    fn hex_changed(&mut self, slot: ThemeSlot) {
        let Some(p) = &mut self.prefs else { return };
        let input = hex_input(&p.custom.hex[slot as usize].text);
        p.custom.bad[slot as usize] = input == HexInput::Bad;
        if let HexInput::Color(c) = input {
            self.change_theme(|choice| *choice = choice.with_color(slot, c));
            self.sync_theme_fields(Some(slot));
        }
    }

    fn open_theme_picker(&mut self, slot: ThemeSlot) {
        let c = self.theme_choice().color(slot);
        let tiles = saved_tiles(self.theme_choice());
        if let Some(p) = &mut self.prefs {
            p.custom.picker = Some(Picker {
                slot,
                anchor: p.custom.wells[slot as usize],
                hsv: Hsv::from_srgb8([c.0, c.1, c.2]),
                preview: None,
                tiles,
            });
        }
    }

    /// The picker is pinned where it opened, so a new window size or zoom closes it.
    pub(in crate::ui) fn view_resized(&mut self, size: [f32; 2]) {
        let resized = std::mem::replace(&mut self.frame.view_size, size) != size;
        if resized && self.picker().is_some() {
            self.close_theme_picker();
        }
    }

    pub(super) fn close_theme_picker(&mut self) {
        if let Some(p) = &mut self.prefs {
            p.custom.picker = None;
        }
        self.sync_theme_fields(None);
    }

    fn picker(&mut self) -> Option<&mut Picker> {
        self.prefs.as_mut()?.custom.picker.as_mut()
    }

    /// A live value of the picker: drawn at once.
    pub(super) fn theme_color_moved(&mut self, hsv: Hsv) {
        let Some(p) = self.picker() else { return };
        p.hsv = hsv;
        p.preview = Some(rgb(hsv));
        self.sync_theme_fields(None);
    }

    /// A drag's end, a key step or a swatch: saved.
    pub(super) fn theme_color_committed(&mut self, hsv: Hsv) {
        let Some(p) = self.picker() else { return };
        p.hsv = hsv;
        p.preview = None;
        let slot = p.slot;
        let c = rgb(hsv);
        self.edit_theme(|choice| *choice = choice.with_color(slot, c));
    }

    /// Escape or a lost pointer during a drag: the saved colour is back.
    pub(super) fn theme_drag_cancelled(&mut self, hsv: Hsv) {
        let Some(p) = self.picker() else { return };
        p.hsv = hsv;
        p.preview = None;
        self.sync_theme_fields(None);
    }

    fn copy_theme(&mut self, tx: &mut Tx) {
        let text = theme_string(self.theme_choice().shown().colors());
        self.copy_confirmed(text, "Theme copied", tx);
    }

    /// Applies the pasted theme; bad text says why under the field and changes nothing.
    fn import_theme(&mut self) {
        let Some(p) = &mut self.prefs else { return };
        if !can_import(&p.custom.import.text) {
            return;
        }
        match parse_theme(&p.custom.import.text) {
            Err(why) => p.custom.import_error = Some(why.to_string()),
            Ok(theme) => {
                p.custom.import = TextEdit::new("");
                p.custom.import_error = None;
                self.edit_theme(|choice| choice.apply_shared(&theme));
            }
        }
    }
}

/// The "Custom theme" block under the preset tiles.
pub(super) fn view(s: &State, p: &Prefs, t: &Theme) -> El {
    let choice = s.drawn_theme();
    let mut block = col()
        .w_full()
        .gap(10.0)
        .child(heading(t, "Custom theme"))
        .children(ThemeSlot::ALL.map(|slot| color_row(&choice, &p.custom, slot, t)));
    if let Some(filled) = choice.sidebar_filled() {
        block = block.child(
            col()
                .key("theme-sidebar-block")
                .w_full()
                .child(switch_row(
                    "theme-sidebar-filled",
                    "Use the navigation colour for the sidebar",
                    filled,
                    Some(|s: &mut State| s.edit_theme(ThemeChoice::toggle_sidebar_filled)),
                    None,
                    t,
                ))
                .child(
                    // Under the label of the switch.
                    row().w_full().px(56.0).child(note(
                        "theme-sidebar-note",
                        "It shows in light mode.",
                        t,
                    )),
                ),
        );
    }
    let copy = modal::button(
        "theme-copy",
        "Copy theme",
        modal::Kind::Outline,
        modal::SMALL,
        t,
        |s: &mut State, tx: &mut Tx| s.copy_theme(tx),
    );
    block
        .child(row().key("theme-copy-row").w_full().child(copy))
        .child(import(&p.custom, t))
}

fn note(key: &'static str, words: &'static str, t: &Theme) -> El {
    text(words)
        .key(key)
        .font(TextStyle::new(FONT - 1.0, 400.0))
        .color(t.text_tertiary)
        .wrap()
        .min_w(0.0)
}

/// The name, the well that opens the picker, and the hex field.
fn color_row(choice: &ThemeChoice, c: &CustomState, slot: ThemeSlot, t: &Theme) -> El {
    let i = slot as usize;
    let [well_key, field_key, error_key] = keys(slot);
    let color = choice.color(slot);
    let name = slot.name();
    let well = clickable(
        col()
            .key(well_key)
            .role("button")
            .label(format!("Pick the {} colour", name.to_lowercase()))
            .size(FIELD_H, FIELD_H)
            .px(WELL_INSET)
            .py(WELL_INSET)
            .radius(6.0)
            .border(1.0, t.border_strong)
            .on_layout(move |s: &mut State, r: [f32; 4]| {
                if let Some(p) = &mut s.prefs {
                    p.custom.wells[i] = r;
                }
            })
            .child(
                el().w_full()
                    .grow(1.0)
                    .radius(6.0 - WELL_INSET)
                    .fill(opaque(color)),
            ),
        t.hover_pane,
        Some(move |s: &mut State| s.open_theme_picker(slot)),
    )
    .press_on_return();
    let input = text_input(&c.hex[i], TextStyle::new(FONT + 1.0, 400.0))
        .key(field_key)
        .grow(1.0)
        .min_w(0.0)
        .color(t.text_body)
        .no_focus_ring()
        .label(format!("{name} colour"))
        .on_edit_opt(edit_access_opt(move |s: &mut State| {
            s.prefs.as_mut().map(|p| &mut p.custom.hex[i])
        }))
        .on_input_change(move |s: &mut State, _: &mut Tx| s.hex_changed(slot))
        .on_key_preview(escape_closes_prefs);
    let line = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .center_y()
        .child(
            text(name)
                .w(LABEL_W)
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_strong),
        )
        .child(
            row().gap(8.0).center_y().child(well).child(
                input_box(c.bad[i], t)
                    .key(format!("{field_key}-box"))
                    .w(FIELD_W)
                    .child(input),
            ),
        );
    let mut out = col().w_full().gap(4.0).child(line);
    if c.bad[i] {
        out = out.child(error_line(
            error_key,
            "Use six hex digits, like #4a154b.",
            t,
        ));
    }
    if slot == ThemeSlot::Navigation && choice.navigation_darkened() {
        out = out.child(note(
            "theme-darkened-note",
            "Too light for white text, so the top bar and rail are drawn darker.",
            t,
        ));
    }
    out
}

/// The field for a theme string and its Apply button.
fn import(c: &CustomState, t: &Theme) -> El {
    let input = text_input(&c.import, TextStyle::new(FONT + 1.0, 400.0))
        .key(IMPORT_KEY)
        .grow(1.0)
        .min_w(0.0)
        .color(t.text_body)
        .placeholder("Paste a theme", t.text_tertiary)
        .no_focus_ring()
        .label("Paste a theme")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.prefs.as_mut().map(|p| &mut p.custom.import)
        }))
        .on_input_change(|s: &mut State, _: &mut Tx| {
            if let Some(p) = &mut s.prefs {
                p.custom.import_error = None;
            }
        })
        .on_key_preview(escape_closes_prefs)
        .on_submit(|s: &mut State, _: &mut Tx| s.import_theme());
    let apply = modal::button_opt(
        "theme-apply",
        "Apply",
        modal::Kind::Primary,
        modal::SMALL,
        t,
        can_import(&c.import.text).then_some(|s: &mut State, _: &mut Tx| s.import_theme()),
    );
    let line = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            input_box(c.import_error.is_some(), t)
                .key(format!("{IMPORT_KEY}-box"))
                .grow(1.0)
                .min_w(0.0)
                .max_w(IMPORT_W)
                .child(input),
        )
        .child(apply);
    let mut out = col()
        .key("theme-import-block")
        .w_full()
        .gap(4.0)
        .child(line);
    if let Some(why) = &c.import_error {
        out = out.child(error_line("theme-import-error", why, t));
    }
    out
}
