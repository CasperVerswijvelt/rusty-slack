//! File upload: the slot from `files.getUploadURLExternal`, the answer of
//! `files.completeUploadExternal` and the arguments of `files.share`.

use serde_json::Value;

use super::File;
use super::value::{items_at, list_at, list_of, need_str, ts_at};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(UploadSlot);

/// Where to POST one file's bytes, and the id to complete it with.
#[derive(Clone, PartialEq, Eq)]
pub struct UploadSlot {
    /// Signed `https://files.slack.com/upload/v1/...` URL. Its query is a credential:
    /// never logged, never in an error.
    pub upload_url: String,
    pub file_id: String,
}

impl Read for UploadSlot {
    const NEEDS: &'static str = "upload URL or file id";

    fn read(v: &Value) -> Option<Self> {
        Some(Self {
            upload_url: need_str(v, "upload_url")?,
            file_id: need_str(v, "file_id")?,
        })
    }
}

impl std::fmt::Debug for UploadSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadSlot")
            .field("file_id", &self.file_id)
            .finish_non_exhaustive()
    }
}

/// `files.completeUploadExternal`: the shared files and, when Slack says, the message's ts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CompletedUpload {
    /// The files that parsed; a malformed one is left out.
    pub files: Vec<File>,
    /// `ts` of the message carrying the files, from `shares.{public,private}.<channel>[0]`
    /// of the first file that has it.
    pub message_ts: Option<String>,
}

impl CompletedUpload {
    /// `message_ts` stays `None` without a `channel` (the files are not shared yet).
    pub(crate) fn from_json(body: &Value, channel: Option<&str>) -> Self {
        let shared = |c| list_at(body, "files").iter().find_map(|f| share_ts(f, c));
        Self {
            message_ts: channel.and_then(shared),
            files: items_at(body, "files", File::read),
        }
    }
}

fn share_ts(file: &Value, channel: &str) -> Option<String> {
    let shares = file.get("shares")?;
    ["public", "private"]
        .iter()
        .find_map(|kind| ts_at(list_of(shares.get(kind)?.get(channel)?)?.first()?, "ts"))
}

/// `files.share` (web-only): posts completed, unshared files as one message.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilesShare {
    /// File ids, in order.
    pub files: Vec<String>,
    pub channel: String,
    /// The parent, for a reply.
    pub thread_ts: Option<String>,
    /// A reply also sent to the channel.
    pub broadcast: bool,
    /// The message text (mrkdwn); empty for none.
    pub comment: String,
    pub client_msg_id: String,
}
