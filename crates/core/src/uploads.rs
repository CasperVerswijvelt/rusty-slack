//! Files waiting in a composer (D1 to D4): per composer key, uploaded at attach time, sent with
//! the next Send as one message. The state and its view rows; the tasks are `sync/uploads.rs`.

use crate::compose::Outgoing;
use crate::files::{FileClass, file_class};
use crate::gifs::GifTile;
use crate::media::MediaKey;
use crate::richtext::{Doc, DocBlock};
use crate::seq_list::SeqList;
use crate::view::{kind_label, size_label};
use slack_store::FileRecord;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::AbortHandle;

/// Most files in one message (D4).
pub const MAX_FILES: usize = 10;
/// Largest file Slack takes (D4).
pub const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;
/// Largest local image served as its own preview: the media cap.
pub(crate) const PREVIEW_MAX: u64 = crate::media::MEDIA_MAX as u64;
/// The composer key of the New message pane, which has no conversation yet.
pub const NEW_MESSAGE_KEY: &str = "new-message";
/// Media keys of local previews: `local:<local id>`, served from memory or the file.
const LOCAL: &str = "local:";
/// Image types the app decodes, by extension.
const PREVIEWABLE: [(&str, &str); 5] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
];

/// One file of a composer's strip, ready to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingFileRow {
    /// [`crate::Command::RemovePending`] and [`crate::Command::RetryPending`] name it by this.
    pub local_id: u64,
    /// The file's own name.
    pub name: String,
    /// The name it is sent under: `name` until edited.
    pub title: String,
    /// The description a picture was given.
    pub alt: Option<String>,
    /// "1.2 MB".
    pub size_label: String,
    /// "PDF", "PNG", "File".
    pub kind_label: String,
    /// Which icon colour the file card takes.
    pub class: FileClass,
    /// An image under the media cap: its bytes load through [`crate::Command::LoadMedia`],
    /// from the file or the pasted bytes, never the network.
    pub preview: Option<MediaKey>,
    /// 0 to 1 while waiting or uploading; `None` once uploaded or failed, and for a file an
    /// earlier run left whose upload waits for its message box to open.
    pub progress: Option<f32>,
    /// Why the upload failed, in plain words; Retry or remove it.
    pub failed: Option<String>,
    /// The message is being posted with the files: Remove does nothing now.
    pub completing: bool,
    /// [`crate::FilesCommand::EditPending`] works now.
    pub can_edit: bool,
    /// It takes a description: a picture.
    pub can_describe: bool,
    /// [`crate::FilesCommand::MovePending`] works now: there are others to move it between.
    pub can_move: bool,
}

/// A GIF from the picker, waiting in a composer. Nothing uploads: Slack takes its URL.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingGif {
    /// [`crate::Command::RemovePending`] names it by this.
    pub local_id: u64,
    pub tile: GifTile,
}

/// Why a file or a GIF is refused next to the other: the upload call takes text only, so one
/// message cannot carry both.
pub(crate) const MIXED: &str = "Send GIFs and files in separate messages";

/// A composer's pending files and GIFs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PendingStrip {
    pub files: Vec<PendingFileRow>,
    /// GIFs from the picker; never next to files ([`MIXED`]).
    pub gifs: Vec<PendingGif>,
    /// A Send waits for the uploads or the post: the strip shows "Sending".
    pub sending: bool,
    /// Send may go with these files or GIFs: some exist, no file failed, no send runs. Uploads
    /// still running are fine; Send waits for them.
    pub can_send_files: bool,
}

impl PendingStrip {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.gifs.is_empty()
    }
}

/// Whether the New message pane may send: someone to send to, and files that may go or, with
/// none, some text.
pub fn new_message_can_send(
    has_people: bool,
    has_text: bool,
    strip: Option<&PendingStrip>,
) -> bool {
    has_people
        && match strip.filter(|s| !s.files.is_empty()) {
            Some(s) => s.can_send_files,
            None => has_text,
        }
}

