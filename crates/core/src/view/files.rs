//! The rows of a file attached to a message: its card, preview, size and type.

use crate::ViewState;
use crate::clip::{ClipKind, ClipRow};
use crate::media::{DownloadState, MediaKey};
use crate::text_files::TextPreview;
use crate::view::{MessageRow, SendState};
use crate::viewer::FullImage;
use slack_store::FileRecord;

/// A file attached to a message: an image preview, or a card with name, size and type.
#[derive(Debug, Clone, PartialEq)]
pub struct FileRow {
    pub id: String,
    pub name: String,
    /// A picture's alt text, where Slack gave one.
    pub alt: Option<String>,
    /// "1.2 MB"; empty when the size is not known.
    pub size_label: String,
    /// "PDF", "PNG", "Zip".
    pub kind_label: String,
    /// The card's second line: "1.2 MB \u{b7} PDF", or whichever of the two is known.
    pub info: String,
    /// Set for an image that can be shown inline.
    pub preview: Option<ImagePreview>,
    /// The image the viewer shows: the largest thumbnail Slack gave, else a small original.
    pub full: Option<FullImage>,
    /// The file's page in the workspace (Copy link to file).
    pub permalink: Option<String>,
    /// Where a text snippet of yours is edited, in the browser.
    pub edit_url: Option<String>,
    /// Set for video and audio, which play in place.
    pub clip: Option<ClipRow>,
    /// Set for a text file or snippet: its first lines, and what can be done with it.
    pub text: Option<TextPreview>,
    /// A PDF the large view can show where the system draws it
    /// ([`crate::ViewState::can_view_pdf`]).
    pub pdf: bool,
    /// Its content can be saved: not a file kept outside Slack.
    pub downloadable: bool,
    /// Yours: [`crate::FilesCommand::Delete`] takes it.
    pub can_delete: bool,
}

/// The description of a picture; `None` for a blank one and for any other file.
fn description(f: &FileRecord) -> Option<String> {
    let picture = (f.mimetype.as_deref()).is_some_and(|m| m.starts_with("image/"));
    let alt = f.alt.as_deref().map(str::trim);
    alt.filter(|a| picture && !a.is_empty()).map(Into::into)
}

impl ViewState {
    /// "Download all" for message `m` of `channel`: `None` with fewer than 2 files that can be
    /// saved or while it is not sent, else whether it can be pressed. Not while it runs, with no downloads folder, or
    /// when every one is saved.
    pub fn download_all(&self, channel: &str, m: &MessageRow) -> Option<bool> {
        let files: Vec<&FileRow> = (m.files.iter())
            .filter(|f| f.downloadable && !self.deleted_files.contains(&f.id))
            .collect();
        let running = || (self.download_batches.iter()).any(|(c, ts)| c == channel && *ts == m.ts);
        let unsaved = |f: &&FileRow| self.downloads.get(&f.id) != Some(&DownloadState::Done);
        let offered = m.send_state == SendState::Sent && files.len() >= 2;
        offered.then(|| self.can_download && !running() && files.iter().any(unsaved))
    }
}

