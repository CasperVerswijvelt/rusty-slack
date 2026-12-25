//! The fake's bookmark writes: each waits for its gate, then changes the list Slack holds.

use super::*;
use slack_api::BookmarkChange;
use tokio::sync::oneshot;

impl Shared {
    /// Holds the next bookmark write (not an added link) that has no gate yet.
    pub fn hold_bookmark_write(&self) -> oneshot::Sender<Result<(), &'static str>> {
        let (tx, rx) = oneshot::channel();
        self.bookmark_gates.lock().unwrap().push_back(rx);
        tx
    }

    /// Refuses the next bookmark write that has no gate yet with `code`.
    pub fn refuse_bookmark_write(&self, code: &'static str) {
        self.hold_bookmark_write().send(Err(code)).unwrap();
    }
}

impl Fake {
    async fn bookmark_write(&self, words: String) -> slack_api::Result<()> {
        self.s.bookmark_log.lock().unwrap().push(words);
        let gate = self.s.bookmark_gates.lock().unwrap().pop_front();
        match gate {
            Some(gate) => gate
                .await
                .unwrap()
                .map_err(|code| slack_api::Error::Slack { code: code.into() }),
            None => Ok(()),
        }
    }
}

impl ChannelAdminSource for Fake {
    async fn bookmark_edit(
        &self,
        _: &str,
        id: &str,
        change: &BookmarkChange,
    ) -> slack_api::Result<Option<Bookmark>> {
        self.bookmark_write(format!("edit {id} {}", change.title))
            .await?;
        let mut list = self.s.bookmarks.lock().unwrap();
        let b = list.iter_mut().find(|b| b.id == id).unwrap();
        b.title = change.title.clone();
        if let Some(link) = &change.link {
            b.link = Some(link.clone());
        }
        if let Some(emoji) = &change.emoji {
            b.emoji = Some(emoji.clone());
        }
        Ok(Some(b.clone()))
    }
    async fn bookmark_remove(&self, _: &str, id: &str) -> slack_api::Result<()> {
        self.bookmark_write(format!("remove {id}")).await?;
        let gone = |b: &Bookmark| b.id == id || b.parent_id.as_deref() == Some(id);
        self.s.bookmarks.lock().unwrap().retain(|b| !gone(b));
        Ok(())
    }
    async fn bookmark_folder_add(
        &self,
        _: &str,
        title: &str,
        emoji: Option<&str>,
    ) -> slack_api::Result<Option<Bookmark>> {
        self.bookmark_write(format!("folder {title}")).await?;
        let mut b = bookmark("BkDir", title, "zz", None);
        b.link = None;
        b.emoji = emoji.map(Into::into);
        b.kind = "local_folder".into();
        self.s.bookmarks.lock().unwrap().push(b.clone());
        Ok(Some(b))
    }
    async fn bookmark_reorder(&self, _: &str, ids: &[String]) -> slack_api::Result<()> {
        self.bookmark_write(format!("order {}", ids.join(",")))
            .await?;
        // Those not named come first.
        let place = |b: &Bookmark| ids.iter().position(|id| *id == b.id);
        self.s.bookmarks.lock().unwrap().sort_by_key(place);
        Ok(())
    }
    fn bookmark_order_editable(&self) -> bool {
        self.s.bookmark_order.load(Ordering::SeqCst)
    }
}
