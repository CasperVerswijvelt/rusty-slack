//! The window: workspace rail, sidebar and message pane. Draws `slack-core` view data.

mod absent_confirm;
mod add_people;
mod alt_confirm;
mod animations;
mod announce;
mod app_dialog;
mod app_menu;
mod arrange_drag;
mod attachments;
mod autocomplete;
mod avatar;
mod banners;
mod blocks;
mod bookmarks;
mod bounds;
mod broadcast_confirm;
mod bulk_manage;
mod channel_browser;
mod channel_files;
mod channel_header;
mod checkbox;
mod chrome;
mod cleanup;
mod clickable;
mod clip_large;
mod clip_player;
mod clips;
mod compact_row;
mod composer;
mod composer_parts;
mod composer_room;
mod controls;
mod conv_ui;
mod conv_window;
mod copy_image;
mod day_chip;
mod day_jump;
mod details;
mod dialog_focus;
mod dm_notice;
mod draft_intent;
mod edit_flow;
mod edit_tabs;
mod emoji_add;
mod emoji_picker;
mod emoticons;
mod empty;
mod enter_key;
mod ephemeral;
mod file_actions;
mod file_delete;
mod files;
mod filter_chips;
mod fit;
mod folds;
mod font;
mod form_modal;
mod format_strip;
mod forward;
mod geometry;
mod gif_picker;
mod group;
mod hand_on;
mod header_tabs;
mod icon_shapes;
mod icons;
mod jump;
mod keys;
mod latest_pill;
mod link_dialog;
mod links;
mod list_counts;
mod list_over;
mod login;
mod mark_all_confirm;
mod media;
mod media_fold;
mod menu;
mod menu_peek;
mod message_actions;
mod message_focus;
mod message_parts;
mod message_row;
mod messages;
mod mini_player;
mod modal;
pub mod motion;
mod nav_bar;
mod new_message;
mod notice_clicks;
mod notify_menu;
mod pane_widths;
mod pending_edit;
mod pending_files;
mod pick_dialog;
mod pick_list;
mod picture;
mod pins;
mod places;
mod plus_react;
mod prefs;
mod profile;
mod quit_confirm;
mod rail;
mod rail_icons;
mod reaction_tip;
mod reactions;
mod read_keys;
mod read_report;
mod record;
mod recorder;
mod reply_bar;
mod rich_input;
mod richtext_edit;
mod richtext_words;
mod right_click;
mod row_hold;
mod saved_drafts;
mod saved_toggle;
mod saving;
mod schedule_modal;
mod search;
mod search_controls;
mod search_left_out;
mod search_menu;
mod search_pickers;
mod search_results;
mod section_find;
mod section_menus;
mod settled;
mod shortcuts;
mod side_pane;
mod sidebar;
mod sidebar_hold;
mod sidebar_window;
mod signin;
mod slash_open;
mod status_modal;
mod step_buttons;
mod switch;
mod switcher;
mod system_row;
mod table;
mod tabs;
mod take_back;
#[cfg(feature = "test-support")]
mod test_hooks;
mod text_files;
pub mod theme;
mod theme_offer;
mod thread;
mod thread_line;
mod time_field;
mod toast;
mod toolbar_room;
mod tooltip;
mod unread_bar;
mod viewer;
mod views;
mod workspace_menu;
mod workspaces;

