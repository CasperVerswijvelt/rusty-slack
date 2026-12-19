//! Slack web sessions: storage in the platform secret store, `localConfig_v2`
//! parsing and the `rusty-slack-signin` helper protocol.

// keyring silently uses an in-memory mock on an OS without a native backend,
// which would drop every session on exit. Only OSes with a backend in Cargo.toml build.
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
compile_error!(
    "slack-auth supports macOS, Windows and Linux only: no secret store backend for this OS"
);

mod helper;
mod keychain;
mod local_config;
mod session;
mod signin_flow;
mod user_agent;

pub use helper::{
    EXIT_CANCELLED, EXIT_FAILED, EXIT_GAVE_UP, HelperOutput, HelperTeam, helper_path,
    parse_helper_output, run_signin_helper,
};
pub use keychain::{KeychainStore, data_dir};
pub use local_config::{TeamToken, parse_local_config};
pub use session::{SessionStore, StoredSession};
pub use signin_flow::{
    Action, CLIENT_URL, FALLBACK_AFTER, GIVE_UP_AFTER, PageKind, SigninFlow, classify_url,
    extract_api_token,
};
pub use user_agent::SAFARI_USER_AGENT;

pub type Result<T> = std::result::Result<T, Error>;

/// No variant ever carries a token, a cookie or raw helper output.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("keychain: {0}")]
    Keychain(String),
    #[error("stored secret for team {team_id} is not readable")]
    BadSecret { team_id: String },
    #[error("no data directory for this user")]
    NoDataDir,
    #[error("sessions file {path}: {message}")]
    SessionsFile { path: String, message: String },
    #[error("sign-in cancelled")]
    Cancelled,
    /// The helper gave up waiting for a token and the user closed its window.
    #[error("Sign-in did not finish. Try again.")]
    NotFinished,
    #[error("sign-in helper could not start: {0}")]
    HelperSpawn(std::io::Error),
    #[error("sign-in helper failed ({0})")]
    HelperFailed(String),
    #[error("sign-in helper output is not valid: {0}")]
    HelperOutput(&'static str),
}