/// How the New message pane's last Send ended, once per `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMessageOutcome {
    pub seq: u64,
    /// The conversation it went to; `None` when nothing was sent: the pane keeps it all.
    pub opened: Option<String>,
    /// The conversation can't take the files now: the pane holds them until the user's Esc.
    pub refused: bool,
}

/// A send with files or a slash command failed after the composer was cleared: its text goes
/// back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerRestore {
    /// The composer ([`crate::composer_key`]).
    pub key: String,
    /// As typed; for a document its draft text ([`Doc::to_draft`]).
    pub text: String,
    /// The document of a [`crate::Command::SendDoc`]; `None` for typed text.
    pub doc: Option<Doc>,
    /// Larger than every earlier restore's: a new value is a new restore.
    pub seq: u64,
}

/// What a composer holds after a restore of `restored`: the restored text into an empty
/// composer (or one that already holds exactly it), else what is there with the restored text
/// after a blank line, so nothing typed since is lost.
pub fn merge_restore(current: &str, restored: &str) -> String {
    if current.trim().is_empty() || current == restored {
        restored.to_string()
    } else if restored.trim().is_empty() {
        current.to_string()
    } else {
        format!("{current}\n\n{restored}")
    }
}

/// [`merge_restore`] for documents: the restored document into an empty composer (or one
/// that already holds exactly it), else what is there, a blank line, then the restored one.
pub fn merge_restore_doc(current: &Doc, restored: &Doc) -> Doc {
    if current.is_empty() || current == restored {
        restored.clone()
    } else if restored.is_empty() {
        current.clone()
    } else {
        let mut blocks = current.blocks.clone();
        blocks.push(DocBlock::Paragraph(Vec::new()));
        blocks.extend(restored.blocks.iter().cloned());
        Doc { blocks }
    }
}

/// Where a pending file's bytes are: the chosen file (never copied) or pasted bytes.
#[derive(Clone)]
pub(crate) enum Source {
    Path(PathBuf),
    Bytes(Arc<[u8]>),
}

pub(crate) enum UploadState {
    /// An earlier run left it: it goes up once its box is open (`sync/kept_files.rs`). `checked`:
    /// it is still the file that was chosen.
    Held {
        checked: bool,
    },
    Queued,
    Uploading {
        sent: u64,
    },
    Uploaded {
        file_id: String,
    },
    Failed(String),
}

pub(crate) struct PendingFile {
    pub local_id: u64,
    /// The file's own name, which it uploads under and which tells its type.
    pub name: String,
    /// What the user calls it, on Slack too.
    pub title: String,
    /// The description it is (or was) uploaded with.
    pub alt: Option<String>,
    pub size: u64,
    pub mime: Option<String>,
    pub source: Source,
    pub state: UploadState,
    /// When the file was last changed, as it was attached ([`crate::unsent::files::modified`]).
    pub modified: Option<i64>,
    /// When it was attached, in milliseconds, for the Drafts list.
    pub added_at: i64,
    /// The running upload; aborting it drops the request.
    pub task: Option<AbortHandle>,
    /// Bumped at each start: an answer from an earlier attempt is dropped.
    pub attempt: u64,
    /// Completed without a channel, as Slack returned it: a retry only shares it.
    pub completed: Option<slack_api::File>,
    /// Slack answered the last `files.share` with a refusal.
    pub share_refused: bool,
    /// A `files.share` answer was lost, so a message may hold the file. Never reset: a later
    /// refusal (such as already shared) proves nothing about that attempt.
    pub maybe_shared: bool,
    /// The `client_msg_id` of the last `files.share` with this file, reused by a retry so
    /// Slack drops a duplicate of a post whose reply was lost.
    pub share_msg_id: Option<String>,
    /// Its private file was deleted on Slack ([`PendingFile::orphan_id`]).
    pub deleted: bool,
}

impl PendingFile {
    pub(crate) fn new(
        local_id: u64,
        name: String,
        size: u64,
        mime: Option<String>,
        source: Source,
    ) -> Self {
        PendingFile {
            local_id,
            title: name.clone(),
            name,
            alt: None,
            size,
            mime,
            source,
            state: UploadState::Queued,
            modified: None,
            added_at: chrono::Utc::now().timestamp_millis(),
            task: None,
            attempt: 0,
            completed: None,
            share_refused: false,
            maybe_shared: false,
            share_msg_id: None,
            deleted: false,
        }
    }

