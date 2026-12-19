use crate::{Error, Result, SessionStore, StoredSession};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use url::Url;

const SERVICE: &str = "rusty-slack";
const SESSIONS_FILE: &str = "sessions.json";

/// Held across each read-modify-write of `sessions.json`: every workspace's core can save or
/// delete at once, and none may drop another's change.
static INDEX_LOCK: Mutex<()> = Mutex::new(());
/// Makes each temp file name unique, so two writers never share one.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Secrets in the platform secret store (Keychain, Credential Manager, Secret
/// Service), with service `rusty-slack`, account = team id, secret = JSON
/// `{token, d_cookie}`. Team id, name and url, never secrets, in
/// `<data dir>/sessions.json`, whose order is the order of `load_all`.
#[derive(Debug, Clone)]
pub struct KeychainStore {
    data_dir: PathBuf,
}

/// `sessions.json` entry. No secrets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct IndexEntry {
    id: String,
    name: String,
    url: Url,
}

#[derive(Serialize, Deserialize)]
struct Secret {
    token: String,
    d_cookie: String,
}

impl KeychainStore {
    /// Uses the per-user data directory (`~/Library/Application Support/rusty-slack`
    /// on macOS, `%APPDATA%\rusty-slack\data` on Windows, `~/.local/share/rusty-slack` on Linux).
    pub fn new() -> Result<Self> {
        Ok(Self::with_data_dir(data_dir()?))
    }

    pub fn with_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn index_path(&self) -> PathBuf {
        self.data_dir.join(SESSIONS_FILE)
    }

    fn read_index(&self) -> Result<Vec<IndexEntry>> {
        let path = self.index_path();
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| file_error(&path, e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(file_error(&path, e)),
        }
    }

    /// Writes a temp file and renames it, so a crash never leaves a half-written index.
    fn write_index(&self, entries: &[IndexEntry]) -> Result<()> {
        let path = self.index_path();
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = self
            .data_dir
            .join(format!("{SESSIONS_FILE}.{}-{seq}.tmp", std::process::id()));
        let json = serde_json::to_vec_pretty(entries).map_err(|e| file_error(&path, e))?;
        fs::create_dir_all(&self.data_dir).map_err(|e| file_error(&path, e))?;
        fs::write(&tmp, json).map_err(|e| file_error(&tmp, e))?;
        fs::rename(&tmp, &path).map_err(|e| file_error(&path, e))
    }

    fn upsert_index(&self, entry: IndexEntry) -> Result<()> {
        let _lock = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = self.read_index()?;
        match entries.iter_mut().find(|e| e.id == entry.id) {
            Some(existing) => *existing = entry,
            None => entries.push(entry),
        }
        self.write_index(&entries)
    }

    fn remove_from_index(&self, team_id: &str) -> Result<()> {
        let _lock = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = self.read_index()?;
        let before = entries.len();
        entries.retain(|e| e.id != team_id);
        if entries.len() == before {
            return Ok(());
        }
        self.write_index(&entries)
    }
}

impl SessionStore for KeychainStore {
    fn save(&self, s: &StoredSession) -> Result<()> {
        let secret = Secret {
            token: s.token.expose_secret().to_owned(),
            d_cookie: s.d_cookie.expose_secret().to_owned(),
        };
        let json = serde_json::to_string(&secret).map_err(|_| Error::BadSecret {
            team_id: s.team_id.clone(),
        })?;
        entry(&s.team_id)?
            .set_password(&json)
            .map_err(keychain_error)?;
        self.upsert_index(IndexEntry {
            id: s.team_id.clone(),
            name: s.team_name.clone(),
            url: s.team_url.clone(),
        })
    }

    fn team_ids(&self) -> Result<Vec<String>> {
        Ok(self.read_index()?.into_iter().map(|e| e.id).collect())
    }

    /// A team listed in `sessions.json` without a secret store item is skipped (signed out).
    fn load_all(&self) -> Result<Vec<StoredSession>> {
        let mut sessions = Vec::new();
        for e in self.read_index()? {
            sessions.extend(read_session(e)?);
        }
        Ok(sessions)
    }

