//! Cache-first sync on its own runtime thread, and the published view.

mod absent;
mod ac;
mod activity;
mod add_list;
mod attach;
mod availability;
mod back;
mod beside;
mod bookmark_command;
mod bookmarks;
mod channel_admin;
mod channel_admin_command;
mod channel_files;
mod channels;
mod cleanup;
mod closed_dms;
mod command;
mod content_records;
mod conv_view;
mod core_handle;
mod ctx;
mod details;
pub(crate) mod dialogs;
pub(crate) mod disk;
mod display;
mod dnd;
mod element_records;
mod emoji;
mod file_delete;
mod file_edit;
mod files;
mod full;
mod gif_command;
mod gifs;
mod groups;
mod header_tabs;
mod history;
mod in_turn;
mod interact;
mod kept_files;
mod later;
mod launch;
mod link_open;
mod model_handle;
mod mute;
mod new_message;
mod no_session;
mod notes;
mod notice_command;
mod notify;
mod options;
mod outgoing;
mod people;
mod pins;
mod posted;
mod pref_writes;
mod presence;
mod profile;
mod profile_full;
mod reactions;
mod read_marks;
mod recording;
mod reminders;
mod reread;
mod scheduled;
mod scheduled_command;
mod section_layout;
mod section_list;
mod section_queue;
mod section_writes;
mod sections;
mod sent;
mod side_choices;
mod sidebar_filter;
pub(crate) use sidebar_filter::FilterChoices;
mod dm_notice;
mod pdf;
mod quit;
mod serve;
mod share;
pub use quit::quit_question;
pub(crate) mod slash;
mod slash_write;
pub(crate) use slash_write::Asked;
mod snippet;
mod status;
pub(crate) mod take_back;
mod text_files;
mod thread_cards;
mod toast;
mod unfurl;
mod uploads;
mod used;
mod user_store;
mod users;
mod view_state;
mod views;
mod vip;
pub(crate) use vip::name_people as name_vips;
mod windows;
mod writes;

pub(crate) use ac::refresh_groups;
pub(crate) use activity::refresh_badge as refresh_activity_badge;
pub use availability::Availability;
pub use bookmark_command::BookmarkCommand;
pub(crate) use bookmarks::on_event as on_bookmark_event;
pub(crate) use channel_admin::{on_archived, on_deleted};
pub use channel_admin_command::ChannelAdminCommand;
pub(crate) use channel_files::changed as channel_files_changed;
pub use channels::MPIM_MAX;
pub(crate) use channels::{load_channel_list, load_known};
pub(crate) use closed_dms::{
    ClosedDms, closed_elsewhere, counts_arrived, message_arrived, opened_elsewhere,
    opening as opening_dm,
};
pub use command::Command;
pub use core_handle::Core;
use core_handle::Shared;
pub(crate) use details::{on_member, on_note_message, on_open as details_on_open, on_renamed};
pub(crate) use dm_notice::{
    on_connect as dm_notice_on_connect, on_event as on_dnd_of, on_open as dm_notice_on_open,
};
pub(crate) use dnd::refresh as refresh_dnd;
pub(crate) use full::{sync_fresh, sync_fresh_or_limit, sync_or_limit};
pub use gif_command::GifCommand;
pub(crate) use history::{
    Pass, cache_latest, cached_before, fetch_history_in_pass, fetch_thread, open_thread,
    thread_fetch_failed,
};
pub use interact::APP_ACTIONS_AVAILABLE;
#[cfg(feature = "test-support")]
pub use launch::team_media_dir;
pub use notice_command::NoticeCommand;
pub(crate) use pins::{on_added as on_pin_added, on_removed as on_pin_removed};
pub(crate) use posted::file_event;
pub(crate) use pref_writes::store_shown;
pub(crate) use presence::{read as read_presence, reported as presence_reported};
pub(crate) use profile_full::changed as full_profile_changed;
pub(crate) use read_marks::{resend as resend_marks, send_wishes};
pub(crate) use reread::{List, on_connect as reread_on_connect, trigger as reread};
pub use scheduled::SCHEDULING_AVAILABLE;
pub use scheduled_command::ScheduledCommand;
pub(crate) use sent::Sent;
pub(crate) use views::UnreadLoad;
pub(crate) use views::threads_reconnected;
mod files_command;
mod files_recent;
pub(crate) use files_recent::looked as looked_at_file;
mod share_command;
pub(crate) use attach::local_media;
pub use cleanup::CleanupCommand;
pub use conv_view::ConvView;
pub use emoji::EmojiAddCommand;
pub(crate) use emoji::changed as emoji_changed;
pub(crate) use file_delete::gone as file_deleted;
pub use files_command::FilesCommand;
pub(crate) use notes::{Note, NoteOf};
pub use pdf::PdfCommand;
pub(crate) use pdf::Pdfs;
pub(crate) use section_layout::{forget as forget_section, seen as sections_seen};
pub(crate) use section_list::{PENDING, insert_section, place, remove_section, starred};
pub(crate) use section_queue::{
    HeldMap, HeldNames, InFlight, heard as section_heard, name_heard as section_name_heard,
    section_gone,
};
pub(crate) use sections::{SORT_PREF, record as section_record, store_list as store_sections};
pub(crate) use serve::{Ctx, SyncError};
pub use share::ForwardTarget;
pub(crate) use share::targets as forward_targets;
pub use share_command::ShareCommand;
pub use snippet::SnippetCommand;
pub use text_files::TextFilesCommand;
pub use thread_cards::ThreadsCommand;
pub use toast::Toast;
pub(crate) use toast::ToastState;
pub(crate) use unfurl::remove_attachment;
pub(crate) use users::{authors, conv_record, drop_token, file_record, records, user_record};
pub use view_state::{RailBadge, Status, ViewState};
pub(crate) use view_state::{jump_item, jump_items_of};
pub use vip::VipCommand;
pub use windows::{Win, WindowCommand};
pub(crate) use writes::now_ts;
pub(crate) use writes::{spelled, toggle};

/// Messages fetched and shown per conversation.
pub(crate) const HISTORY_LIMIT: usize = 100;
/// Replies asked for per `conversations.replies` page.
const THREAD_PAGE: u32 = 200;
/// Most replies a thread loads (D31).
const THREAD_CAP: usize = 1000;
/// How long the newest message must stay in view before it counts as read (D9).
pub(crate) const VIEWED_DELAY: std::time::Duration = std::time::Duration::from_secs(1);
/// The longest [`Core::flush_drafts`] waits for the sync thread.
const FLUSH_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
/// Shown when the platform secret store would not give the saved session (denied or failed).
#[cfg(target_os = "macos")]
const KEYCHAIN_UNREADABLE: &str = "Couldn't read your saved Slack session from the Keychain.";
#[cfg(target_os = "windows")]
const KEYCHAIN_UNREADABLE: &str =
    "Couldn't read your saved Slack session from the credential store.";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const KEYCHAIN_UNREADABLE: &str = "Couldn't read your saved Slack session from the secret store.";
/// Said at the start, and shown after the first sync, when the cache file could not be opened.
const MEMORY_CACHE: &str = "Cache unavailable: drafts will not be kept.";

/// A [`Command::FlushDrafts`] ticket. Its fields are private: only [`Core`] makes one.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlushTicket {
    ticket: u64,
    /// The app quits: the read marks due are sent too ([`Core::flush_all`]).
    quit: bool,
}
