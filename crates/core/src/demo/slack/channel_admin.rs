//! [`DemoSource`] as a [`ChannelAdminSource`]: everything works, also what a real account lacks.

use super::*;
use crate::channel_admin::Posting;
use crate::source::ChannelAdminSource;
use slack_api::{Bookmark, BookmarkChange};

impl ChannelAdminSource for DemoSource {
    async fn bookmark_edit(
        &self,
        channel: &str,
        id: &str,
        change: &BookmarkChange,
    ) -> slack_api::Result<Option<Bookmark>> {
        self.pin_state.edit_bookmark(channel, id, change).map(Some)
    }
    async fn bookmark_remove(&self, channel: &str, id: &str) -> slack_api::Result<()> {
        self.pin_state.remove_bookmark(channel, id)
    }
    async fn bookmark_folder_add(
        &self,
        channel: &str,
        title: &str,
        emoji: Option<&str>,
    ) -> slack_api::Result<Option<Bookmark>> {
        let state = &self.pin_state;
        Ok(Some(state.add_bookmark(channel, title, None, emoji, None)))
    }
    async fn bookmark_reorder(&self, channel: &str, ids: &[String]) -> slack_api::Result<()> {
        self.pin_state.reorder_bookmarks(channel, ids)
    }
    fn bookmark_order_editable(&self) -> bool {
        true
    }
    async fn conversation_unarchive(&self, channel: &str) -> slack_api::Result<()> {
        self.unarchive_demo(channel)
    }
    async fn conversation_make_private(&self, channel: &str) -> slack_api::Result<()> {
        self.make_private_demo(channel)
    }
    fn can_make_private(&self) -> bool {
        true
    }
    async fn posting_permissions(&self, channel: &str) -> slack_api::Result<Posting> {
        Ok(self.posting_demo(channel))
    }
    async fn set_posting_permissions(
        &self,
        channel: &str,
        posting: &Posting,
    ) -> slack_api::Result<()> {
        self.set_posting_demo(channel, *posting);
        Ok(())
    }
    fn posting_editable(&self) -> bool {
        true
    }
}
