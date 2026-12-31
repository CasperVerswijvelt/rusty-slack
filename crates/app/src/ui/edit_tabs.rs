//! "Edit tabs": hides and orders the header tabs of a conversation. Changes apply at once. What
//! may hide or move, and what is said, is `slack_core::TabLayout`'s.

use super::{
    Pane, Slot, State,
    arrange_drag::{Axis, ListDrag},
    clickable::{DISABLED, clickable},
    edit_flow::Return,
    header_tabs::tab_glyph,
    icons, modal,
    motion::Motion,
    step_buttons::{step_buttons, stepped},
    theme::*,
};
use rune::{Color, El, LiveRegion, TextStyle, Tx, col, icon, row, spacer, text};
use slack_core::{Command, HeaderTab, TabChange, TabLayout, TabRow};

const DIALOG_W: f32 = 400.0;
const ROW_H: f32 = 34.0;
/// The space above each row, which the drop line is drawn in.
const ROW_GAP: f32 = 2.0;
const GLYPH: f32 = 16.0;
const BUTTON: f32 = 28.0;
const FIXED: &str = "Messages is always shown";

/// The open dialog.
pub(super) struct TabsDialog {
    /// Whose tabs: it closes once the window shows another conversation.
    pub(super) channel: String,
    back: Return,
    /// A button to focus once the view moved on from this layout: till then it is disabled.
    refocus: Option<(TabLayout, String)>,
}

impl State {
    pub(super) fn open_tabs_dialog(&mut self, pane: Pane, tx: &mut Tx) {
        let Some(channel) = self.conv(pane).selected.clone() else {
            return;
        };
        let rows = self.conv(pane).tabs.rows();
        let Some(back) = self.begin_modal() else {
            return;
        };
        self.tabs_dialog = Some(TabsDialog {
            channel,
            back,
            refocus: None,
        });
        if let Some(first) = rows.iter().find(|r| r.can_hide) {
            tx.focus(eye_key(first.tab), tx.by_keys());
        }
    }

    pub(super) fn close_tabs_dialog(&mut self) {
        if let Some(d) = self.tabs_dialog.take() {
            self.restore_focus(d.back);
        }
    }

    /// The layout the open dialog shows.
    fn edited_tabs(&self) -> TabLayout {
        self.conv(self.pane(Slot::Channel)).tabs
    }

    fn change_tabs(&mut self, change: TabChange) {
        if let Some(d) = &self.tabs_dialog {
            let conversation = d.channel.clone();
            self.command(Command::ChangeTabs {
                conversation,
                change,
            });
        }
    }

    fn show_header_tab(&mut self, tab: HeaderTab, shown: bool, tx: &mut Tx) {
        let change = TabChange::Show(tab, shown);
        tx.announce(self.edited_tabs().said(change), LiveRegion::Polite);
        self.change_tabs(change);
    }

    fn step_header_tab(&mut self, tab: HeaderTab, change: TabChange, up: bool, tx: &mut Tx) {
        let was = self.edited_tabs();
        let mut next = was;
        next.apply(change);
        let rows = next.rows();
        let Some(at) = rows.iter().position(|r| r.tab == tab) else {
            return;
        };
        let ended = if up { rows[at].up } else { rows[at].down }.is_none();
        let place = (at, rows.len());
        let other = stepped("tabs", tab.id(), tab.label(), place, up, ended, tx);
        if let Some(d) = &mut self.tabs_dialog {
            d.refocus = other.map(|key| (was, key));
        }
        self.change_tabs(change);
    }

    /// Gives the focus to the button that waited for the new order.
    pub(super) fn tabs_dialog_poll(&mut self, tx: &mut Tx) {
        if self.tabs_dialog.is_none() {
            return;
        }
        let now = self.edited_tabs();
        if let Some(d) = &mut self.tabs_dialog
            && let Some((_, key)) = d.refocus.take_if(|(was, _)| *was != now)
        {
            tx.focus(key, true);
        }
    }
}

fn eye_key(tab: HeaderTab) -> String {
    format!("tabs-eye-{}", tab.id())
}

