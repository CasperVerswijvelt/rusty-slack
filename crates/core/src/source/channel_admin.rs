//! The calls for editing bookmarks and for a channel's settings.

use crate::channel_admin::Posting;
use slack_api::{Bookmark, BookmarkChange, Result};
use std::future::Future;

/// The part of [`super::SlackSource`] for bookmarks and channel settings. A fake that needs none
/// of it writes `impl ChannelAdminSource for X {}`. Adding a link is
/// [`super::SlackSource::bookmarks_add`].
pub trait ChannelAdminSource: Send + Sync {
    /// `bookmarks.edit`; the bookmark as it is now when Slack returns it.
    fn bookmark_edit(
        &self,
        _channel: &str,
        _id: &str,
        _change: &BookmarkChange,
    ) -> impl Future<Output = Result<Option<Bookmark>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `bookmarks.remove`; a folder goes with its links, one already gone is no error.
    fn bookmark_remove(
        &self,
        _channel: &str,
        _id: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `bookmarks.add` of a folder (`emoji` as `:name:`); the new one when Slack returns it.
    fn bookmark_folder_add(
        &self,
        _channel: &str,
        _title: &str,
        _emoji: Option<&str>,
    ) -> impl Future<Output = Result<Option<Bookmark>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Puts the bookmarks `ids`, all on the bar or all in one folder, in this order.
    fn bookmark_reorder(
        &self,
        _channel: &str,
        _ids: &[String],
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Whether `bookmark_reorder` works.
    fn bookmark_order_editable(&self) -> bool {
        crate::bookmarks::BOOKMARK_ORDER_AVAILABLE
    }
    /// `conversations.unarchive`: you become a member.
    fn conversation_unarchive(&self, _channel: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Turns a public channel into a private one.
    fn conversation_make_private(&self, _channel: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Whether `conversation_make_private` works.
    fn can_make_private(&self) -> bool {
        crate::channel_admin::CONVERT_PRIVATE_AVAILABLE
    }
    fn posting_permissions(&self, _channel: &str) -> impl Future<Output = Result<Posting>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    fn set_posting_permissions(
        &self,
        _channel: &str,
        _posting: &Posting,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Whether the posting permissions can be read and set.
    fn posting_editable(&self) -> bool {
        crate::channel_admin::POSTING_PERMISSIONS_AVAILABLE
    }
}
