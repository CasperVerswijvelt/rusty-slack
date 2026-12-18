use crate::Result;
use secrecy::SecretString;
use std::sync::Mutex;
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
    /// All sessions, in the order they were first saved.
    fn load_all(&self) -> Result<Vec<StoredSession>>;
    /// Removes a team's session; unknown teams are a no-op.
    fn delete(&self, team_id: &str) -> Result<()>;
}

/// In-memory store for tests.
#[derive(Debug, Default)]
pub struct MemoryStore {
    sessions: Mutex<Vec<StoredSession>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SessionStore for MemoryStore {
    fn save(&self, s: &StoredSession) -> Result<()> {
        let mut sessions = self.sessions.lock().unwrap();
        match sessions.iter_mut().find(|e| e.team_id == s.team_id) {
            Some(existing) => *existing = s.clone(),
            None => sessions.push(s.clone()),
        }
        Ok(())
    }

    fn load_all(&self) -> Result<Vec<StoredSession>> {
        Ok(self.sessions.lock().unwrap().clone())
    }

    fn delete(&self, team_id: &str) -> Result<()> {
        self.sessions
            .lock()
            .unwrap()
            .retain(|s| s.team_id != team_id);
        Ok(())
    }
}
