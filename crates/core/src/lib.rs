//! Mrkdwn parsing, view rows, cache-first sync and demo data. No Rune.

mod compose;
mod custom_emoji;
mod demo;
mod demo_media;
mod drafts;
mod emoji_alias;
mod media;
mod model;
mod mrkdwn;
mod realtime;
mod rows;
mod source;
mod sync;
mod tz;
mod view;

pub use compose::{edit_changed, edit_text, encode_outgoing, search_emoji};
pub use custom_emoji::{CustomEmoji, CustomTarget};
pub use drafts::composer_key;
pub use media::{
    DEFAULT_CACHE_CAP, DEFAULT_MEMORY_CAP, DownloadState, MediaKey, MediaOptions, MediaState,
};
pub use mrkdwn::{EmojiRef, NameLookup, Span, TextStyle, emoji_ref, parse_mrkdwn};
pub use realtime::Realtime;
pub use source::{SlackSource, Source};
pub use sync::{Command, Core, Status, ViewState};
pub use tz::{system_tz, tz_from};
pub use view::{
    ChannelKind, ChannelRow, FileRow, ImagePreview, MessageRow, ReactionRow, RowContext, SendState,
    SidebarSection, ThreadView, badge_text, initial, message_rows, reply_label, sidebar,
    size_label,
};
