//! The Cmd+, Preferences modal (ruling 14): a left nav of sections, each in its own file under
//! `prefs/` and listed once in [`SECTIONS`]. Picks apply at once.
//! Sizes are derived (`slack-ui.md`, "Preferences modal"). It shows at once and fades out over
//! `Motion::SHORT`, like every modal.

use super::edit_flow::Return;
use super::emoji_picker::Target;
use super::{State, clickable::clickable, icons, modal, switcher::fade_through, theme::*};
use rune::{
    Color, El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row,
    spacer, text,
};
use slack_core::{Command, FormKey, FormText};

mod accessibility;
mod advanced;
mod appearance;
mod custom_theme;
mod emoji;
mod exceptions;
mod mark_read;
mod messages;
mod navigation;
mod notifications;
mod notify_here;
mod picked;
mod rows;
mod sidebar;
mod theme_picker;
mod vip;

pub(super) use theme_picker::view as picker_view;

/// The largest size; a smaller window shrinks it (`modal::layer`).
const W: f32 = 860.0;
const H: f32 = 620.0;
const RADIUS: f32 = 10.0;
const HEADER_H: f32 = 56.0;
const NAV_W: f32 = 180.0;
const PAD: f32 = 24.0;
const FIELD_H: f32 = 32.0;
const FONT: f32 = 13.0;

/// A section of the left nav.
#[derive(Clone, Copy)]
pub(super) struct Section {
    label: &'static str,
    /// Key of its nav row.
    nav: &'static str,
    /// Key of its content.
    body: &'static str,
    pane: fn(&State, &Prefs, &Theme, bool) -> El,
}

pub(super) const NOTIFICATIONS: Section = notifications::SECTION;
pub(super) const SIDEBAR: Section = sidebar::SECTION;
pub(super) const NAVIGATION: Section = navigation::SECTION;

/// Every section, in nav order. The first opens until another was shown.
const SECTIONS: &[Section] = &[
    appearance::SECTION,
    NOTIFICATIONS,
    vip::SECTION,
    navigation::SECTION,
    messages::SECTION,
    mark_read::SECTION,
    sidebar::SECTION,
    accessibility::SECTION,
    advanced::SECTION,
];

/// The open Preferences.
pub(super) struct Prefs {
    section: Section,
    /// The Channel keywords field, and the text last sent from it.
    keywords: TextEdit,
    keywords_sent: String,
    /// A refused text put back in the field: only Enter or an edit sends it again.
    keywords_held: Option<String>,
    /// The VIP page's search field, and Advanced's for a channel to leave out of search.
    vip: picked::Pick,
    left_out: picked::Pick,
    custom: custom_theme::CustomState,
    /// Advanced: the folder just picked was not taken.
    download_refused: bool,
    /// Scroll the Notifications pane to the schedule once it is on screen (one shot).
    show_schedule: bool,
    /// The field that had the focus when it opened: it gets the focus back.
    from: Return,
}

impl State {
    /// Opens Preferences (Cmd+,) at the section shown last.
    pub(super) fn open_prefs(&mut self) {
        self.open_prefs_at(self.prefs_last.unwrap_or(SECTIONS[0]));
    }

    /// The way in from a menu (app, tray, workspace): what Cmd+, does.
    pub(super) fn open_prefs_from_menu(&mut self, tx: &mut Tx) {
        self.open_prefs();
        self.blur_if_search_closed(tx);
    }

    /// Opens Preferences on Notifications, scrolled to the schedule.
    pub(super) fn open_prefs_at_schedule(&mut self) {
        self.open_prefs_at(NOTIFICATIONS);
        if let Some(p) = &mut self.prefs {
            p.show_schedule = true;
        }
    }

    /// Opens Preferences on `section`.
    pub(super) fn open_prefs_at(&mut self, section: Section) {
        if !self.in_main() {
            return self.hand_to_main(move |s, _| s.open_prefs_at(section));
        }
        // The details' bell menu opens it on top of the details.
        let Some(from) = self.begin_stacked_modal() else {
            return;
        };
        let custom = custom_theme::CustomState::new(self.theme_choice());
        let keywords = self.view_state().notify_pane.keywords_text.clone();
        let held = match self.view_state().refused_form(&FormKey::Keywords) {
            Some(FormText::Text(typed)) => Some(typed.clone()),
            _ => None,
        };
        self.prefs_last = Some(section);
        self.prefs = Some(Prefs {
            section,
            keywords_sent: keywords.clone(),
            keywords: TextEdit::new(held.clone().unwrap_or(keywords)),
            keywords_held: held,
            vip: Default::default(),
            left_out: Default::default(),
            custom,
            download_refused: false,
            show_schedule: false,
            from,
        });
        self.prefs_pane_shown();
    }

    /// A section came on screen, by opening Preferences or a press in the nav: what it reads
    /// from the system is read now.
    fn prefs_pane_shown(&mut self) {
        let Some(p) = &self.prefs else {
            return;
        };
        if p.section.nav == advanced::SECTION.nav {
            advanced::shown(self);
        } else if p.section.nav == messages::SECTION.nav {
            self.read_spell_installed();
        }
    }

    /// The open Preferences turns to `section`, by the nav or a link on another section.
    fn show_prefs_section(&mut self, section: Section) {
        self.prefs_last = Some(section);
        self.clear_pref_searches();
        if let Some(p) = &mut self.prefs {
            p.section = section;
        }
        self.prefs_pane_shown();
    }

