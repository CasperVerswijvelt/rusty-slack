//! The Files view (D17): the newest files visible to you, from `files.list`. In memory only;
//! fetching lives in `sync/files.rs`.

use crate::model::{Model, Names};
use crate::mrkdwn::NameLookup;
use crate::sync::file_record;
use crate::view::{file_row, title};
use crate::view_sidebar::channel_row;
use crate::views::ViewStatus;
use chrono::TimeZone;
use slack_api::FileEntry;
use slack_store::{ConversationRecord, FileRecord};

/// Files the view loads: the first page of `files.list`.
pub(crate) const FILES_PAGE: u32 = 50;

/// The look of a file's icon tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileClass {
    Image,
    Pdf,
    Archive,
    /// Word processor, presentation and similar documents.
    Document,
    Spreadsheet,
    /// Code, markup, data and plain text.
    Code,
    Other,
}

/// The class of a file from Slack's `filetype`, else the mimetype's family.
pub(crate) fn file_class(filetype: Option<&str>, mimetype: Option<&str>) -> FileClass {
    match filetype.unwrap_or("") {
        "pdf" => return FileClass::Pdf,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "svg" | "bmp" | "tiff" => {
            return FileClass::Image;
        }
        "doc" | "docx" | "ppt" | "pptx" | "pages" | "key" => return FileClass::Document,
        "xls" | "xlsx" | "numbers" => return FileClass::Spreadsheet,
        "zip" | "gzip" | "tgz" | "tar" | "rar" | "7z" | "bz2" => return FileClass::Archive,
        "csv" | "json" | "html" | "markdown" | "md" | "text" | "txt" | "xml" | "yaml" | "css"
        | "javascript" | "python" | "rust" | "go" | "java" | "ruby" | "php" | "shell" | "sh"
        | "sql" | "c" | "cpp" | "swift" | "typescript" => return FileClass::Code,
        _ => {}
    }
    match mimetype.and_then(|m| m.split('/').next()) {
        Some("image") => FileClass::Image,
        Some("text") => FileClass::Code,
        _ => FileClass::Other,
    }
}

/// One file of the Files view or a search, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct FileItem {
    /// [`crate::Command::DownloadViewFile`] names it by this.
    pub id: String,
    pub name: String,
    /// "PDF", "PNG", "Zip".
    pub kind_label: String,
    pub class: FileClass,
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

impl From<FileEntry> for Entry {
    fn from(f: FileEntry) -> Entry {
        Entry {
            channel: f.channels.into_iter().chain(f.groups).chain(f.ims).next(),
            file: file_record(f.file),
            user: f.user,
            created: f.created,
        }
    }
}

impl Model {
    pub(crate) fn file_rows(&self, tz: chrono_tz::Tz) -> Vec<FileItem> {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        file_items(&self.views.files.entries, &names, &self.convs, tz)
    }
}

/// The rows of `entries`, in the Files view and in search results.
pub(crate) fn file_items(
    entries: &[Entry],
    names: &Names,
    convs: &[ConversationRecord],
    tz: chrono_tz::Tz,
) -> Vec<FileItem> {
    entries
        .iter()
        .map(|e| {
            let row = file_row(&e.file);
            let title = e.channel.as_deref().map_or_else(String::new, |id| {
                match convs.iter().find(|c| c.id == id) {
                    Some(c) => title(&channel_row(c, names)),
                    None => names
                        .channel(id)
                        .map_or_else(String::new, |n| format!("#{n}")),
                }
            });
            let date_label = e
                .created
                .and_then(|t| tz.timestamp_opt(t, 0).single())
                .map_or_else(String::new, |t| {
                    crate::search_state::stamp(&t, names.clock())
                });
            FileItem {
                id: e.file.id.clone(),
                name: row.name,
                kind_label: row.kind_label,
                class: file_class(e.file.filetype.as_deref(), e.file.mimetype.as_deref()),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_classed_by_type_then_mimetype() {
        assert_eq!(file_class(Some("pdf"), None), FileClass::Pdf);
        assert_eq!(file_class(Some("png"), Some("image/png")), FileClass::Image);
        assert_eq!(file_class(Some("tgz"), None), FileClass::Archive);
        assert_eq!(file_class(Some("json"), None), FileClass::Code);
        assert_eq!(file_class(None, Some("image/x-new")), FileClass::Image);
        assert_eq!(
            file_class(Some("docx"), Some("application/zip")),
            FileClass::Document
        );
        assert_eq!(file_class(Some("xlsx"), None), FileClass::Spreadsheet);
        assert_eq!(
            file_class(Some("bin"), Some("application/zip")),
            FileClass::Other
        );
    }
}
