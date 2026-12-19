//! The Files view (D17): the newest files visible to you, from `files.list`. In memory only;
//! fetching lives in `sync/files.rs`.

use crate::model::{Model, Names};
use crate::mrkdwn::NameLookup;
use crate::view::{file_row, title};
use crate::view_sidebar::channel_row;
use crate::views::ViewStatus;
use chrono::TimeZone;
use slack_store::FileRecord;

/// Files the view loads: the first page of `files.list`.
pub(crate) const FILES_PAGE: u32 = 50;

/// One file of the Files view, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct FileItem {
    /// [`crate::Command::DownloadViewFile`] names it by this.
    pub id: String,
    pub name: String,
    /// "PDF", "PNG", "Zip".
    pub kind_label: String,
    /// "1.2 MB"; empty when unknown.
    pub size_label: String,
    /// Who shared it; empty while unknown.
    pub sharer: String,
    /// Where it was shared first: `#name`, the person or the group's people; empty when
    /// nowhere you can see.
    pub title: String,
    /// When it was shared, such as "Dec 14th at 16:28"; empty when unknown.
    pub date_label: String,
}

/// Files state in the model.
#[derive(Default)]
pub(crate) struct Files {
    pub state: ViewStatus,
    pub entries: Vec<Entry>,
    /// Numbers loads: an answer for an older one is dropped.
    pub seq: u64,
}

pub(crate) struct Entry {
    /// The record downloads use (its url without a token).
    pub file: FileRecord,
    pub user: Option<String>,
    pub created: Option<i64>,
    /// The first channel, group or DM it was shared in.
    pub channel: Option<String>,
}

impl Files {
    pub fn file(&self, id: &str) -> Option<&FileRecord> {
        self.entries.iter().map(|e| &e.file).find(|f| f.id == id)
    }
}

impl Model {
    pub(crate) fn file_rows(&self, tz: chrono_tz::Tz) -> Vec<FileItem> {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.emoji,
            self.self_id.as_deref(),
        );
        self.views
            .files
            .entries
            .iter()
            .map(|e| {
                let row = file_row(&e.file);
                let title = e.channel.as_deref().map_or_else(String::new, |id| {
                    match self.convs.iter().find(|c| c.id == id) {
                        Some(c) => title(&channel_row(c, &names)),
                        None => names
                            .channel(id)
                            .map_or_else(String::new, |n| format!("#{n}")),
                    }
                });
                let date_label = e
                    .created
                    .and_then(|t| tz.timestamp_opt(t, 0).single())
                    .map_or_else(String::new, |t| crate::search_state::stamp(&t));
                FileItem {
                    id: e.file.id.clone(),
                    name: row.name,
                    kind_label: row.kind_label,
                    size_label: row.size_label,
                    sharer: e
                        .user
                        .as_deref()
                        .and_then(|u| names.user(u))
                        .unwrap_or_default(),
                    title,
                    date_label,
                }
            })
            .collect()
    }
}
