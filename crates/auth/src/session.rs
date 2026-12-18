use crate::Result;
use secrecy::SecretString;
use url::Url;

/// A signed-in workspace. Debug output redacts the token and cookie.
#[derive(Debug, Clone)]
pub struct StoredSession {
    pub team_id: String,
    pub team_name: String,
    pub team_url: Url,
    pub token: SecretString,
    pub d_cookie: SecretString,
}

pub trait SessionStore {
    /// Saves or replaces the session for its team. A new team goes last.
    fn save(&self, s: &StoredSession) -> Result<()>;
    /// Team ids of the saved sessions, in `load_all` order. Never touches the Keychain, so it
    /// cannot block on a Keychain prompt.
    fn team_ids(&self) -> Result<Vec<String>>;
    /// All sessions, in the order they were first saved. May block on a Keychain prompt.
    fn load_all(&self) -> Result<Vec<StoredSession>>;
    /// Removes a team's session; unknown teams are a no-op.
    fn delete(&self, team_id: &str) -> Result<()>;
}
