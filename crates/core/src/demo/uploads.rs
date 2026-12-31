//! Demo file uploads, in memory: a slot per file, bytes read and paced (about 1.5 s per file
//! while live, at once in snaps and tests), and the posted message with the files. A
//! channel-less complete keeps the files until `files.share` posts them.

use super::slack::api_file;
use super::*;
use slack_api::{CompletedUpload, FilesShare, UploadSlot};
use tokio::io::AsyncRead;

/// Your `icons-270.zip` in #design: its delete is refused.
const KEPT_FILE: &str = "FDEMO270F";

/// How long one file takes in the live demo.
const LIVE_UPLOAD: Duration = Duration::from_millis(1500);
/// Progress steps over that time.
const STEPS: u32 = 15;

#[derive(Clone)]
struct Slotted {
    id: String,
    name: String,
    length: u64,
    /// The type of a snippet.
    snippet: Option<String>,
    alt: Option<String>,
}

#[derive(Default)]
pub(super) struct DemoUploads(
    Mutex<Vec<Slotted>>,
    /// The bytes of each uploaded file by `demo:upload-<file id>` key, for its preview.
    Mutex<HashMap<String, Vec<u8>>>,
    /// Files completed without a channel, waiting for `files.share`.
    Mutex<Vec<FileRecord>>,
    /// The ids of deleted files.
    Mutex<HashSet<String>>,
);

/// Width and height from a PNG header; `None` for any other bytes.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let info = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let i = info.info();
    Some((i.width, i.height))
}

/// The media key a demo upload's bytes are kept under.
pub(super) fn upload_key(file_id: &str) -> String {
    format!("demo:upload-{file_id}")
}

impl DemoUploads {
    pub(super) fn deleted(&self) -> HashSet<String> {
        self.3.lock().unwrap().clone()
    }

    /// The bytes kept for an uploaded file's media key.
    pub(super) fn bytes(&self, key: &str) -> Option<Vec<u8>> {
        self.1.lock().unwrap().get(key).cloned()
    }
}

fn demo_error() -> slack_api::Error {
    slack_api::Error::Slack {
        code: "demo_upload".into(),
    }
}

impl DemoSource {
    pub(super) fn upload_slot(
        &self,
        filename: &str,
        length: u64,
        snippet: Option<&str>,
        alt: Option<&str>,
    ) -> UploadSlot {
        let mut files = self.uploads.0.lock().unwrap();
        let file_id = format!("FDEMOUP{}", files.len() + 1);
        files.push(Slotted {
            id: file_id.clone(),
            name: filename.into(),
            length,
            snippet: snippet.map(Into::into),
            alt: alt.map(Into::into),
        });
        UploadSlot {
            upload_url: format!("demo:upload/{file_id}"),
            file_id,
        }
    }

