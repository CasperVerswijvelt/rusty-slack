//! The Files view's filters (D7): what is chosen, and what the UI draws of it. Fetching
//! lives in `sync/files.rs`.

use crate::files::{FileClass, file_class};
use crate::files_recent::FilesTab;
use crate::model::Model;
use crate::search_filters::{Known, PersonOption, person_option};
use crate::views::ViewStatus;
use slack_api::{FileEntry, FileTypes};
use std::sync::Arc;

/// The type filter: the documented `types` of `files.list`, nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Images,
    Pdfs,
    Snippets,
    Archives,
    Posts,
    GoogleDocs,
}

const KINDS: [(FileKind, &str); 6] = [
    (FileKind::Images, "Images"),
    (FileKind::Pdfs, "PDFs"),
    (FileKind::Snippets, "Snippets"),
    (FileKind::Archives, "Archives"),
    (FileKind::Posts, "Posts"),
    (FileKind::GoogleDocs, "Google Docs"),
];

impl FileKind {
    pub(crate) fn types(self) -> FileTypes {
        match self {
            FileKind::Images => FileTypes::Images,
            FileKind::Pdfs => FileTypes::Pdfs,
            FileKind::Snippets => FileTypes::Snippets,
            FileKind::Archives => FileTypes::Zips,
            FileKind::Posts => FileTypes::Spaces,
            FileKind::GoogleDocs => FileTypes::Gdocs,
        }
    }

    /// Whether `e` is of this kind: for a file search, which has no type parameter.
    pub(crate) fn matches(self, e: &FileEntry) -> bool {
        let filetype = e.file.filetype.as_deref();
        let mimetype = e.file.mimetype.as_deref();
        match self {
            FileKind::Images => mimetype.is_some_and(|m| m.starts_with("image/")),
            FileKind::Pdfs => filetype == Some("pdf"),
            FileKind::Snippets => e.file.mode.as_deref() == Some("snippet"),
            FileKind::Archives => file_class(filetype, mimetype) == FileClass::Archive,
            FileKind::Posts => e.file.mode.as_deref() == Some("post"),
            FileKind::GoogleDocs => matches!(filetype, Some("gdoc" | "gsheet" | "gpres")),
        }
    }
}

impl From<FileTypes> for FileKind {
    fn from(t: FileTypes) -> FileKind {
        match t {
            FileTypes::Images => FileKind::Images,
            FileTypes::Pdfs => FileKind::Pdfs,
            FileTypes::Snippets => FileKind::Snippets,
            FileTypes::Zips => FileKind::Archives,
            FileTypes::Spaces => FileKind::Posts,
            FileTypes::Gdocs => FileKind::GoogleDocs,
        }
    }
}

/// What the Files view is narrowed to; not saved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilesFilter {
    pub kind: Option<FileKind>,
    /// The id of the person who shared the files.
    pub person: Option<String>,
    /// Search words, as typed.
    pub text: String,
}

/// The people listed for the person picker's `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesPeople {
    pub text: String,
    pub options: Arc<Vec<PersonOption>>,
}

/// The controls of the Files view, and how its list stands ([`crate::ViewState::files_bar`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FilesBar {
    /// The list shown; the filters narrow [`FilesTab::All`] only.
    pub tab: FilesTab,
    pub kind: Option<FileKind>,
    /// Every type to choose from, with its label.
    pub kinds: &'static [(FileKind, &'static str)],
    pub kind_label: Option<&'static str>,
    /// The chosen person.
    pub person: Option<PersonOption>,
    pub text: String,
    /// Something is set: an empty list reads "No files match", with "Clear filters"
    /// (a [`crate::FilesCommand::Filter`] of the default).
    pub active: bool,
    /// The first page of this filter has not answered. The rows of another one are gone.
    pub loading: bool,
    pub loading_more: bool,
    /// [`crate::FilesCommand::LoadMore`] has a page to load.
    pub has_more: bool,
    /// The last [`crate::FilesCommand::LoadMore`] failed: offer to retry, do not ask again
    /// by itself.
    pub more_error: Option<String>,
    /// Counts the loads that ended, so a new value means an answer.
    pub answered: u64,
    /// The answer to the last [`crate::FilesCommand::People`].
    pub people: Option<FilesPeople>,
}

impl Model {
    /// How the shown list of the Files view stands.
    pub(crate) fn files_state(&self) -> ViewStatus {
        let f = &self.views.files;
        match f.recent.tab {
            FilesTab::All => f.state.clone(),
            FilesTab::Recent => f.recent.state.clone(),
        }
    }

    pub(crate) fn files_bar(&self) -> FilesBar {
        let f = &self.views.files;
        let r = &f.recent;
        if r.tab == FilesTab::Recent {
            let none = r.rows().next().is_none();
            return FilesBar {
                tab: r.tab,
                kinds: &KINDS,
                loading: r.busy && none,
                loading_more: r.busy && !none,
                has_more: !r.busy && r.has_more(),
                more_error: r.more_error.clone(),
                answered: r.answered,
                ..FilesBar::default()
            };
        }
        let filter = &f.filter;
        let known = Known::of(self);
        let person = filter.person.as_deref().map(|id| match known.user(id) {
            Some(u) => person_option(u, &known),
            None => PersonOption {
                id: id.into(),
                name: id.into(),
                avatar: None,
                tile: String::new(),
            },
        });
        FilesBar {
            tab: r.tab,
            kind: filter.kind,
            kinds: &KINDS,
            kind_label: filter
                .kind
                .and_then(|k| KINDS.iter().find(|(x, _)| *x == k))
                .map(|(_, label)| *label),
            active: filter.kind.is_some()
                || filter.person.is_some()
                || !filter.text.trim().is_empty(),
            person,
            text: filter.text.clone(),
            loading: f.loading(),
            loading_more: f.loading_more(),
            has_more: !f.loading() && f.next.is_some(),
            more_error: f.more_error.clone(),
            answered: f.answered,
            people: f.people.clone(),
        }
    }
}
