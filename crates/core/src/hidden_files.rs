//! The files that no longer show: deleted ones, and yours while Slack is asked to delete them.

use crate::model::Model;
use slack_store::FileRecord;
use std::collections::HashSet;
use std::sync::Arc;

/// Rows and lists leave these out when they are built, so a refused delete needs no undo, and an
/// answer that Slack made before a delete brings nothing back.
#[derive(Debug, Default)]
pub struct HiddenFiles {
    /// [`crate::ViewState::deleted_files`].
    pub(crate) deleted: Arc<HashSet<String>>,
    deleting: HashSet<String>,
    /// Counts the changes.
    pub(crate) generation: u64,
}

impl HiddenFiles {
    pub(crate) fn hides(&self, id: &str) -> bool {
        self.deleted.contains(id) || self.deleting.contains(id)
    }
}

/// Whether `me` can delete `f`: its uploader. Nobody can while that is unknown.
pub(crate) fn deletable(f: &FileRecord, me: Option<&str>) -> bool {
    me.is_some() && f.user.as_deref() == me
}

/// The page "Edit in browser" opens: only for a text snippet of yours that names one.
pub(crate) fn edit_url(f: &FileRecord, me: Option<&str>) -> Option<String> {
    let own = deletable(f, me) && f.mode.as_deref() == Some("snippet");
    let link = own.then(|| f.edit_link.as_ref().or(f.permalink.as_ref()));
    link.flatten().cloned()
}

impl Model {
    /// Hides your file `id` while Slack is asked to delete it. False when a loaded copy says it
    /// is not yours, or it is hidden already.
    pub(crate) fn deleting_file(&mut self, id: &str) -> bool {
        if self.hidden_files.hides(id) || !self.may_delete(id) {
            return false;
        }
        self.hidden_files.deleting.insert(id.into());
        self.hidden_changed();
        true
    }

    fn may_delete(&self, id: &str) -> bool {
        let listed = self.listed_file(id).map(|e| &e.file);
        let messages = self.conversations().flat_map(|c| c.loaded());
        let messages = messages.chain(self.views.threads.records());
        let copies = messages.flat_map(|m| &m.files).chain(listed);
        let copies: Vec<_> = copies.filter(|f| f.id == id).collect();
        let me = self.self_id.as_deref();
        copies.is_empty() || copies.iter().any(|f| deletable(f, me))
    }

    /// Slack did not delete file `id`: it shows again where it was. False when it was deleted
    /// meanwhile all the same.
    pub(crate) fn file_kept(&mut self, id: &str) -> bool {
        let shows = self.hidden_files.deleting.remove(id);
        if shows {
            self.hidden_changed();
        }
        shows
    }

    /// File `id` was deleted, by anyone: it leaves the messages and the lists. False when that
    /// was known.
    pub(crate) fn file_gone(&mut self, id: &str) -> bool {
        self.hidden_files.deleting.remove(id);
        if !Arc::make_mut(&mut self.hidden_files.deleted).insert(id.into()) {
            return false;
        }
        self.hidden_changed();
        self.views.files.gone(id);
        let searches = [&mut self.search, &mut self.search_closed];
        for s in searches.into_iter().flatten() {
            s.file_gone(id);
        }
        for c in self.conversations_mut() {
            c.channel_files.files.gone(id);
        }
        self.views.file_gone_listed(id);
        for list in self.conversations_mut().flat_map(|c| c.lists_mut()) {
            for ts in list.with_file(id) {
                list.update(&ts, |m| {
                    m.files.retain(|f| f.id != id);
                    m.files_deleted = true;
                });
            }
        }
        true
    }

    fn hidden_changed(&mut self) {
        self.hidden_files.generation += 1;
        self.views.touch();
        for c in self.conversations_mut() {
            c.channel_files.touch();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_your_own_snippet_with_a_link_is_edited_in_the_browser() {
        let mine = FileRecord {
            user: Some("U1".into()),
            mode: Some("snippet".into()),
            permalink: Some("https://x.test/page".into()),
            edit_link: Some("https://x.test/edit".into()),
            ..FileRecord::default()
        };
        let link = |f: &FileRecord| edit_url(f, Some("U1"));
        assert_eq!(link(&mine).as_deref(), Some("https://x.test/edit"));
        let mut f = mine.clone();
        f.edit_link = None;
        assert_eq!(link(&f).as_deref(), Some("https://x.test/page"));
        f.permalink = None;
        assert_eq!(link(&f), None);
        assert_eq!(edit_url(&mine, Some("U2")), None);
        assert_eq!(edit_url(&mine, None), None);
        let hosted = FileRecord {
            mode: Some("hosted".into()),
            ..mine
        };
        assert_eq!(link(&hosted), None);
    }
}
