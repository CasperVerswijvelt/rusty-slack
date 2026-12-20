//! The latest published GitHub release of Rusty Slack. Anonymous: this client never carries a
//! Slack token or cookie.

use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;
use url::Url;

use crate::Result;

const USER_AGENT: &str = concat!("rusty-slack/", env!("CARGO_PKG_VERSION"));
const LATEST_PATH: &str = "repos/CasperVerswijvelt/rusty-slack/releases/latest";

/// A published release.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    #[serde(rename = "tag_name")]
    pub tag: String,
    #[serde(default)]
    pub html_url: String,
}

/// GitHub releases client.
#[derive(Debug, Clone)]
pub struct Releases {
    http: reqwest::Client,
    base: Url,
}

impl Releases {
    /// `base` is `https://api.github.com`; a loopback base is allowed under `test-support`.
    pub fn new(mut base: Url) -> Self {
        if !base.path().ends_with('/') {
            let path = format!("{}/", base.path());
            base.set_path(&path);
        }
        let loopback = cfg!(feature = "test-support")
            && matches!(base.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .https_only(!loopback)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(10))
            .build()
            .expect("HTTP client");
        Self { http, base }
    }

    /// The latest published, non-draft, non-prerelease release; `None` when there is none (404).
    pub async fn latest(&self) -> Result<Option<Release>> {
        let url = self.base.join(LATEST_PATH).expect("releases URL");
        let resp = self
            .http
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await?;
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let bytes = resp.error_for_status()?.bytes().await?;
        Ok(Some(serde_json::from_slice(&bytes)?))
    }
}
