//! The Files view (D17): the newest files visible to you, from `files.list`, or a file
//! search while there is search text. In memory only; fetching lives in `sync/files.rs`, the
//! filters in `files_filter.rs`.

use crate::files_filter::{FilesFilter, FilesPeople};
use crate::files_recent::{FilesTab, Recent};
use crate::hidden_files::{HiddenFiles, deletable, edit_url};
use crate::model::{Model, Names};
use crate::mrkdwn::NameLookup;
use crate::sync::file_record;
use crate::view::{file_row, title, ts_num};
use crate::view_sidebar::channel_row;
use crate::viewer::FullImage;
use crate::views::ViewStatus;
use chrono::TimeZone;
use slack_api::{FileEntry, FileShare};
use slack_store::{ConversationRecord, FileRecord};

/// Files per page of `files.list`.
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
    /// [`crate::FilesCommand::DownloadViewFile`] names it by this.
    pub id: String,
    pub name: String,
    /// The description a picture was given.
    pub alt: Option<String>,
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
    /// The file's page, for Copy link and Share; `None` disables both.
    pub permalink: Option<String>,
    /// Where a text snippet of yours is edited, in the browser.
    pub edit_url: Option<String>,
    /// [`crate::FilesCommand::Jump`] has a message to look for.
    pub can_jump: bool,
    /// Kept outside Slack, or a post: opens in the browser and cannot be downloaded.
    pub external: bool,
    /// Yours: [`crate::FilesCommand::Delete`] takes it.
    pub can_delete: bool,
    /// What the large view can show of it; `None` opens it as a plain file.
    pub large: Option<LargeView>,
    /// What "Copy image" takes: pictures only.
    pub copy: Option<crate::CopyImage>,
}

/// What the large view can show of a listed file.
#[derive(Debug, Clone, PartialEq)]
pub enum LargeView {
    /// [`crate::ImageViewer::for_item`].
    Picture {
        full: FullImage,
        /// The thumbnail drawn while the full image loads.
        placeholder: Option<crate::MediaKey>,
    },
    /// [`crate::TextFilesCommand::Open`].
    Text,
    /// [`crate::PdfCommand::Open`], where [`crate::ViewState::can_view_pdf`].
    Pdf,
}

/// Files state in the model.
#[derive(Default)]
pub(crate) struct Files {
    pub state: ViewStatus,
    pub entries: Vec<Entry>,
    /// Numbers loads: an answer for an older one is dropped.
    pub seq: u64,
    pub filter: FilesFilter,
    /// The filter `entries` answer.
    pub shown: FilesFilter,
    pub busy: Busy,
    /// The page [`crate::FilesCommand::LoadMore`] asks for; `None` after the last.
    pub next: Option<u32>,
    pub more_error: Option<String>,
    /// Counts the loads that ended.
    pub answered: u64,
    pub people: Option<FilesPeople>,
    /// Numbers jumps: a `files.info` answer for an older one is dropped.
    pub jump_seq: u64,
    pub recent: Recent,
}

/// What the Files list is waiting for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Busy {
    #[default]
    Idle,
    /// The search text rests before it is asked.
    Waiting,
    First,
    More,
}

#[derive(Clone)]
pub(crate) struct Entry {
    /// The record downloads use (its url without a token).
    pub file: FileRecord,
    pub user: Option<String>,
    pub created: Option<i64>,
    /// The first channel, group or DM it was shared in.
    pub channel: Option<String>,
    /// Every channel, group and DM it is known to be shared in.
    pub places: Vec<String>,
    /// The messages it was shared in, where the answer says.
    pub shares: Vec<FileShare>,
    pub external: bool,
}

impl Files {
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.file.id == id)
    }

    /// File `id` was deleted: whether it was here.
    pub fn gone(&mut self, id: &str) -> bool {
        self.recent.gone(id);
        let before = self.entries.len();
        self.entries.retain(|e| e.file.id != id);
        let gone = self.entries.len() < before;
        if gone {
            step_back(&mut self.next);
        }
        gone
    }

    pub fn loading(&self) -> bool {
        matches!(self.busy, Busy::Waiting | Busy::First)
    }

    pub fn loading_more(&self) -> bool {
        self.busy == Busy::More
    }
}

