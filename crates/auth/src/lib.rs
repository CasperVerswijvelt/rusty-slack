//! Slack web sessions: storage in the platform secret store, `localConfig_v2`
//! parsing and the `rusty-slack-signin` helper protocol.

// keyring silently uses an in-memory mock on an OS or build without a native backend,
// which would drop every session on exit. Any other OS fails to build here; on the three
// supported ones `platform_backend_is_native` fails if Cargo.toml drops the backend feature.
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
    EXIT_CANCELLED, EXIT_FAILED, EXIT_GAVE_UP, EXIT_LOADER, HelperOutput, HelperTeam,
    SIGNIN_FAILED_TEXT, failure_text, helper_path, parse_helper_output, run_signin_helper,
};
pub use keychain::{KeychainStore, data_dir};
pub use local_config::{TeamToken, parse_local_config};
pub use session::{SessionStore, StoredSession};
pub use signin_flow::{
    Action, CLIENT_URL, FALLBACK_AFTER, GIVE_UP_AFTER, PageKind, SigninFlow, classify_url,
    extract_api_token, follow_new_window,
};
pub use user_agent::SAFARI_USER_AGENT;

/// What the user calls the platform secret store, for error text.
#[cfg(target_os = "macos")]
const STORE_NAME: &str = "keychain";
#[cfg(target_os = "windows")]
const STORE_NAME: &str = "credential store";
#[cfg(target_os = "linux")]
const STORE_NAME: &str = "secret store";

pub type Result<T> = std::result::Result<T, Error>;

/// No variant ever carries a token, a cookie or raw helper output.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{store}: {0}", store = STORE_NAME)]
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
    /// The helper could not load a shared library (the loader exits 127): on Linux, WebKitGTK.
    #[error("sign-in helper could not load a system library")]
    HelperLibrary,
    #[error("sign-in helper failed ({0})")]
    HelperFailed(String),
    #[error("sign-in helper output is not valid: {0}")]
    HelperOutput(&'static str),
}

#[cfg(test)]
mod tests {
    /// `Entry::new` only builds the credential value; it does not open the store.
    #[test]
    fn platform_backend_is_native() {
        let entry = keyring::Entry::new("rusty-slack", "T-test").unwrap();
        assert!(
            entry
                .get_credential()
                .downcast_ref::<keyring::mock::MockCredential>()
                .is_none(),
            "keyring uses its in-memory mock: a backend feature is missing in Cargo.toml"
        );
    }
}
