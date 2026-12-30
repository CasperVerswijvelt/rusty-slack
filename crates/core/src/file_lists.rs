//! The lists of files a view shows, and what the app asks of a file in them.

use crate::gallery::GalleryList;
use crate::{ChannelFileRow, FileItem, ViewState};

/// The lists of files that can show, in the order they are looked through. A new one goes here
/// and in [`ViewState::files_of`].
const FILE_LISTS: [GalleryList; 3] = [
    GalleryList::SearchFiles,
    GalleryList::FilesView,
    GalleryList::ChannelFiles,
];

impl ViewState {
    /// The files `list` shows, in its order; `None` when it is not there or lists messages.
    pub(crate) fn files_of(&self, list: GalleryList) -> Option<Vec<&FileItem>> {
        Some(match list {
            GalleryList::Conversation | GalleryList::Thread => return None,
            GalleryList::SearchFiles => {
                let search = self.search.as_ref()?;
                search.tabs.files.rows.iter().collect()
            }
            GalleryList::FilesView => self.view.as_ref()?.files()?.iter().collect(),
            GalleryList::ChannelFiles => {
                let rows = self.channel_files.as_ref()?.rows.iter();
                rows.filter_map(|r| match r {
                    ChannelFileRow::File(f) => Some(f),
                    ChannelFileRow::Link(_) => None,
                })
                .collect()
            }
        })
    }

    fn file_lists(&self) -> impl Iterator<Item = Vec<&FileItem>> {
        FILE_LISTS
            .into_iter()
            .filter_map(|list| self.files_of(list))
    }

    /// The file listed beside file `id`, for the focus when that one goes: the next, else the one
    /// before.
    pub fn file_beside(&self, id: &str) -> Option<&str> {
        let place = |l: &Vec<&FileItem>| l.iter().position(|f| f.id == id);
        let (files, at) = self
            .file_lists()
            .find_map(|l| place(&l).map(|at| (l, at)))?;
        let beside = files.get(at + 1).or_else(|| files.get(at.checked_sub(1)?));
        beside.map(|f| f.id.as_str())
    }

    /// The name of file `id` when some loaded copy of it is yours to delete.
    pub fn own_file_name(&self, id: &str) -> Option<&str> {
        let thread = self.thread.iter().flat_map(|t| &t.rows);
        let mut shared = self.messages.iter().chain(thread).flat_map(|m| &m.files);
        let shared = shared.find(|f| f.id == id && f.can_delete);
        shared.map(|f| f.name.as_str()).or_else(|| {
            let mut listed = self.file_lists().flatten();
            let mine = listed.find(|f| f.id == id && f.can_delete);
            mine.map(|f| f.name.as_str())
        })
    }

    /// [`crate::FileRow::edit_url`] of file `id`, wherever it is shown.
    pub fn edit_url(&self, id: &str) -> Option<&str> {
        let thread = self.thread.iter().flat_map(|t| &t.rows);
        let mut shared = self.messages.iter().chain(thread).flat_map(|m| &m.files);
        let shared = shared
            .find(|f| f.id == id)
            .and_then(|f| f.edit_url.as_deref());
        shared.or_else(|| {
            let mut listed = self.file_lists().flatten();
            listed.find(|f| f.id == id)?.edit_url.as_deref()
        })
    }
}
