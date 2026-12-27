//! The web-only edge API (`https://edgeapi.slack.com/cache/<scope id>/<path>`): people search
//! for `@` and a channel's members or apps. A JSON body (sent as `text/plain`, as the web
//! client does) carries the token, so the body is never logged or put in an error: an
//! unreadable reply is a fixed decode error, an HTTP failure has its URL stripped.

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{CONTENT_TYPE, RETRY_AFTER};
use secrecy::ExposeSecret;
use serde_json::{Map, Value, json};
use url::{Host, Url};

use crate::client::{Client, DEFAULT_RETRY_AFTER, EDGE_HOST};
use crate::decode::{Read, at, lost};
use crate::error::{Error, Result};
use crate::types::{User, flag_at, items, list_of, str_at};

/// Which members of a channel `users/list` returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeFilter {
    /// People, bots and apps, present ones first.
    Everyone,
    /// Apps and bots only (the Integrations tab).
    Apps,
}

/// Members per `users/list` page.
const PAGE: u32 = 100;
/// People asked for per `users/search`, as the web composer does.
pub const EDGE_SEARCH_COUNT: u32 = 25;

impl Client {
    /// Edge `users/search`: people matching `query`, ranked by Slack, at most `count`.
    /// `scope_id` is [`crate::UserBoot::edge_scope_id`]; `channel` is the composer's
    /// conversation. A user that cannot be read is skipped.
    pub async fn edge_users_search(
        &self,
        scope_id: &str,
        query: &str,
        count: u32,
        channel: Option<&str>,
    ) -> Result<Vec<User>> {
        let (users, _) = self.users_search(scope_id, query, count, channel).await?;
        Ok(users)
    }

    /// [`Self::edge_users_search`] and how many results Slack sent, unreadable ones included.
    pub(crate) async fn users_search(
        &self,
        scope_id: &str,
        query: &str,
        count: u32,
        channel: Option<&str>,
    ) -> Result<(Vec<User>, usize)> {
        let reply = self.search(scope_id, query, count, channel).await?;
        users_of("users/search", &reply)
    }

    /// As [`Self::edge_users_search`], but every entry as Slack sent it, for `slack-live`.
    pub async fn edge_users_search_raw(
        &self,
        scope_id: &str,
        query: &str,
        count: u32,
        channel: Option<&str>,
    ) -> Result<Vec<Value>> {
        let reply = self.search(scope_id, query, count, channel).await?;
        Ok(results_of(&reply)?.into_iter().cloned().collect())
    }

    async fn search(
        &self,
        scope_id: &str,
        query: &str,
        count: u32,
        channel: Option<&str>,
    ) -> Result<Value> {
        let mut body = Map::new();
        body.insert("query".into(), query.into());
        body.insert("count".into(), count.into());
        body.insert("fuzz".into(), 1.into());
        body.insert("enable_workspace_ranking".into(), true.into());
        body.insert("include_profile_only_users".into(), true.into());
        if let Some(channel) = channel {
            body.insert("current_channel".into(), channel.into());
        }
        self.edge_call(scope_id, "users/search", body).await
    }

    /// Edge `users/list` scoped to one channel (not the banned `users.list`): one page of its
    /// members or apps after `marker`, and the next page's marker.
    pub async fn edge_channel_users(
        &self,
        scope_id: &str,
        channel: &str,
        filter: EdgeFilter,
        marker: Option<&str>,
    ) -> Result<(Vec<User>, Option<String>)> {
        let mut body = Map::new();
        body.insert("channels".into(), json!([channel]));
        match filter {
            EdgeFilter::Everyone => {
                body.insert("filter".into(), "everyone".into());
                body.insert("present_first".into(), true.into());
            }
            EdgeFilter::Apps => {
                body.insert("filter".into(), "apps".into());
                body.insert("index".into(), "users_by_realname".into());
            }
        }
        body.insert("count".into(), PAGE.into());
        if let Some(marker) = marker {
            body.insert("marker".into(), marker.into());
        }
        let reply = self.edge_call(scope_id, "users/list", body).await?;
        let (users, _) = users_of("users/list", &reply)?;
        Ok((users, str_at(&reply, "next_marker")))
    }