/// A listed file went, so those of later pages moved up by one: the page before `next` is asked
/// again.
pub(crate) fn step_back(next: &mut Option<u32>) {
    if let Some(n) = next {
        *n = (*n - 1).max(1);
    }
}

impl From<FileEntry> for Entry {
    fn from(f: FileEntry) -> Entry {
        let mut file = file_record(f.file);
        file.user = file.user.or_else(|| f.user.clone());
        let all = f.channels.iter().chain(&f.groups).chain(&f.ims);
        let channel = all.clone().next().cloned();
        let shared = f.shares.iter().map(|s| &s.channel);
        let places = all.chain(shared).cloned().collect();
        Entry {
            external: file.kept_outside(),
            shares: f.shares,
            channel,
            places,
            file,
            user: f.user,
            created: f.created,
        }
    }
}

/// Whether the app knows conversation `id`, so it can be named and jumped to.
fn known(id: &str, names: &Names, convs: &[ConversationRecord]) -> bool {
    convs.iter().any(|c| c.id == id) || names.channel(id).is_some()
}

impl Model {
    /// File `id` among the lists that show files without their message: what Download, Jump
    /// and the large view read.
    pub(crate) fn listed_file(&self, id: &str) -> Option<&Entry> {
        let tab = &self.open.channel_files.files.items;
        let files = self.views.files.entry(id);
        files
            .or_else(|| self.views.files.recent.entry(id))
            .or_else(|| self.search.as_ref()?.file(id))
            .or_else(|| tab.iter().find(|e| e.file.id == id))
    }

    /// Where a jump to `e` goes: the newest share in `channel`, without one the first share
    /// in a conversation the app knows.
    pub(crate) fn share_of(&self, e: &Entry, channel: Option<&str>) -> Option<FileShare> {
        let names = self.names();
        let mut shares = e.shares.iter();
        match channel {
            Some(c) => shares
                .filter(|s| s.channel == c)
                .max_by_key(|s| ts_num(&s.ts)),
            None => shares.find(|s| known(&s.channel, &names, &self.convs)),
        }
        .cloned()
    }

    pub(crate) fn file_rows(&self, tz: chrono_tz::Tz) -> Vec<FileItem> {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let hidden = &self.hidden_files;
        let files = &self.views.files;
        match files.recent.tab {
            FilesTab::All => file_items(&files.entries, hidden, &names, &self.convs, tz),
            FilesTab::Recent => file_items(files.recent.rows(), hidden, &names, &self.convs, tz),
        }
    }
}

/// The rows of `entries`, in the Files view and in search results.
pub(crate) fn file_items<'a>(
    entries: impl IntoIterator<Item = &'a Entry>,
    hidden: &HiddenFiles,
    names: &Names,
    convs: &[ConversationRecord],
    tz: chrono_tz::Tz,
) -> Vec<FileItem> {
    entries
        .into_iter()
        .filter(|e| !hidden.hides(&e.file.id))
        .map(|e| file_item(e, names, convs, tz))
        .collect()
}

/// The row of `e`.
pub(crate) fn file_item(
    e: &Entry,
    names: &Names,
    convs: &[ConversationRecord],
    tz: chrono_tz::Tz,
) -> FileItem {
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
    // Unknown shares are asked for at the jump.
    let can_jump = e.shares.is_empty() || e.shares.iter().any(|s| known(&s.channel, names, convs));
    let text = row.text.is_some_and(|t| t.open);
    let large = row
        .full
        .map(|full| LargeView::Picture {
            full,
            placeholder: row.preview.map(|p| p.key),
        })
        .or_else(|| text.then_some(LargeView::Text))
        .or_else(|| row.pdf.then_some(LargeView::Pdf));
    // A picture without a thumbnail the large view opens still copies.
    let copy = crate::CopyImage::for_file(&e.file).filter(|_| !e.external);
    FileItem {
        copy,
        permalink: row.permalink,
        can_jump,
        external: e.external,
        can_delete: deletable(&e.file, names.me()),
        edit_url: edit_url(&e.file, names.me()),
        large,
        id: e.file.id.clone(),
        name: row.name,
        alt: row.alt,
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