    /// Empties the search fields of the pages.
    pub(super) fn clear_pref_searches(&mut self) {
        self.clear_pick(&vip::ADDER);
        self.clear_pick(&advanced::LEFT_OUT);
    }

    /// The list under a page's search field, for its count.
    pub(super) fn pref_pick_listed(&self) -> Option<(usize, bool)> {
        (self.pick_listed(&vip::ADDER)).or_else(|| self.pick_listed(&advanced::LEFT_OUT))
    }

    /// The window got the focus back: the system's settings may have changed meanwhile.
    pub(super) fn prefs_focused(&self) {
        if self
            .prefs
            .as_ref()
            .is_some_and(|p| p.section.nav == advanced::SECTION.nav)
        {
            self.read_login();
        }
    }

    pub(super) fn close_prefs(&mut self) {
        // Seen and closed: the refused keywords are dropped.
        let seen = self
            .prefs
            .as_ref()
            .is_some_and(|p| p.keywords_held.is_some() && p.section.nav == NOTIFICATIONS.nav);
        if seen {
            self.command(Command::DropRefusedForm(FormKey::Keywords));
        }
        self.save_keywords();
        self.clear_pref_searches();
        self.picker
            .take_if(|p| matches!(p.target, Target::QuickSlot(_)));
        if let Some(p) = self.prefs.take() {
            self.restore_focus(p.from);
        }
    }
}

/// The modal and its scrim, while open.
pub(super) fn modal(s: &State, t: &Theme, dark: bool) -> Option<El> {
    let p = s.prefs.as_ref()?;
    let header = row()
        .w_full()
        .h(HEADER_H)
        .px(PAD)
        .center_y()
        .child(
            text("Preferences")
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(clickable(
            row()
                .key("prefs-close")
                .role("button")
                .label("Close preferences")
                .help("Close preferences")
                .size(THREAD_CLOSE_BUTTON, THREAD_CLOSE_BUTTON)
                .radius(TOOLBAR_BUTTON_RADIUS)
                .center()
                .child(icon(&icons::CLOSE_16, THREAD_CLOSE_GLYPH).color(t.toolbar_glyph)),
            t.hover_pane,
            Some(|s: &mut State| s.close_prefs()),
        ));
    let nav = col()
        .role("tablist")
        .label("Preferences sections")
        .w(NAV_W)
        .h_full()
        .fill(t.pane_bg_raised)
        .px(12.0)
        .py(12.0)
        .gap(2.0)
        // A low window scrolls the sections.
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .on_key_preview(|_: &mut State, ev: &KeyEvent, tx: &mut Tx| nav_arrow(ev, tx))
        .children(
            SECTIONS
                .iter()
                .map(|&sec| nav_item(sec, p.section.nav == sec.nav, t)),
        );
    let body = fade_through(p.section.body, (p.section.pane)(s, p, t, dark));
    // The slot is as tall as the modal, so a long section scrolls inside it.
    let body = body.grow(1.0).h_full().min_w(0.0).min_h(0.0);
    let surface = col()
        .key("prefs")
        .role("dialog")
        .label("Preferences")
        .w(W)
        .h(H)
        .radius(RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(header)
        .child(el().w_full().h(1.0).fill(t.divider))
        .child(row().w_full().grow(1.0).min_h(0.0).child(nav).child(body));
    Some(modal::layer("prefs-scrim", None, true, t, surface, |s| {
        s.close_prefs()
    }))
}

/// Up and Down move the focus between the sections and bring it into view.
fn nav_arrow(ev: &KeyEvent, tx: &mut Tx) -> bool {
    let down = match ev.key {
        Key::Down => true,
        Key::Up => false,
        _ => return false,
    };
    let focused = tx.focused().filter(|_| ev.mods == Mods::NONE);
    let Some(at) = focused.and_then(|k| SECTIONS.iter().position(|s| s.nav == k)) else {
        return false;
    };
    let next = if down {
        (at + 1).min(SECTIONS.len() - 1)
    } else {
        at.saturating_sub(1)
    };
    tx.focus(SECTIONS[next].nav, true);
    tx.scroll_into_view(SECTIONS[next].nav);
    true
}

/// One row of the left nav; the open section is filled.
fn nav_item(section: Section, on: bool, t: &Theme) -> El {
    let label = text(section.label)
        .font(TextStyle::new(FONT + 1.0, if on { 700.0 } else { 400.0 }))
        .color(if on { Color::WHITE } else { t.text_strong });
    let tab = clickable(
        row()
            .key(section.nav)
            .role("tab")
            .label(section.label)
            .checked(on)
            .w_full()
            .h(FIELD_H)
            .shrink_by(0.0)
            .px(10.0)
            .radius(6.0)
            .fill(if on {
                t.accent_blue
            } else {
                Color::TRANSPARENT
            })
            .center_y()
            .child(label),
        if on { t.accent_blue } else { t.hover_pane },
        Some(move |s: &mut State| s.show_prefs_section(section)),
    );
    // The open section is filled like the ring: the ring stands off it.
    if on { t.off_fill(tab) } else { tab }
}

/// A section's content: it scrolls inside the modal, `gap` between its blocks.
fn page(gap: f32) -> El {
    col()
        .w_full()
        .h_full()
        .px(PAD)
        .py(PAD)
        .gap(gap)
        .scroll(ScrollSpec::default())
}

fn heading(t: &Theme, label: &str) -> El {
    text(label)
        .font(TextStyle::new(FONT + 2.0, 700.0))
        .color(t.text_strong)
}
