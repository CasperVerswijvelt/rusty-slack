//! Demo file uploads, in memory: a slot per file, bytes read and paced (about 1.5 s per file
//! while live, at once in snaps and tests), and the posted message with the files.

use super::slack::api_file;
use super::*;
use slack_api::{CompletedUpload, UploadSlot};
use tokio::io::AsyncRead;

/// How long one file takes in the live demo.
const LIVE_UPLOAD: Duration = Duration::from_millis(1500);
/// Progress steps over that time.
const STEPS: u32 = 15;

/// Slotted files by id: (name, length).
#[derive(Default)]
pub(super) struct DemoUploads(Mutex<Vec<(String, String, u64)>>);

fn demo_error() -> slack_api::Error {
    slack_api::Error::Slack {
        code: "demo_upload".into(),
    }
}

impl DemoSource {
    pub(super) fn upload_slot(&self, filename: &str, length: u64) -> UploadSlot {
        let mut files = self.uploads.0.lock().unwrap();
        let file_id = format!("FDEMOUP{}", files.len() + 1);
        files.push((file_id.clone(), filename.into(), length));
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
            .any(|f| f.0 == slot.file_id);
        let read = tokio::io::copy(&mut Box::pin(reader), &mut tokio::io::sink())
            .await
            .map_err(|_| demo_error())?;
        if !known || read != length {
            return Err(demo_error());
        }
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

    /// Posts the files as one message with `comment` as its text.
    pub(super) fn upload_complete(
        &self,
        files: &[(String, String)],
        channel: &str,
        thread_ts: Option<&str>,
        comment: Option<&str>,
    ) -> slack_api::Result<CompletedUpload> {
        let slotted = self.uploads.0.lock().unwrap().clone();
        let records: Vec<FileRecord> = files
            .iter()
            .map(|(id, title)| {
                let (_, name, size) = slotted.iter().find(|f| f.0 == *id).ok_or_else(demo_error)?;
                let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
                Ok(FileRecord {
                    id: id.clone(),
                    name: Some(name.clone()),
                    title: Some(title.clone()),
                    mimetype: Some(
                        crate::uploads::image_mime(name)
                            .unwrap_or("application/octet-stream")
                            .into(),
                    ),
                    filetype: ext,
                    size: Some(*size),
                    ..FileRecord::default()
                })
            })
            .collect::<slack_api::Result<_>>()?;
        let rec = MessageRecord {
            channel: channel.into(),
            ts: self.next_ts(),
            user: Some(self.p.self_id().into()),
            text: comment.unwrap_or_default().into(),
            edited: false,
            reply_count: 0,
            subtype: None,
            author_name: None,
            thread_ts: thread_ts.map(Into::into),
            latest_reply: None,
            reactions: Vec::new(),
            files: records.clone(),
            attachments: Vec::new(),
            blocks: Vec::new(),
            pinned_to: Vec::new(),
        };
        self.write(|s| s.put_messages(channel, std::slice::from_ref(&rec)))?;
        if let Some(root) = thread_ts {
            self.add_reply(channel, root, &rec.ts)?;
        }
        Ok(CompletedUpload {
            files: records.into_iter().map(api_file).collect(),
            message_ts: Some(rec.ts),
        })
    }
}
