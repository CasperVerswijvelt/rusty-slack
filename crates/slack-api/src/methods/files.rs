//! File upload with the documented pair: `files.getUploadURLExternal`, a raw POST of the
//! bytes to the returned URL, then one `files.completeUploadExternal` per message. A thread
//! reply also sent to the channel completes without a channel, then posts with the web-only
//! `files.share`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::time::Instant;
use url::Url;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::limits::retry_after;
use crate::types::{CompletedUpload, FilesShare, UploadSlot, ts_at};

/// Bytes read from the source per body chunk.
const CHUNK: usize = 64 * 1024;
/// An upload that takes no new chunk (or, once sent, gets no answer) for this long fails.
const STALL: Duration = Duration::from_secs(60);

impl Client {
    /// `files.getUploadURLExternal`: where to POST a file of `length` bytes. `alt_txt`
    /// describes a picture; Slack refuses more than 1000 characters with `alt_txt_too_large`.
    pub async fn get_upload_url(
        &self,
        filename: &str,
        length: u64,
        alt_txt: Option<&str>,
    ) -> Result<UploadSlot> {
        let length = length.to_string();
        let mut params = vec![("filename", filename), ("length", length.as_str())];
        if let Some(alt) = alt_txt {
            params.push(("alt_txt", alt));
        }
        self.call("files.getUploadURLExternal", &params).await
    }

    /// As [`Client::get_upload_url`] for a snippet of type `snippet_type` (`python`). Slack
    /// refuses a type it does not take with `unknown_snippet_type` and more than 1 MB with
    /// `snippet_too_large` ([`Error::code`]). Without a type it is a plain file.
    pub async fn get_snippet_upload_url(
        &self,
        filename: &str,
        length: u64,
        snippet_type: Option<&str>,
    ) -> Result<UploadSlot> {
        let length = length.to_string();
        let mut params = vec![("filename", filename), ("length", length.as_str())];
        if let Some(kind) = snippet_type {
            params.push(("snippet_type", kind));
        }
        self.call("files.getUploadURLExternal", &params).await
    }

    /// POSTs `length` bytes from `reader` raw (`application/octet-stream`) to the slot's URL,
    /// as returned. The URL must be https on `files.slack.com` (loopback http only for a
    /// loopback API base), else [`Error::Unsupported`]. Sends no token and no cookie: the URL
    /// is signed. `progress` gets the bytes taken by the connection so far, increasing, the
    /// last call being `length` on success. Any status but 200 fails, a rate limit too: the
    /// reader is used up, so the bytes go once. Errors never carry the URL.
    pub async fn upload_bytes<R>(
        &self,
        slot: &UploadSlot,
        reader: R,
        length: u64,
        progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> Result<()>
    where
        R: AsyncRead + Send + 'static,
    {
        let (http, loopback) = self.upload_http();
        let url = Url::parse(&slot.upload_url).map_err(|_| Error::Unsupported)?;
        if !upload_url_allowed(&url, loopback) {
            return Err(Error::Unsupported);
        }
        let tracker = Arc::new(Tracker::new(progress));
        let body = reqwest::Body::wrap_stream(body_stream(reader, length, tracker.clone()));
        let send = http
            .post(url)
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_LENGTH, length)
            .body(body)
            .send();
        let send = async {
            let response = tokio::select! {
                r = send => r.map_err(|e| Error::from(e.without_url()))?,
                () = tracker.stalled() => return Err(Error::Stalled),
            };
            if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let retry_after = retry_after(response.headers());
                return Err(Error::RateLimited { retry_after });
            }
            Ok(response)
        };
        let cap = self.max_retry_wait;
        let response = self.limits.once("upload", cap, send).await?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(Error::Status(response.status().as_u16()));
        }
        tracker.report(length);
        Ok(())
    }

    /// `files.completeUploadExternal` for every uploaded `(id, title)` at once, so they post
    /// as one message in `channel` (a reply when `thread_ts`), `initial_comment` its text.
    /// Without `channel` the files stay private, for [`Client::files_share`].
    pub async fn complete_upload(
        &self,
        files: &[(String, String)],
        channel: Option<&str>,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> Result<CompletedUpload> {
        let files_json = serde_json::Value::Array(
            files
                .iter()
                .map(|(id, title)| serde_json::json!({ "id": id, "title": title }))
                .collect(),
        )
        .to_string();
        let mut params = vec![("files", files_json.as_str())];
        if let Some(channel) = channel {
            params.push(("channel_id", channel));
        }
        if let Some(thread_ts) = thread_ts {
            params.push(("thread_ts", thread_ts));
        }
        if let Some(text) = initial_comment {
            params.push(("initial_comment", text));
        }
        let read = |v: &serde_json::Value| CompletedUpload::from_json(v, channel);
        self.call_with("files.completeUploadExternal", &params, read)
            .await
    }

    /// `files.share` (web-only, unprobed): posts completed files as one message, a reply
    /// when `thread_ts`, also in the channel when `broadcast`. The message's ts from
    /// `file_msg_ts` (or `ts`); empty when Slack sends neither.
    pub async fn files_share(&self, args: FilesShare) -> Result<String> {
        let files = args.files.join(",");
        let broadcast = if args.broadcast { "true" } else { "false" };
        let mut params = vec![
            ("files", files.as_str()),
            ("channel", args.channel.as_str()),
            ("broadcast", broadcast),
            ("blocks", "[]"),
            ("comment", args.comment.as_str()),
            ("client_msg_id", args.client_msg_id.as_str()),
            ("resharing_aware", "true"),
            ("skip_dlp_user_warning", "false"),
            ("from_share_modal", "false"),
        ];
        if let Some(thread_ts) = args.thread_ts.as_deref() {
            params.push(("thread_ts", thread_ts));
        }
        let read = |v: &serde_json::Value| {
            let ts = ts_at(v, "file_msg_ts").or_else(|| ts_at(v, "ts"));
            ts.unwrap_or_default()
        };
        self.call_with("files.share", &params, read).await
    }

    /// `files.delete`: removes a file, such as one completed without a channel and never shared.
    pub async fn files_delete(&self, file: &str) -> Result<()> {
        self.call_ok("files.delete", &[("file", file)]).await
    }
}