/// How a file is drawn in a message list.
#[derive(Debug, PartialEq)]
pub enum FileLook<'a> {
    Image(&'a ImagePreview),
    /// A video, or a voice clip or audio file.
    Clip(&'a ClipRow),
    /// The first lines of a text file.
    Text(&'a TextPreview),
    /// Name, size and type, with its buttons.
    Card,
}

impl FileRow {
    /// With `previews` off nothing of a file is shown ahead of a press: only sound keeps its
    /// player, which has no picture.
    pub fn look(&self, previews: bool) -> FileLook<'_> {
        if let Some(c) = &self.clip {
            return match previews || c.kind == ClipKind::Audio {
                true => FileLook::Clip(c),
                false => FileLook::Card,
            };
        }
        if !previews {
            return FileLook::Card;
        }
        let lines = |p: &&TextPreview| p.expanded || !p.lines.is_empty();
        match (&self.preview, self.text.as_ref().filter(lines)) {
            (Some(p), _) => FileLook::Image(p),
            (None, Some(text)) => FileLook::Text(text),
            _ => FileLook::Card,
        }
    }
}

/// An inline image: what to load and the box it is drawn in, in logical px at 100% zoom.
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePreview {
    pub key: MediaKey,
    pub display_w: u32,
    pub display_h: u32,
}

impl ImagePreview {
    /// The box may not have the picture's own shape (no size was reported): draw it whole there.
    /// A picture that reports exactly that shape looks the same either way.
    pub fn draw_whole(&self) -> bool {
        (self.display_w, self.display_h) == crate::rows::content::UNSIZED
    }
}

/// The largest image preview box side in the app's design units (ruling 4: 360 px at 100%
/// zoom, which is 288 design units: the app scales them by 1.25).
pub(crate) const PREVIEW_MAX: u32 = 288;

pub(crate) fn file_row(f: &FileRecord) -> FileRow {
    let name = [&f.title, &f.name]
        .into_iter()
        .flatten()
        .find(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| "Untitled".into());
    let size_label = f.size.map(size_label).unwrap_or_default();
    let kind_label = kind_label(f.filetype.as_deref(), f.mimetype.as_deref());
    let clip = crate::clip::clip_row(f);
    FileRow {
        id: f.id.clone(),
        name,
        alt: description(f),
        info: match (size_label.is_empty(), kind_label.is_empty()) {
            (false, false) => format!("{size_label} \u{b7} {kind_label}"),
            (false, true) => size_label.clone(),
            // Kept outside Slack, without an address of it.
            _ if f.kept_outside() && f.url_private.is_none() && f.permalink.is_none() => {
                "Can't be opened here".into()
            }
            _ => kind_label.into(),
        },
        size_label,
        kind_label: kind_label.into(),
        preview: preview(f).filter(|_| clip.is_none()),
        full: crate::viewer::full(f).filter(|_| clip.is_none()),
        permalink: f.permalink.clone(),
        edit_url: None,
        clip,
        text: crate::text_files::preview(f),
        pdf: crate::pdf::offered(f),
        downloadable: crate::media::downloadable(f),
        can_delete: false,
    }
}

/// Mimetypes shown inline from the original when Slack gave no thumbnail.
pub(crate) const INLINE: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// The preview of an image file: the image fit in a [`PREVIEW_MAX`] square, never upscaled,
/// drawn from the smallest thumbnail that covers that box at 2x, else the largest one, else a
/// small original (`viewer::small_original`: a big one is a file card).
fn preview(f: &FileRecord) -> Option<ImagePreview> {
    let mime = f.mimetype.as_deref()?;
    if !mime.starts_with("image/") {
        return None;
    }
    let largest = f.thumbs.iter().max_by_key(|t| t.size);
    let (w, h) = match (f.original_w, f.original_h) {
        (Some(w), Some(h)) => (w, h),
        _ => largest.and_then(|t| t.w.zip(t.h))?,
    };
    if w == 0 || h == 0 {
        return None;
    }
    let scale = (PREVIEW_MAX as f64 / w.max(h) as f64).min(1.0);
    let display_w = ((w as f64 * scale).round() as u32).max(1);
    let display_h = ((h as f64 * scale).round() as u32).max(1);
    let covers = |t: &&slack_store::ThumbRecord| {
        t.w.is_some_and(|tw| tw >= 2 * display_w) && t.h.is_some_and(|th| th >= 2 * display_h)
    };
    let url = f
        .thumbs
        .iter()
        .filter(covers)
        .min_by_key(|t| t.size)
        .or(largest)
        .map(|t| t.url.clone())
        .or_else(|| crate::viewer::small_original(f).map(|(url, _)| url))?;
    Some(ImagePreview {
        key: MediaKey(url),
        display_w,
        display_h,
    })
}

/// A file size as Slack shows it: "340 KB", "1.2 MB" (1024-based, one decimal below 10).
pub fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if unit > 0 && v < 10.0 {
        let tenths = (v * 10.0).round() / 10.0;
        if tenths < 10.0 {
            let text = format!("{tenths:.1}");
            let text = text.strip_suffix(".0").unwrap_or(&text);
            return format!("{text} {}", UNITS[unit]);
        }
    }
    let mut n = v.round();
    if n >= 1024.0 && unit < UNITS.len() - 1 {
        n = 1.0;
        unit += 1;
    }
    format!("{} {}", n as u64, UNITS[unit])
}

/// A short file type label from Slack's `filetype`, else the mimetype's family.
pub(crate) fn kind_label(filetype: Option<&str>, mimetype: Option<&str>) -> &'static str {
    let known = match filetype.unwrap_or("") {
        "pdf" => "PDF",
        "png" => "PNG",
        "jpg" | "jpeg" => "JPEG",
        "gif" => "GIF",
        "webp" => "WebP",
        "heic" => "HEIC",
        "svg" => "SVG",
        "zip" => "Zip",
        "gzip" | "tgz" => "GZip",
        "doc" | "docx" => "Word Document",
        "xls" | "xlsx" => "Excel Spreadsheet",
        "ppt" | "pptx" => "PowerPoint Presentation",
        "key" => "Keynote",
        "pages" => "Pages",
        "numbers" => "Numbers",
        "mp4" => "MP4",
        "mov" => "QuickTime",
        "mp3" => "MP3",
        "csv" => "CSV",
        "json" => "JSON",
        "html" => "HTML",
        "markdown" | "md" => "Markdown",
        "text" | "txt" => "Plain text",
        _ => "",
    };
    if !known.is_empty() {
        return known;
    }
    match mimetype.and_then(|m| m.split('/').next()) {
        Some("image") => "Image",
        Some("video") => "Video",
        Some("audio") => "Audio",
        Some("text") => "Text",
        _ => "File",
    }
}