    /// Slack takes a description for it.
    pub(crate) fn describable(&self) -> bool {
        let mime = self.mime.as_deref();
        mime.is_some_and(|m| m.starts_with("image/"))
    }

    /// Whether its name and description may change; `fixed` is [`Uploads::fixed`]. A completed
    /// file has both on Slack.
    pub(crate) fn can_edit(&self, fixed: bool) -> bool {
        !fixed && self.completed.is_none()
    }

    /// Why its upload failed.
    pub(crate) fn failure(&self) -> Option<&str> {
        match &self.state {
            UploadState::Failed(why) => Some(why),
            _ => None,
        }
    }

    /// The id of the private file to delete when this file goes: completed without a channel,
    /// its share refused for sure (never when a share may have posted it), not deleted yet.
    pub(crate) fn orphan_id(&self) -> Option<String> {
        let done = self.completed.as_ref()?;
        (self.share_refused && !self.maybe_shared && !self.deleted).then(|| done.id.clone())
    }
}

/// A Send waiting for its files.
pub(crate) struct SendJob {
    pub channel: String,
    pub thread_ts: Option<String>,
    /// "Also send to the channel" of a thread reply.
    pub broadcast: bool,
    /// Text as typed, or a document.
    pub out: Outgoing,
    /// The composer's draft generation at Send; `None` when the text was not typed there, so
    /// its draft stays.
    pub draft: Option<u64>,
    /// The row of its text in the outbox ([`crate::outbox::keep_files`]).
    pub stored: Option<i64>,
    /// The outbox could not take it: tried again.
    pub unkept: bool,
    /// The complete call runs: the files are fixed.
    pub completing: bool,
    /// The pending files it posts, once `completing`.
    pub posting: Vec<u64>,
    /// The recording sent with them ([`Uploads::recordings`]).
    pub recording: Option<String>,
}

/// A recording from its first Send until it is sent or discarded, so a retry knows what the
/// attempts before it left on Slack. It never shows in the strip.
pub(crate) struct KeptRecording {
    /// Its composer.
    pub key: String,
    pub file: PendingFile,
    pub doubt: Option<Doubt>,
}

/// Slack's answer to a send was lost, so a message may hold its files.
#[derive(Clone)]
pub(crate) struct Doubt {
    /// Ids of the files in each such attempt; of a recording's send only the recording's.
    pub files: Vec<String>,
    /// No such message is older than this ts.
    pub since: String,
    /// The text of the last such attempt.
    pub out: Outgoing,
    /// No look reached back to `since`, and the user was told to check: the next retry posts.
    pub told: bool,
    /// The sidecar was marked before the first such attempt: an earlier run's send.
    pub marked_before: bool,
}

/// How a [`crate::Command::SendRecording`] ended.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordingOutcome {
    /// Larger than every earlier outcome's.
    pub seq: u64,
    /// The recording.
    pub id: String,
    /// Its composer ([`crate::composer_key`]).
    pub key: String,
    /// `Ok` once the message with the recording is on Slack; else why not, in plain words:
    /// no path, no file name.
    pub result: Result<(), String>,
    /// The text that was not sent: it goes back into the composer ([`merge_restore_doc`]).
    /// With an `Ok` it was typed after an earlier attempt that turned out to be sent.
    pub text: Option<Doc>,
}

#[derive(Default)]
pub(crate) struct Composer {
    pub files: Vec<PendingFile>,
    pub gifs: Vec<PendingGif>,
    /// When the last of `gifs` was added, in milliseconds.
    pub gifs_at: i64,
    pub send: Option<SendJob>,
    /// The answer to a send of some of `files` was lost: the next one looks for it first.
    pub doubt: Option<Doubt>,
}

impl Composer {
    pub fn failed(&self) -> Option<&PendingFile> {
        self.files
            .iter()
            .find(|f| matches!(f.state, UploadState::Failed(_)))
    }

