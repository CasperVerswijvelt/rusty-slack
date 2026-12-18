use std::time::Duration;

/// Result of a Slack API call.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// A failed Slack API call. No variant carries the token or the `d` cookie:
/// the token travels in the form body and the cookie in a header, and
/// neither ends up in a `reqwest` or `serde_json` error.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The session is no longer valid (`invalid_auth`, `not_authed`,
    /// `token_revoked`, `token_expired`, `account_inactive`). Sign in again.
    #[error("session is not valid, sign in again")]
    InvalidAuth,
    /// Still rate limited after one retry.
    #[error("rate limited by Slack, retry after {retry_after:?}")]
    RateLimited { retry_after: Duration },
    /// Slack answered `ok: false` with this error code.
    #[error("Slack error: {code}")]
    Slack { code: String },
    /// Transport failure or an unexpected HTTP status.
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    /// The response body did not have the expected shape.
    #[error("could not decode Slack response: {0}")]
    Decode(#[from] serde_json::Error),
}

impl Error {
    pub(crate) fn from_code(code: Option<String>, retry_after: Duration) -> Self {
        match code.as_deref() {
            Some("ratelimited") => Self::RateLimited { retry_after },
            Some(
                "invalid_auth" | "not_authed" | "token_revoked" | "token_expired"
                | "account_inactive",
            ) => Self::InvalidAuth,
            _ => Self::Slack {
                code: code.unwrap_or_else(|| "unknown_error".to_owned()),
            },
        }
    }
}