    /// Reads only this team's Keychain item.
    fn load(&self, team_id: &str) -> Result<Option<StoredSession>> {
        match self.read_index()?.into_iter().find(|e| e.id == team_id) {
            Some(e) => read_session(e),
            None => Ok(None),
        }
    }

    fn delete(&self, team_id: &str) -> Result<()> {
        match entry(team_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(err) => return Err(keychain_error(err)),
        }
        self.remove_from_index(team_id)
    }
}

/// The session of index entry `e`; `None` without a Keychain item.
fn read_session(e: IndexEntry) -> Result<Option<StoredSession>> {
    let json = match entry(&e.id)?.get_password() {
        Ok(json) => json,
        Err(keyring::Error::NoEntry) => return Ok(None),
        Err(err) => return Err(keychain_error(err)),
    };
    let secret: Secret = serde_json::from_str(&json).map_err(|_| Error::BadSecret {
        team_id: e.id.clone(),
    })?;
    Ok(Some(StoredSession {
        team_id: e.id,
        team_name: e.name,
        team_url: e.url,
        token: SecretString::from(secret.token),
        d_cookie: SecretString::from(secret.d_cookie),
    }))
}

/// The app's per-user data directory, shared with the cache.
pub fn data_dir() -> Result<PathBuf> {
    directories::ProjectDirs::from("", "", "rusty-slack")
        .map(|d| d.data_dir().to_path_buf())
        .ok_or(Error::NoDataDir)
}

fn entry(team_id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, team_id).map_err(keychain_error)
}

/// keyring's Display never includes the secret (its Debug can, for `BadEncoding`).
fn keychain_error(err: keyring::Error) -> Error {
    Error::Keychain(err.to_string())
}

fn file_error(path: &Path, err: impl std::fmt::Display) -> Error {
    Error::SessionsFile {
        path: path.display().to_string(),
        message: err.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> KeychainStore {
        let dir =
            std::env::temp_dir().join(format!("slack-auth-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        KeychainStore::with_data_dir(dir)
    }

    fn index_entry(id: &str, name: &str) -> IndexEntry {
        IndexEntry {
            id: id.into(),
            name: name.into(),
            url: Url::parse(&format!("https://{}.slack.com/", id.to_lowercase())).unwrap(),
        }
    }

    #[test]
    fn sessions_index_upserts_in_place_and_keeps_order() {
        let store = temp_store("index");
        assert!(store.read_index().unwrap().is_empty());

        store.upsert_index(index_entry("T1", "One")).unwrap();
        store.upsert_index(index_entry("T2", "Two")).unwrap();
        store
            .upsert_index(index_entry("T1", "One renamed"))
            .unwrap();
        assert_eq!(
            store.read_index().unwrap(),
            vec![index_entry("T1", "One renamed"), index_entry("T2", "Two")]
        );

        store.remove_from_index("T1").unwrap();
        store.remove_from_index("T9").unwrap();
        assert_eq!(store.read_index().unwrap(), vec![index_entry("T2", "Two")]);

        let raw = fs::read_to_string(store.index_path()).unwrap();
        assert!(!raw.contains("token") && !raw.contains("cookie"), "{raw}");
        fs::remove_dir_all(store.data_dir()).unwrap();
    }

    /// Two workspaces signed out at once: both removals land and no temp file is left.
    #[test]
    fn concurrent_index_updates_keep_both() {
        let store = temp_store("concurrent");
        let ids: Vec<String> = (0..40).map(|i| format!("T{i}")).collect();
        for id in &ids {
            store.upsert_index(index_entry(id, "Team")).unwrap();
        }
        std::thread::scope(|s| {
            for half in [0, 1] {
                let (store, ids) = (&store, &ids);
                s.spawn(move || {
                    for id in ids.iter().skip(half).step_by(2).take(15) {
                        store.remove_from_index(id).unwrap();
                    }
                });
            }
        });
        let left: Vec<String> = store
            .read_index()
            .unwrap()
            .into_iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(left, ids[30..]);
        let files: Vec<_> = fs::read_dir(store.data_dir())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(files, [SESSIONS_FILE]);
        fs::remove_dir_all(store.data_dir()).unwrap();
    }
}