fn drag_list(s: &State) -> ListDrag {
    let channel = s.tabs_dialog.as_ref().map_or("", |d| d.channel.as_str());
    ListDrag {
        axis: Axis::Vertical,
        name: format!("header-tabs:{}:{channel}", s.view.team_id),
        order: |s| {
            let rows = s.edited_tabs().rows().into_iter();
            rows.map(|r| r.tab.id().to_string()).collect()
        },
        gap: ROW_GAP,
        color: |t| t.accent_blue,
        drop: |s, tab, anchor, side| {
            if let (Some(tab), Some(anchor)) =
                (HeaderTab::from_id(&tab), HeaderTab::from_id(&anchor))
            {
                s.change_tabs(TabChange::Move(tab, anchor, side));
            }
        },
    }
}

/// Glyph and name; faint while hidden.
fn face(r: &TabRow, t: &Theme) -> El {
    let ink = if r.shown {
        t.text_strong
    } else {
        t.text_tertiary
    };
    row()
        .h(ROW_H)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(6.0)
        .child(icon(tab_glyph(r.tab), GLYPH).color(ink))
        .child(
            text(r.tab.label())
                .font(TextStyle::new(MODAL_BODY_FONT, 400.0))
                .color(ink),
        )
}

fn eye(r: &TabRow, t: &Theme) -> El {
    let (tab, shown) = (r.tab, r.shown);
    let words = format!("{} {}", if shown { "Hide" } else { "Show" }, tab.label());
    let glyph = if shown { &icons::EYE } else { &icons::EYE_OFF };
    let help = if r.can_hide { &words } else { FIXED };
    let button = row()
        .key(eye_key(tab))
        .role("button")
        .label(words.clone())
        .help(help.to_string())
        .size(BUTTON, BUTTON)
        .radius(TOOLBAR_BUTTON_RADIUS)
        .center()
        .child(icon(glyph, GLYPH).color(t.toolbar_glyph))
        .press_on_return();
    if r.can_hide {
        let press = move |s: &mut State, tx: &mut Tx| s.show_header_tab(tab, !shown, tx);
        clickable(button, t.hover_pane, Some(press))
    } else {
        clickable(button, Color::TRANSPARENT, DISABLED)
    }
}

fn tab_row(s: &State, r: TabRow, t: &Theme) -> El {
    let (tab, id) = (r.tab, r.tab.id());
    let mut grabbed = face(&r, t);
    if r.can_hide {
        grabbed = drag_list(s).source(s, grabbed, id, move |s, t| {
            let mut rows = s.edited_tabs().rows().into_iter();
            let face = face(&rows.find(|r| r.tab == tab)?, t).w_full();
            Some(face.fill(t.pane_bg).border(1.0, t.popup_ring))
        });
    }
    let to = [r.up, r.down];
    let [up, down] = step_buttons("tabs", id, tab.label(), to, t, move |s, to, up, tx| {
        let (anchor, side) = to;
        s.step_header_tab(tab, TabChange::Move(tab, anchor, side), up, tx);
    });
    let row = row()
        .key(format!("tabs-row-{id}"))
        .w_full()
        .h(ROW_H + ROW_GAP)
        .pt(ROW_GAP)
        .center_y()
        .gap(4.0)
        // Rows that swap would cross: they land at once.
        .frame_motion(Motion::size(Motion::INSTANT))
        .child(grabbed)
        .child(spacer())
        .child(eye(&r, t))
        .child(up)
        .child(down);
    // Nothing lands before Messages.
    match r.can_hide {
        true => drag_list(s).target(s, row, id, t),
        false => row,
    }
}

/// The dialog and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    s.tabs_dialog.as_ref()?;
    let title = text("Edit tabs")
        .role("heading")
        .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
        .color(t.text_strong);
    let note = text("Only you see these changes.")
        .font(TextStyle::new(MODAL_BODY_FONT, 400.0))
        .color(t.text_secondary);
    let rows = s.edited_tabs().rows().into_iter();
    let list = col()
        .key("tabs-rows")
        .w_full()
        .children(rows.map(|r| tab_row(s, r, t)));
    let footer = row().w_full().child(spacer()).child(modal::button(
        "tabs-done",
        "Done",
        modal::Kind::Primary,
        modal::MEDIUM,
        t,
        |s: &mut State, _: &mut Tx| s.close_tabs_dialog(),
    ));
    Some(modal::scrim(
        modal::Frame {
            key: "tabs-dialog".into(),
            scrim_key: "tabs-scrim".into(),
            role: "dialog",
            label: "Edit tabs".into(),
            w: DIALOG_W,
            gap: FORM_DIALOG_GAP,
            shadow: true,
        },
        t,
        [title, note, list, footer],
        |s| s.close_tabs_dialog(),
    ))
}