    /// How many files its next message holds, a recording being sent included.
    pub fn sending_files(&self) -> usize {
        let recording = self.send.as_ref().is_some_and(|j| j.recording.is_some());
        self.files.len() + usize::from(recording)
    }

    /// The files as rows; `fixed` is [`Uploads::fixed`].
    fn strip(&self, fixed: bool) -> PendingStrip {
        let completing = self.send.as_ref().is_some_and(|j| j.completing);
        let row = |f| PendingFileRow {
            completing,
            can_move: !fixed && self.files.len() > 1,
            ..row(f, fixed)
        };
        PendingStrip {
            files: self.files.iter().map(row).collect(),
            gifs: self.gifs.clone(),
            sending: self.send.is_some(),
            can_send_files: !(self.files.is_empty() && self.gifs.is_empty())
                && self.failed().is_none()
                && self.send.is_none(),
        }
    }
}

/// Every composer's pending files and GIFs, in the model.
#[derive(Default)]
pub(crate) struct Uploads {
    pub composers: HashMap<String, Composer>,
    /// By recording id.
    pub recordings: HashMap<String, KeptRecording>,
    /// What an earlier run left and cannot come back, by composer key and name, until it is said.
    pub lost: Vec<(String, String)>,
    next_id: u64,
    /// This workspace's message boxes have not been on screen since the start
    /// ([`crate::on_view::Prefs`]).
    pub no_window: bool,
    /// The New message pane came on screen this run.
    pub pane_shown: bool,
    /// The New message pane's Send waits for its conversation to open.
    pub opening: bool,
    pub outcome: Option<NewMessageOutcome>,
    pub restores: SeqList<ComposerRestore>,
    view: Arc<HashMap<String, PendingStrip>>,
}

impl Uploads {
    pub fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// The composer that holds pending file `local_id` now: the New message pane's files move.
    pub fn key_of(&self, local_id: u64) -> Option<String> {
        self.composers
            .iter()
            .find(|(_, c)| c.files.iter().any(|f| f.local_id == local_id))
            .map(|(k, _)| k.clone())
            .or_else(|| {
                let mut kept = self.recordings.values();
                kept.find(|r| r.file.local_id == local_id)
                    .map(|r| r.key.clone())
            })
    }

    /// The composer whose strip shows file `local_id`.
    pub fn strip_of(&self, local_id: u64) -> Option<String> {
        self.key_of(local_id)
            .filter(|_| !self.is_recording(local_id))
    }

    /// The files of composer `key` are as they will be sent: their message is being posted, or
    /// its conversation opens.
    pub fn fixed(&self, key: &str) -> bool {
        let send = self.composers.get(key).and_then(|c| c.send.as_ref());
        (self.opening && key == NEW_MESSAGE_KEY) || send.is_some_and(|j| j.completing)
    }

    /// Pending file or recording `local_id`, whichever composer holds it.
    pub fn any_mut(&mut self, local_id: u64) -> Option<&mut PendingFile> {
        let recordings = self.recordings.values_mut().map(|r| &mut r.file);
        self.composers
            .values_mut()
            .flat_map(|c| &mut c.files)
            .chain(recordings)
            .find(|f| f.local_id == local_id)
    }

    pub fn is_recording(&self, local_id: u64) -> bool {
        self.recordings
            .values()
            .any(|r| r.file.local_id == local_id)
    }

    /// A send with recording `id` runs.
    pub fn sends_recording(&self, id: &str) -> bool {
        self.composers
            .values()
            .filter_map(|c| c.send.as_ref())
            .any(|j| j.recording.as_deref() == Some(id))
    }

    /// Ends the New message pane's Send: `opened` is where it went.
    pub fn end_opening(&mut self, opened: Option<String>, refused: bool) {
        self.opening = false;
        let seq = self.outcome.as_ref().map_or(0, |o| o.seq) + 1;
        self.outcome = Some(NewMessageOutcome {
            seq,
            opened,
            refused,
        });
    }

    pub fn file_mut(&mut self, key: &str, local_id: u64) -> Option<&mut PendingFile> {
        self.composers
            .get_mut(key)?
            .files
            .iter_mut()
            .find(|f| f.local_id == local_id)
    }

