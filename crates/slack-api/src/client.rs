use std::fmt;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{COOKIE, HeaderMap, HeaderValue, RETRY_AFTER};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use crate::error::{Error, Result};
use crate::types::{AuthTest, Counts, HistoryPage, User, UserBoot};

/// A Slack web session. `Debug` prints `[REDACTED]` for both secrets.
#[derive(Debug, Clone)]
pub struct Session {
    pub token: SecretString,
    pub d_cookie: SecretString,
}

impl Session {
    pub fn new(token: impl Into<String>, d_cookie: impl Into<String>) -> Self {
        Self {
            token: SecretString::from(token.into()),
            d_cookie: SecretString::from(d_cookie.into()),
        }
    }
}

const DEFAULT_MAX_RETRY_WAIT: Duration = Duration::from_secs(60);
/// Used when a rate limit response has no usable `Retry-After`.
const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(1);

/// Slack web API client. Every call is a form POST to `<api_base><method>`
/// with the token in the body and `Cookie: d=<d>`. Cheap to clone.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    api_base: Url,
    token: SecretString,
    max_retry_wait: Duration,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("api_base", &self.api_base.as_str())
            .field("max_retry_wait", &self.max_retry_wait)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// `api_base` is `<team url>/api/`; a missing trailing slash is added.
    /// Requests are https only, except to 127.0.0.1, `[::1]` or localhost.
    ///
    /// # Panics
    /// If the HTTP client cannot be built (no TLS backend, or a user agent
    /// or cookie that is not a valid header value).
    pub fn new(session: Session, mut api_base: Url, user_agent: &str) -> Self {
        if !api_base.path().ends_with('/') {
            let path = format!("{}/", api_base.path());
            api_base.set_path(&path);
        }
        let mut cookie = HeaderValue::from_str(&format!("d={}", session.d_cookie.expose_secret()))
            .expect("d cookie is not a valid header value");
        cookie.set_sensitive(true);
        let mut headers = HeaderMap::new();
        headers.insert(COOKIE, cookie);
        // The form body carries the token: never follow a redirect, never send it
        // over plain http. Loopback http is allowed for local test servers.
        let loopback = matches!(
            api_base.host_str(),
            Some("127.0.0.1" | "[::1]" | "localhost")
        );
        let http = reqwest::Client::builder()
            .user_agent(user_agent)
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none())
            .https_only(!loopback)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP client");
        Self {
            http,
            api_base,
            token: session.token,
            max_retry_wait: DEFAULT_MAX_RETRY_WAIT,
        }
    }

    /// Caps the wait before the single rate limit retry.
    pub fn with_max_retry_wait(mut self, max: Duration) -> Self {
        self.max_retry_wait = max;
        self
    }

    pub async fn auth_test(&self) -> Result<AuthTest> {
        self.call("auth.test", &[]).await
    }

    /// Web-only method `client.userBoot`.
    pub async fn user_boot(&self) -> Result<UserBoot> {
        self.call("client.userBoot", &[]).await
    }

    /// Web-only method `client.counts`.
    pub async fn counts(&self) -> Result<Counts> {
        self.call("client.counts", &[]).await
    }

    pub async fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<HistoryPage> {
        let limit = limit.to_string();
        let mut params = vec![("channel", channel), ("limit", limit.as_str())];
        if let Some(cursor) = cursor {
            params.push(("cursor", cursor));
        }
        self.call("conversations.history", &params).await
    }

    pub async fn user_info(&self, user: &str) -> Result<User> {
        #[derive(Deserialize)]
        struct Wrapper {
            user: User,
        }
        let w: Wrapper = self.call("users.info", &[("user", user)]).await?;
        Ok(w.user)
    }

    /// Any read method's reply as plain JSON. Exists for the dev probe (`tools/slack-probe`).
    #[doc(hidden)]
    pub async fn raw(&self, method: &str, params: &[(&str, &str)]) -> Result<serde_json::Value> {
        self.call(method, params).await
    }

    /// One call, retried once after a rate limit.
    async fn call<T: DeserializeOwned>(&self, method: &str, params: &[(&str, &str)]) -> Result<T> {
        match self.call_once(method, params).await {
            Err(Error::RateLimited { retry_after }) => {
                tokio::time::sleep(retry_after.min(self.max_retry_wait)).await;
                self.call_once(method, params).await
            }
            other => other,
        }
    }

    async fn call_once<T: DeserializeOwned>(
        &self,
        method: &str,
        params: &[(&str, &str)],
    ) -> Result<T> {
        let url = self
            .api_base
            .join(method)
            .expect("method is a valid URL path");
        let mut form = Vec::with_capacity(params.len() + 1);
        form.push(("token", self.token.expose_secret()));
        form.extend_from_slice(params);
        let response = self.http.post(url).form(&form).send().await?;

        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map_or(DEFAULT_RETRY_AFTER, Duration::from_secs);
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::RateLimited { retry_after });
        }
        let body = response.error_for_status()?.bytes().await?;

        #[derive(Deserialize)]
        struct Envelope {
            ok: bool,
            #[serde(default)]
            error: Option<String>,
        }
        let envelope: Envelope = serde_json::from_slice(&body)?;
        if !envelope.ok {
            return Err(Error::from_code(envelope.error, retry_after));
        }
        Ok(serde_json::from_slice(&body)?)
    }
}