/// https on `files.slack.com` at the default port, no user info. Loopback http or https
/// when the client talks to a local test server (the rule `Client::new` uses).
fn upload_url_allowed(url: &Url, loopback: bool) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let host = url.host_str();
    if loopback && matches!(host, Some("127.0.0.1" | "[::1]" | "localhost")) {
        return matches!(url.scheme(), "http" | "https");
    }
    url.scheme() == "https" && host == Some("files.slack.com") && url.port().is_none()
}

/// Progress reports and the stall watch, shared by the body stream and the request.
struct Tracker {
    report: Box<dyn Fn(u64) + Send + Sync>,
    reported: AtomicU64,
    started: Instant,
    /// Milliseconds after `started` of the last chunk taken.
    last_activity_ms: AtomicU64,
}

impl Tracker {
    fn new(report: impl Fn(u64) + Send + Sync + 'static) -> Self {
        Self {
            report: Box::new(report),
            reported: AtomicU64::new(0),
            started: Instant::now(),
            last_activity_ms: AtomicU64::new(0),
        }
    }

    /// Calls the callback with `sent` when it is more than reported before.
    fn report(&self, sent: u64) {
        if self.reported.fetch_max(sent, Ordering::SeqCst) < sent {
            (self.report)(sent);
        }
    }

    fn touch(&self) {
        let ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last_activity_ms.store(ms, Ordering::SeqCst);
    }

    /// Resolves once nothing happened for [`STALL`].
    async fn stalled(&self) {
        loop {
            let last =
                self.started + Duration::from_millis(self.last_activity_ms.load(Ordering::SeqCst));
            let deadline = last + STALL;
            if Instant::now() >= deadline {
                return;
            }
            tokio::time::sleep_until(deadline).await;
        }
    }
}

/// The body: `length` bytes from `reader` in chunks. Each poll first reports the bytes of
/// the chunks before it, which the connection has taken by then. A reader that ends early or
/// runs past `length` fails the body.
fn body_stream<R>(
    reader: R,
    length: u64,
    tracker: Arc<Tracker>,
) -> impl futures_util::Stream<Item = std::io::Result<Vec<u8>>> + Send + 'static
where
    R: AsyncRead + Send + 'static,
{
    let start = Some((Box::pin(reader), 0u64));
    futures_util::stream::unfold(start, move |state| {
        let tracker = tracker.clone();
        async move {
            let (mut reader, sent) = state?;
            tracker.touch();
            tracker.report(sent);
            if sent >= length {
                return None;
            }
            let want = usize::try_from(length - sent).map_or(CHUNK, |n| n.min(CHUNK));
            let mut buf = vec![0; want];
            match reader.read(&mut buf).await {
                Ok(0) => Some((Err(std::io::ErrorKind::UnexpectedEof.into()), None)),
                Ok(n) => {
                    buf.truncate(n);
                    let sent = sent + n as u64;
                    // More to read than announced: the file grew, and sending it cut off
                    // would look like a success. Checked before the last chunk goes out,
                    // as the connection stops polling once it has `length` bytes.
                    if sent >= length {
                        let mut probe = [0u8; 1];
                        match reader.read(&mut probe).await {
                            Ok(0) => {}
                            Ok(_) => {
                                let changed = std::io::Error::new(
                                    std::io::ErrorKind::InvalidData,
                                    "the file changed while uploading",
                                );
                                return Some((Err(changed), None));
                            }
                            Err(e) => return Some((Err(e), None)),
                        }
                    }
                    Some((Ok(buf), Some((reader, sent))))
                }
                Err(e) => Some((Err(e), None)),
            }
        }
    })
}
