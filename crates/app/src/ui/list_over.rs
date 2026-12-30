//! The side column's list over the messages, where the window has no room to dock it: Home's
//! channels, or the DMs, Activity or Later list. A modal of its own for Tab, Esc, a press
//! outside and the focus' way back, but not one of the app's dialogs: menus and dialogs open
//! over it as they do over the docked list. What shows something else or takes the focus out of
//! it drops it ([`State::leave_list`]): every such command does so on its way to core.

use super::{
    Pane, State, clickable::clickable, edit_flow::Return, icons, sidebar, switcher, theme::*,
};
use rune::{El, Tx, col, icon};
use slack_core::shortcuts::{self, Action, Platform, WindowAction};
use slack_core::{Command, ViewKind};
use std::mem::{Discriminant, discriminant};

pub(super) const BUTTON_KEY: &str = "list-show";
const PANEL_KEY: &str = "list-over";

/// The name of the side column's list, docked or over the messages: what it holds.
pub(super) fn panel_name(side: Option<ViewKind>) -> &'static str {
    match side {
        Some(ViewKind::Dms) => "Direct messages",
        Some(ViewKind::Activity(_)) => "Activity",
        Some(ViewKind::Later(_)) => "Later",
        _ => "Channels and direct messages",
    }
}

/// What shows in the window: a change of it is a choice made in the list.
struct Shown {
    team: String,
    channel: Option<String>,
    view: Option<ViewKind>,
    /// Which list the side column holds, whatever its tab.
    side: Option<Discriminant<ViewKind>>,
    search: bool,
    new_message: bool,
}

impl Shown {
    /// `now` shows something chosen since. What only went away (another tab of the list closes
    /// the search or the New message pane) is no choice.
    fn left_for(&self, now: &Shown) -> bool {
        self.team != now.team
            || self.channel != now.channel
            || self.side != now.side
            || (now.view.is_some() && self.view != now.view)
            || (now.search && !self.search)
            || (now.new_message && !self.new_message)
    }
}

pub(super) struct ListOver {
    shown: Shown,
    /// The field and the message that had the focus.
    field: Option<Return>,
    message: Option<(Pane, String, String)>,
}

impl State {
    /// The main window has no room to dock the list. No other has one.
    pub(super) fn list_hidden(&self) -> bool {
        self.in_main()
            && !slack_core::list_has_room(
                self.frame.card_w,
                self.frame.sidebar.width(),
                self.split_main_min(),
            )
    }

    /// The list is docked and in sight.
    pub(super) fn sidebar_shown(&self) -> bool {
        self.frame.sidebar.is_open() && !self.list_hidden()
    }

    /// Cmd+Shift+D and the header's button.
    pub(super) fn toggle_list(&mut self) {
        if self.list_over.is_some() {
            self.close_list();
        } else if self.list_hidden() {
            self.open_list();
        } else {
            self.frame.sidebar.toggle();
        }
    }

    fn shown(&self) -> Shown {
        let v = self.view_state();
        Shown {
            team: v.team_id.clone(),
            channel: v.selected.clone(),
            view: v.view.as_ref().map(|d| d.kind),
            side: self.side_kind().map(|k| discriminant(&k)),
            search: v.search.is_some(),
            new_message: self.new_msg.is_some(),
        }
    }

    fn open_list(&mut self) {
        let message = self.open.msg_focus.clone();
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

    /// `cmd` shows another tab of the list itself, or loads it again.
    pub(super) fn stays_in_list(&self, cmd: &Command) -> bool {
        let Command::OpenView(kind) = cmd else {
            return false;
        };
        self.side_kind()
            .is_some_and(|side| discriminant(&side) == discriminant(kind))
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
        self.open.msg_focus = over.message;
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
            self.frame.sidebar.set_open(true);
            tx.instant();
        } else {
            let now = self.shown();
            if over.shown.left_for(&now) {
                self.leave_list();
            } else {
                if let Some(over) = &mut self.list_over {
                    over.shown = now;
                }
                return false;
            }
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
        .label(panel_name(s.side_kind()))
        .pin(Some(RAIL_W), Some(TITLE_BAR_H), None, Some(s.bar_room()))
        .w(w)
        .fill(t.sidebar_bg)
        .border(CHROME_BORDER, t.border_strong)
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
