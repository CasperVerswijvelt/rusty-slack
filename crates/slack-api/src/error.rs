use std::time::Duration;

use crate::network::ProxyError;

/// Result of a Slack API call.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// A failed Slack API call. No variant carries the token or the `d` cookie:
/// the token travels in the form body and the cookie in a header, and
/// neither ends up in a `reqwest` or `serde_json` error.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The session is no longer valid ([`ends_session`], or a `d` cookie no header can hold).
    /// Sign in again.
    #[error("session is not valid, sign in again")]
    InvalidAuth,
    /// Rate limited for longer than the call may wait.
    #[error("rate limited by Slack, retry after {retry_after:?}")]
    RateLimited { retry_after: Duration },
    /// Slack answered `ok: false` with this error code.
    #[error("Slack error: {code}")]
    Slack { code: String },
    /// Transport failure or an unexpected HTTP status.
    #[error("HTTP error: {0}")]
    Http(reqwest::Error),
    /// The network's proxy did not let the connection through. Nothing was sent to Slack.
    #[error(transparent)]
    Proxy(#[from] ProxyError),
    /// The response body did not have the expected shape.
    #[error("could not decode Slack response: {0}")]
    Decode(#[from] serde_json::Error),
    /// An upload POST answered with a status other than 200, or an edge call with a redirect.
    #[error("failed with HTTP status {0}")]
    Status(u16),
    /// An upload POST made no progress for a while.
    #[error("upload stalled")]
    Stalled,
    /// The source has no such method (a fake or the demo), or an upload URL is not https
    /// on `files.slack.com`.
    #[error("not supported by this source")]
    Unsupported,
}

/// Whether an error code says the session has ended: the web API's and the gateway's. Only codes
/// that mean nothing else. Not `team_access_not_granted`: it can be about one call.
/// `user_removed_from_team` is not in Slack's docs.
pub(crate) fn ends_session(code: &str) -> bool {
    matches!(
        code,
        "invalid_auth"
            | "not_authed"
            | "token_revoked"
            | "token_expired"
            | "account_inactive"
            | "user_removed_from_team"
    )
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        match ProxyError::find(&e) {
            Some(proxy) => Self::Proxy(proxy),
            None => Self::Http(e),
        }
    }
}

impl Error {
    /// Whether Slack may have carried out the call: it was sent and no readable answer came
    /// back, or a server error did. False when Slack refused it or was never reached.
    pub fn may_have_run(&self) -> bool {
        match self {
            Self::Http(e) => match e.status() {
                Some(status) => status.is_server_error(),
                None => !e.is_connect() && !e.is_builder(),
            },
            Self::Status(status) => *status >= 500,
            Self::Decode(_) | Self::Stalled => true,
            Self::InvalidAuth
            | Self::RateLimited { .. }
            | Self::Slack { .. }
            | Self::Proxy(_)
            | Self::Unsupported => false,
        }
    }

    /// The error code of a call Slack refused, such as `unknown_snippet_type`.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Slack { code } => Some(code),
            _ => None,
        }
    }

    pub(crate) fn from_code(code: Option<String>, retry_after: Duration) -> Self {
        match code.as_deref() {
            Some("ratelimited") => Self::RateLimited { retry_after },
            Some(code) if ends_session(code) => Self::InvalidAuth,
            _ => Self::Slack {
                code: code.unwrap_or_else(|| "unknown_error".to_owned()),
            },
        }
    }
}

/// A failed media download ([`crate::Client::get_media`]). No variant carries
/// the URL (its query may hold a signature), the token or the cookie.
#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    /// Not an https URL on an allowed host, or a redirect leaving the allowlist.
    #[error("media URL is not allowed")]
    NotAllowed,
    #[error("too many media redirects")]
    TooManyRedirects,
    #[error("media is larger than {max_bytes} bytes")]
    TooLarge { max_bytes: usize },
    /// An unexpected HTTP status, or a redirect without a usable `Location`.
    #[error("media request failed with HTTP status {0}")]
    Status(u16),
    /// Rate limited for longer than the request may wait.
    #[error("media rate limited, retry after {retry_after:?}")]
    RateLimited { retry_after: Duration },
    /// Transport failure. The URL is stripped.
    #[error("media request failed: {0}")]
    Http(reqwest::Error),
    /// The network's proxy did not let the connection through.
    #[error(transparent)]
    Proxy(#[from] ProxyError),
    /// A web page (such as the sign-in page) instead of the file.
    #[error("media is a web page, not the file")]
    Html,
    /// The destination file could not be written.
    #[error("could not write the download: {0:?}")]
    Io(std::io::ErrorKind),
}

impl From<reqwest::Error> for MediaError {
    fn from(e: reqwest::Error) -> Self {
        match ProxyError::find(&e) {
            Some(proxy) => Self::Proxy(proxy),
            None => Self::Http(e.without_url()),
        }
    }
}
