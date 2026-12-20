//! File upload: the slot from `files.getUploadURLExternal`, the answer of
//! `files.completeUploadExternal` and the arguments of `files.share`.

use serde::Deserialize;
use serde_json::Value;

use super::File;

/// Where to POST one file's bytes, and the id to complete it with.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct UploadSlot {
    /// Signed `https://files.slack.com/upload/v1/...` URL. Its query is a credential:
    /// never logged, never in an error.
    pub upload_url: String,
    pub file_id: String,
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
        let raw = body
            .get("files")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let message_ts = channel.and_then(|c| raw.iter().find_map(|f| share_ts(f, c)));
        let files = raw
            .iter()
            .filter_map(|f| File::deserialize(f).ok())
            .collect();
        Self { files, message_ts }
    }
}

fn share_ts(file: &Value, channel: &str) -> Option<String> {
    let shares = file.get("shares")?;
    ["public", "private"].iter().find_map(|kind| {
        shares
            .get(kind)?
            .get(channel)?
            .get(0)?
            .get("ts")?
            .as_str()
            .map(str::to_owned)
    })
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