    /// Reads every byte, then reports progress: in steps over [`LIVE_UPLOAD`] while live.
    pub(super) async fn upload_paced<R: AsyncRead + Send + 'static>(
        &self,
        slot: &UploadSlot,
        reader: R,
        length: u64,
        progress: impl Fn(u64),
    ) -> slack_api::Result<()> {
        let known = self
            .uploads
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|f| f.id == slot.file_id);
        let mut bytes = Vec::new();
        // A file: tokio reads it on another thread.
        crate::idle::counted(tokio::io::AsyncReadExt::read_to_end(
            &mut Box::pin(reader),
            &mut bytes,
        ))
        .await
        .map_err(|_| demo_error())?;
        // Snaps of a send that fails set it; only the demo gets here.
        let fails = std::env::var_os("RUSTY_SLACK_DEMO_CAMERA").is_some_and(|v| v == "send-fails");
        if fails || !known || bytes.len() as u64 != length {
            return Err(demo_error());
        }
        self.uploads
            .1
            .lock()
            .unwrap()
            .insert(upload_key(&slot.file_id), bytes);
        if self.live {
            for step in 1..=STEPS {
                tokio::time::sleep(LIVE_UPLOAD / STEPS).await;
                progress(length * u64::from(step) / u64::from(STEPS));
            }
        } else {
            progress(length);
        }
        Ok(())
    }

    /// Posts the files as one message in `channel` with `comment` as its text; without a
    /// channel keeps them for [`DemoSource::upload_share`].
    pub(super) fn upload_complete(
        &self,
        files: &[(String, String)],
        channel: Option<&str>,
        thread_ts: Option<&str>,
        comment: Option<&str>,
    ) -> slack_api::Result<CompletedUpload> {
        let records = self.file_records(files)?;
        let Some(channel) = channel else {
            self.uploads.2.lock().unwrap().extend(records.clone());
            return Ok(CompletedUpload {
                files: records.into_iter().map(api_file).collect(),
                message_ts: None,
            });
        };
        let ts = self.post_files(&records, channel, thread_ts, comment, false)?;
        Ok(CompletedUpload {
            files: records.into_iter().map(api_file).collect(),
            message_ts: Some(ts),
        })
    }

    /// Posts files completed without a channel; the message's ts.
    pub(super) fn upload_share(&self, args: &FilesShare) -> slack_api::Result<String> {
        let kept = self.uploads.2.lock().unwrap().clone();
        let records: Vec<FileRecord> = args
            .files
            .iter()
            .map(|id| {
                kept.iter()
                    .find(|r| r.id == *id)
                    .cloned()
                    .ok_or_else(demo_error)
            })
            .collect::<slack_api::Result<_>>()?;
        let comment = Some(args.comment.as_str()).filter(|c| !c.is_empty());
        let thread_ts = args.thread_ts.as_deref();
        let broadcast = args.broadcast && thread_ts.is_some();
        let ts = self.post_files(&records, &args.channel, thread_ts, comment, broadcast)?;
        self.uploads
            .2
            .lock()
            .unwrap()
            .retain(|r| !args.files.contains(&r.id));
        Ok(ts)
    }

    /// Deletes a file from every message and list, or one kept by a channel-less complete.
    pub(super) fn upload_delete(&self, file_id: &str) -> slack_api::Result<()> {
        if file_id == KEPT_FILE {
            return Err(slack_api::Error::Slack {
                code: "cant_delete_file".into(),
            });
        }
        self.uploads.2.lock().unwrap().retain(|r| r.id != file_id);
        self.uploads.3.lock().unwrap().insert(file_id.into());
        self.write(|s| s.drop_file(file_id))
    }

    fn file_records(&self, files: &[(String, String)]) -> slack_api::Result<Vec<FileRecord>> {
        let slotted = self.uploads.0.lock().unwrap().clone();
        files
            .iter()
            .map(|(id, title)| {
                let found = slotted.iter().find(|f| f.id == *id);
                let file = found.ok_or_else(demo_error)?;
                let (name, snippet) = (&file.name, &file.snippet);
                let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
                let key = upload_key(id);
                let dims = self
                    .uploads
                    .1
                    .lock()
                    .unwrap()
                    .get(&key)
                    .and_then(|b| png_size(b));
                let clip = crate::uploads::clip_mime(name);
                let (url, thumbs) = match dims {
                    Some((w, h)) => (
                        Some(key.clone()),
                        vec![ThumbRecord {
                            size: w.max(h),
                            url: key,
                            w: Some(w),
                            h: Some(h),
                        }],
                    ),
                    // A recording plays from its own bytes.
                    None => (clip.map(|_| key), Vec::new()),
                };
                let typed = snippet.as_ref().and_then(|_| {
                    let bytes = self
                        .uploads
                        .1
                        .lock()
                        .unwrap()
                        .get(&upload_key(id))
                        .cloned()?;
                    Some(String::from_utf8_lossy(&bytes).into_owned())
                });
                Ok(FileRecord {
                    access: None,
                    mode: typed.as_ref().map(|_| "snippet".into()),
                    preview: typed.as_deref().map(crate::text_files::cut_preview),
                    lines: typed.as_deref().map(|t| t.lines().count() as u32),
                    preview_is_truncated: false,
                    is_external: false,
                    id: id.clone(),
                    user: Some(self.p.self_id().into()),
                    name: Some(name.clone()),
                    title: Some(title.clone()),
                    alt: file.alt.clone(),
                    mimetype: Some(
                        crate::uploads::image_mime(name)
                            .or(clip)
                            .or(snippet.as_ref().map(|_| "text/plain"))
                            .unwrap_or("application/octet-stream")
                            .into(),
                    ),
                    filetype: snippet.clone().or(ext),
                    size: Some(file.length),
                    url_private: url.clone(),
                    url_private_download: url,
                    thumbs,
                    original_w: dims.map(|d| d.0),
                    original_h: dims.map(|d| d.1),
                    permalink: None,
                    edit_link: typed
                        .as_ref()
                        .map(|_| format!("https://demo.slack.com/files/UDEMO1/{id}/edit")),
                    clip: Default::default(),
                })
            })
            .collect()
    }

    fn post_files(
        &self,
        records: &[FileRecord],
        channel: &str,
        thread_ts: Option<&str>,
        comment: Option<&str>,
        broadcast: bool,
    ) -> slack_api::Result<String> {
        let rec = MessageRecord {
            root: None,
            channel: channel.into(),
            ts: self.next_ts(),
            user: Some(self.p.self_id().into()),
            text: comment.unwrap_or_default().into(),
            edited: false,
            reply_count: 0,
            subtype: broadcast.then(|| BROADCAST.into()),
            author_name: None,
            bot_id: None,
            app_id: None,
            bot: None,
            thread_ts: thread_ts.map(Into::into),
            latest_reply: None,
            reply_users: Vec::new(),
            reactions: Vec::new(),
            files: records.to_vec(),
            files_deleted: false,
            attachments: Vec::new(),
            blocks: Vec::new(),
            pinned_to: Vec::new(),
            rich_text: Vec::new(),
        };
        self.write(|s| s.put_messages(channel, std::slice::from_ref(&rec)))?;
        if let Some(root) = thread_ts {
            self.add_reply(channel, root, &rec.ts, rec.user.as_deref())?;
        }
        Ok(rec.ts)
    }
}