use crate::notify::{NoopNotifier, Notifier};
use crate::startup::RunMode;
pub use app_menu::menu_bar_items;
pub use font::font_families;
pub use keys::on_key;
use keys::{global_keys, hide_right_sidebar};
#[cfg(feature = "test-support")]
pub use media::HeldImage;
use rune::{AppHandle, Cx, El, Image, ImageCache, KeyEvent, TextEdit, Tx, Waker, col, el, row};
use rune_kit::Kit;
use rune_kit::root;
use rune_kit::shell::{PaneState, SplitView};
use slack_auth::{SessionStore, data_dir};
use slack_core::{
    Command, ConvView, Core, Doc, DownloadFolder, Folds, FullProfileView, MediaKey, MediaState,
    MessageRow, RailPolicy, SendState, Settings, Source, Status, ThreadView, UpdateChecker,
    ViewState, bookmarks_bar_change, composer_key, rail_policy,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::Arc;
use theme::{TITLE_BAR_H, Theme};

mod background;
mod commands;
mod inline;
mod intake;
mod intake_images;
mod join_bar;
mod long_paste;
mod row_state;
mod snippet_modal;
mod spelling;
mod state;
mod state_launch;
#[cfg(feature = "test-support")]
mod steady;
mod tray;
mod win_ui;
mod window;
mod windows;
mod workspace;
pub use background::{on_close, on_close_request, on_power, on_quit, on_reopen};
pub(crate) use clip_player::ClipSource;
pub use clip_player::{ClipBar, ClipPhase, ClipPlayer, ClipPlayers, ClipView};
pub use quit_confirm::on_quit_request;
pub(crate) use recorder::RecorderMic;
pub use recorder::{Devices, FakeCamera, FakeDevices, MicCapture};
pub use state::State;
pub use state_launch::demo_downloads;
pub use win_ui::WinUi;
pub use window::{on_placement, on_visibility, on_window, placement_of, poll, view};
use windows::Frame;
pub use windows::{WinId, enter_window, leave_window};
pub use workspace::WsUi;
use workspace::{Editing, Workspace};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Signin {
    Idle,
    Running,
    Cancelled,
    Failed(String),
}

/// Which message list a row, an edit or a menu belongs to. The root of an open thread is in both
/// lists, so each one scopes its element keys and its edit state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Channel,
    Thread,
    /// A card of the Threads view. The number names its thread for as long as the app runs
    /// ([`State::card_pane`]), so it never turns into another one as the list changes.
    Card(u32),
}

impl Slot {
    fn prefix(self) -> &'static str {
        match self {
            Slot::Channel => "",
            Slot::Thread => "thread-",
            Slot::Card(_) => "card-",
        }
    }

    /// The place of what is kept per kind of list.
    fn at(self) -> usize {
        match self {
            Slot::Channel => 0,
            Slot::Thread => 1,
            Slot::Card(_) => 2,
        }
    }
}

/// A [`Slot`] of one window. It outlives the window's turn: the clip that plays, a recording and
/// a dialog's way back keep it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pane {
    pub win: WinId,
    pub slot: Slot,
}

impl Pane {
    /// The main window's panes.
    pub const CHANNEL: Pane = Pane {
        win: WinId::MAIN,
        slot: Slot::Channel,
    };
    pub const THREAD: Pane = Pane {
        win: WinId::MAIN,
        slot: Slot::Thread,
    };

    pub(crate) fn is_thread(self) -> bool {
        self.slot == Slot::Thread
    }

    /// The conversation's own message list.
    pub(crate) fn is_channel(self) -> bool {
        self.slot == Slot::Channel
    }

    /// A thread's reply box: the thread pane's or a card's.
    pub(crate) fn is_reply(self) -> bool {
        !self.is_channel()
    }

    pub(crate) fn is_card(self) -> bool {
        matches!(self.slot, Slot::Card(_))
    }

    /// Prefix of the element keys of this pane's rows and composer. Each window has a tree of
    /// its own, so its keys need no window.
    pub(crate) fn prefix(self) -> &'static str {
        self.slot.prefix()
    }
}

/// What one pane's list and composer are about.
struct PaneInfo<'a> {
    channel: &'a str,
    /// Key of the composer text.
    id: String,
    /// The thread root for the reply pane.
    thread_ts: Option<&'a str>,
    rows: &'a [Arc<MessageRow>],
    last_own_ts: Option<&'a str>,
    list_key: String,
}

/// [`State::pane_info`] of the conversation `v`. `None` while the pane has no conversation or
/// thread, and for a card, which is not part of it ([`State::slot_info`]).
fn pane_info_in(v: &ConvView, slot: Slot) -> Option<PaneInfo<'_>> {
    Some(match slot {
        Slot::Card(_) => return None,
        Slot::Channel => {
            let channel = v.selected.as_deref()?;
            PaneInfo {
                channel,
                id: composer_key(channel, None),
                thread_ts: None,
                rows: &v.messages,
                last_own_ts: v.last_own_ts.as_deref(),
                list_key: messages::LIST_KEY.to_string(),
            }
        }
        Slot::Thread => {
            let t = v.thread.as_ref()?;
            PaneInfo {
                channel: &t.channel,
                id: composer_key(&t.channel, Some(&t.root_ts)),
                thread_ts: Some(&t.root_ts),
                rows: &t.rows,
                last_own_ts: t.last_own_ts.as_deref(),
                list_key: thread::list_key(&t.root_ts),
            }
        }
    })
}