    /// One edge call, retried once after a rate limit. Refused without a request for a
    /// scope id that is not a plain id or an edge base this client may not send the token to.
    async fn edge_call(
        &self,
        scope_id: &str,
        path: &str,
        mut body: Map<String, Value>,
    ) -> Result<Value> {
        let url = self.edge_url(scope_id, path).ok_or(Error::Unsupported)?;
        let token = self.token.expose_secret();
        body.insert("token".into(), token.into());
        body.insert("enterprise_token".into(), token.into());
        let bytes = serde_json::to_vec(&body)?;
        match self.edge_once(&url, &bytes).await {
            // As `call`: retry only when Slack's wait is within the cap.
            Err(Error::RateLimited { retry_after })
                if !self.max_retry_wait.is_zero() && retry_after <= self.max_retry_wait =>
            {
                tokio::time::sleep(retry_after).await;
                self.edge_once(&url, &bytes).await
            }
            other => other,
        }
    }

    async fn edge_once(&self, url: &Url, body: &[u8]) -> Result<Value> {
        let response = self
            .http()
            .post(url.clone())
            .header(CONTENT_TYPE, "text/plain;charset=UTF-8")
            .body(body.to_vec())
            .send()
            .await
            .map_err(|e| Error::from(e.without_url()))?;
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map_or(DEFAULT_RETRY_AFTER, Duration::from_secs);
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::RateLimited { retry_after });
        }
        // Not followed (the body carries the token), and its own body is not an answer.
        if response.status().is_redirection() {
            return Err(Error::Status(response.status().as_u16()));
        }
        let bytes = response
            .error_for_status()
            .map_err(|e| Error::from(e.without_url()))?
            .bytes()
            .await
            .map_err(|e| Error::from(e.without_url()))?;
        // Never serde's own message: it may quote the reply.
        let reply: Value = serde_json::from_slice(&bytes).map_err(|_| unreadable())?;
        if !reply.is_object() {
            return Err(unreadable());
        }
        if flag_at(&reply, "ok") == Some(false) {
            return Err(Error::from_code(str_at(&reply, "error"), retry_after));
        }
        Ok(reply)
    }

    /// `<edge base>cache/<scope id>/<path>?_x_app_name=client`, or `None` when the scope id is
    /// not alphanumeric or the base is neither Slack's edge host over https nor, for a
    /// loopback API base, a loopback server.
    fn edge_url(&self, scope_id: &str, path: &str) -> Option<Url> {
        if scope_id.is_empty() || !scope_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        let base = &self.edge_base;
        if !base.username().is_empty() || base.password().is_some() {
            return None;
        }
        let slack = base.scheme() == "https"
            && base.port().is_none()
            && matches!(base.host(), Some(Host::Domain(h)) if h.eq_ignore_ascii_case(EDGE_HOST));
        let local = self.loopback
            && matches!(base.scheme(), "http" | "https")
            && match base.host() {
                Some(Host::Domain(h)) => h == "localhost",
                Some(Host::Ipv4(ip)) => ip.is_loopback(),
                Some(Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            };
        if !slack && !local {
            return None;
        }
        let mut url = base.join(&format!("cache/{scope_id}/{path}")).ok()?;
        url.set_query(Some("_x_app_name=client"));
        Some(url)
    }
}

/// The `results` of a reply; a missing list is empty, any other shape an error.
fn results_of(reply: &Value) -> Result<Vec<&Value>> {
    match reply.get("results") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(v) => list_of(v).ok_or_else(|| {
            lost("results", "a list", Some(v));
            unreadable()
        }),
    }
}

/// The users of a reply to `path`, and how many results it had.
pub(crate) fn users_of(path: &str, reply: &Value) -> Result<(Vec<User>, usize)> {
    at(path, || {
        let results = results_of(reply)?;
        let sent = results.len();
        Ok((items(results, "results", User::read), sent))
    })
}

fn unreadable() -> Error {
    Error::Decode(serde::de::Error::custom(
        "the edge reply has an unexpected shape",
    ))
}