    /// Attaches a GIF to composer `key`.
    pub fn add_gif(&mut self, key: &str, tile: GifTile) {
        let local_id = self.next_id();
        let c = self.composers.entry(key.to_string()).or_default();
        c.gifs.push(PendingGif { local_id, tile });
        c.gifs_at = chrono::Utc::now().timestamp_millis();
    }

    /// Hands what was sent back to composer `key`.
    pub fn restore(&mut self, key: &str, out: Outgoing) {
        self.restores.push(|seq| ComposerRestore {
            key: key.to_string(),
            text: out.typed(),
            doc: out.doc().cloned(),
            seq,
        });
    }

    /// Drops composer `key` once it holds nothing.
    pub fn tidy(&mut self, key: &str) {
        if self
            .composers
            .get(key)
            .is_some_and(|c| c.files.is_empty() && c.gifs.is_empty() && c.send.is_none())
        {
            self.composers.remove(key);
        }
    }

    /// The strips by composer key: the same `Arc` while they did not change.
    pub fn view(&mut self) -> Arc<HashMap<String, PendingStrip>> {
        let now: HashMap<String, PendingStrip> = self
            .composers
            .iter()
            .map(|(k, c)| {
                let mut strip = c.strip(self.fixed(k));
                if self.opening && k == NEW_MESSAGE_KEY {
                    strip.sending = true;
                    strip.can_send_files = false;
                }
                (k.clone(), strip)
            })
            .collect();
        if *self.view != now {
            self.view = Arc::new(now);
        }
        self.view.clone()
    }

    /// The bytes behind local preview `key`, when it is one of a pending file.
    pub fn local_source(&self, key: &MediaKey) -> Option<Source> {
        let id: u64 = key.0.strip_prefix(LOCAL)?.parse().ok()?;
        self.composers
            .values()
            .flat_map(|c| &c.files)
            .find(|f| f.local_id == id)
            .map(|f| f.source.clone())
    }
}

/// Whether `key` names a local preview (never fetched from the network).
pub(crate) fn is_local(key: &MediaKey) -> bool {
    key.0.starts_with(LOCAL)
}

/// The lowercase extension of `name`.
fn extension(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// The image type of a file by its extension, when the app can draw it.
pub(crate) fn image_mime(name: &str) -> Option<&'static str> {
    let ext = extension(name)?;
    PREVIEWABLE.iter().find(|(e, _)| *e == ext).map(|(_, m)| *m)
}

/// A pasted file's name (D4): "Pasted image 2026-12-20 at 14.03.22.png" in the local zone.
pub(crate) fn pasted_name(mime: &str, now: chrono::DateTime<chrono_tz::Tz>) -> String {
    let ext = match mime {
        "image/jpeg" => "jpg",
        m => m
            .strip_prefix("image/")
            .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or("png"),
    };
    format!("Pasted image {}.{ext}", now.format("%Y-%m-%d at %H.%M.%S"))
}

/// The type of a recorded file by its extension.
pub(crate) fn clip_mime(name: &str) -> Option<&'static str> {
    match extension(name)?.as_str() {
        "m4a" => Some("audio/mp4"),
        "wav" => Some("audio/wav"),
        "mov" => Some("video/quicktime"),
        _ => None,
    }
}

/// The name a recording is sent under: "Audio clip 2026-12-20 at 14.03.22.m4a", when it was
/// made in the local zone. Of its own `file` name only the extension is used.
pub(crate) fn clip_name(file: &str, made: chrono::DateTime<chrono_tz::Tz>) -> String {
    let ext = extension(file).filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()));
    let ext = ext.unwrap_or_else(|| "m4a".into());
    let kind = if ext == "mov" { "Video" } else { "Audio" };
    format!("{kind} clip {}.{ext}", made.format("%Y-%m-%d at %H.%M.%S"))
}

/// A file Slack has not finished: size 0 and no type (the message came before processing).
pub(crate) fn is_stub(f: &FileRecord) -> bool {
    f.size.unwrap_or(0) == 0 && f.mimetype.as_deref().unwrap_or("").is_empty()
}

