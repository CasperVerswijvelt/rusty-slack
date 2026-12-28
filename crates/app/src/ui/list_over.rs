//! The side column's list over the messages, where the window has no room to dock it: Home's
//! channels, or the DMs, Activity or Later list. A modal of its own for Tab, Esc, a press
//! outside and the focus' way back, but not one of the app's dialogs: menus and dialogs open
//! over it as they do over the docked list. What shows something else or takes the focus out of
//! it drops it ([`State::leave_list`]): every such command does so on its way to core.

use super::{
    Pane, State, clickable::clickable, edit_flow::Return, icons, sidebar, switcher, theme::*,
};
use rune::{El, Tx, col, icon};
use slack_core::ViewKind;
use slack_core::shortcuts::{self, Action, Platform, WindowAction};

pub(super) const BUTTON_KEY: &str = "list-show";
const PANEL_KEY: &str = "list-over";
const PANEL_NAME: &str = "Channels and direct messages";

/// What shows in the window: a change of it is a choice made in the list.
#[derive(PartialEq)]
struct Shown {
    team: String,
    channel: Option<String>,
    view: Option<ViewKind>,
    search: bool,
    new_message: bool,
}

pub(super) struct ListOver {
    shown: Shown,
    /// The field and the message that had the focus.
    field: Option<Return>,
    message: Option<(Pane, String, String)>,
}

impl State {
    /// The window has no room to dock the list.
    pub(super) fn list_hidden(&self) -> bool {
        !slack_core::list_has_room(self.card_w, self.sidebar.width(), self.split_main_min())
    }

    /// The list is docked and in sight.
    pub(super) fn sidebar_shown(&self) -> bool {
        self.sidebar.is_open() && !self.list_hidden()
    }

    /// Cmd+Shift+D and the header's button.
    pub(super) fn toggle_list(&mut self) {
        if self.list_over.is_some() {
            self.close_list();
        } else if self.list_hidden() {
            self.open_list();
        } else {
            self.sidebar.toggle();
        }
    }

    fn shown(&self) -> Shown {
        let v = self.view_state();
        Shown {
            team: v.team_id.clone(),
            channel: v.selected.clone(),
            view: v.view.as_ref().map(|d| d.kind).or(self.side_kind()),
            search: v.search.is_some(),
            new_message: self.new_msg.is_some(),
        }
    }

    fn open_list(&mut self) {
        let message = self.msg_focus.clone();
        let typing = self.composers.values().any(|c| c.focused)
            || self.editing.as_ref().is_some_and(|e| e.edit.focused)
            || self.new_msg.as_ref().is_some_and(|n| n.to_focused());
        let Some(from) = self.begin_modal() else {
            return;
        };
        // The list mounts anew, at its top.
        self.sidebar_window.unmounted();
        self.list_over = Some(ListOver {
            shown: self.shown(),
            field: typing.then_some(from),
            message,
        });
    }

    /// Something was chosen: the list goes, and the focus follows the choice.
    pub(super) fn leave_list(&mut self) {
        self.list_over = None;
    }

    /// A shortcut acts behind the list: it closes first, unless something is open above it.
    pub(super) fn close_list_for_key(&mut self) {
        if !(self.modal_open() || self.menu.is_some() || self.picker.is_some()) {
            self.close_list();
        }
    }

    /// Closed with nothing chosen: the focus goes back.
    pub(super) fn close_list(&mut self) {
        let Some(over) = self.list_over.take() else {
            return;
        };
        self.msg_focus = over.message;
        if let Some(field) = over.field {
            self.restore_focus(field);
        }
    }

    /// Closes the list once something else shows, or the window has room to dock it. True when
    /// it did.
    pub(super) fn poll_list(&mut self, tx: &mut Tx) -> bool {
        let Some(over) = &self.list_over else {
            return false;
        };
        if !self.list_hidden() {
            self.close_list();
            self.sidebar.set_open(true);
            tx.instant();
        } else if over.shown != self.shown() {
            self.leave_list();
        } else {
            return false;
        }
        true
    }
}

/// "Show channel list" at the start of a main pane header, while the list cannot dock.
pub(super) fn button(s: &State, t: &Theme) -> Option<El> {
    s.list_hidden().then(|| {
        let button = sidebar::header_button(BUTTON_KEY, "Show channel list")
            .help_keys(shortcuts::keycaps(
                Platform::here(),
                Action::Window(WindowAction::ToggleSidebar),
            ))
            .shrink_by(0.0)
            .child(icon(&icons::SIDEBAR_16, COMPOSE_ICON_SIZE).color(t.text_secondary));
        clickable(button, t.hover_pane, Some(|s: &mut State| s.toggle_list())).press_on_return()
    })
}

/// The list over the messages, under the title bar and beside the rail.
pub(super) fn view(s: &State, t: &Theme, window_w: f32) -> Option<El> {
    s.list_over.as_ref()?;
    let w = slack_core::list_over_width(s.sidebar_pane(), RAIL_W, window_w);
    let panel = col()
        .key(PANEL_KEY)
        .role("dialog")
        .label(PANEL_NAME)
        .pin(Some(RAIL_W), Some(TITLE_BAR_H), None, Some(0.0))
        .w(w)
        .fill(t.sidebar_bg)
        .border(CHROME_BORDER, t.divider)
        .shadow(8.0, 24.0, t.modal_shadow)
        .child(sidebar::view(s, t))
        // A virtual row out of sight mounts, and takes the focus, once scrolled to.
        .on_mount(|s: &mut State, tx: &mut Tx| {
            if let Some(key) = s.opened_on() {
                tx.scroll_into_view(key);
            }
        })
        // Esc and a press outside close it.
        .modal(true, State::close_list);
    Some(switcher::dialog_scrim(panel))
}