fn row(f: &PendingFile, fixed: bool) -> PendingFileRow {
    let ext = extension(&f.name);
    let previewable = f
        .mime
        .as_deref()
        .is_some_and(|m| PREVIEWABLE.iter().any(|(_, p)| *p == m));
    let (progress, failed) = match &f.state {
        UploadState::Queued => (Some(0.0), None),
        UploadState::Uploading { sent } => (Some(*sent as f32 / f.size.max(1) as f32), None),
        UploadState::Held { .. } | UploadState::Uploaded { .. } => (None, None),
        UploadState::Failed(why) => (None, Some(why.clone())),
    };
    PendingFileRow {
        local_id: f.local_id,
        name: f.name.clone(),
        title: f.title.clone(),
        alt: f.alt.clone(),
        size_label: size_label(f.size),
        kind_label: kind_label(ext.as_deref(), f.mime.as_deref()).into(),
        class: file_class(ext.as_deref(), f.mime.as_deref()),
        preview: (previewable && f.size <= PREVIEW_MAX)
            .then(|| MediaKey(format!("{LOCAL}{}", f.local_id))),
        progress,
        failed,
        can_edit: f.can_edit(fixed),
        can_describe: f.describable(),
        completing: false,
        can_move: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn restore_into_empty_composer() {
        assert_eq!(merge_restore("", "report"), "report");
        assert_eq!(merge_restore("  ", "report"), "report");
        assert_eq!(merge_restore("report", "report"), "report");
    }

    #[test]
    fn restore_keeps_text_typed_since_send() {
        assert_eq!(merge_restore("next", "report"), "next\n\nreport");
        assert_eq!(merge_restore("next", ""), "next");
    }

    #[test]
    fn class_by_extension_then_mime() {
        let c = |n: &str, m: Option<&str>| file_class(extension(n).as_deref(), m);
        assert_eq!(c("a.pdf", None), FileClass::Pdf);
        assert_eq!(c("a.docx", None), FileClass::Document);
        assert_eq!(c("a.xlsx", None), FileClass::Spreadsheet);
        assert_eq!(c("a.zip", None), FileClass::Archive);
        assert_eq!(c("a", Some("image/png")), FileClass::Image);
        assert_eq!(c("a.bin", None), FileClass::Other);
    }

    #[test]
    fn pasted_names_use_the_local_time_and_type() {
        let now = chrono_tz::Europe::Brussels
            .with_ymd_and_hms(2026, 12, 20, 14, 3, 22)
            .unwrap();
        assert_eq!(
            pasted_name("image/png", now),
            "Pasted image 2026-12-20 at 14.03.22.png"
        );
        assert_eq!(
            pasted_name("image/jpeg", now),
            "Pasted image 2026-12-20 at 14.03.22.jpg"
        );
        assert_eq!(
            pasted_name("text/plain", now),
            "Pasted image 2026-12-20 at 14.03.22.png"
        );
    }

    #[test]
    fn a_recording_is_sent_under_a_plain_name_with_its_type() {
        let made = chrono_tz::Europe::Brussels
            .with_ymd_and_hms(2026, 12, 20, 14, 3, 22)
            .unwrap();
        for (file, name, mime) in [
            (
                "1-2-3.m4a",
                "Audio clip 2026-12-20 at 14.03.22.m4a",
                "audio/mp4",
            ),
            (
                "1-2-3.wav",
                "Audio clip 2026-12-20 at 14.03.22.wav",
                "audio/wav",
            ),
            (
                "1-2-3.mov",
                "Video clip 2026-12-20 at 14.03.22.mov",
                "video/quicktime",
            ),
        ] {
            assert_eq!(clip_name(file, made), name);
            assert_eq!(clip_mime(name), Some(mime));
        }
    }

    #[test]
    fn images_preview_by_extension() {
        assert_eq!(image_mime("Photo.JPG"), Some("image/jpeg"));
        assert_eq!(image_mime("notes.txt"), None);
        assert_eq!(image_mime(".png"), None);
    }
}
