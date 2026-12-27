use std::fmt;
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use reqwest::StatusCode;
use reqwest::header::{CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue, LOCATION};
use secrecy::{ExposeSecret, SecretString};
use serde::de::{DeserializeOwned, Error as _};
use serde_json::Value;
use url::{Host, Url};

use crate::clock::Clock;
use crate::decode::{Read, at, lost, missing};
use crate::error::{Error, MediaError, Result};
use crate::limits::{Limits, retry_after};
use crate::network::{Http, Network};
use crate::types::{
    AuthTest, Counts, EmojiList, FilePage, HistoryPage, Message, PeoplePage, PostedMessage,
    SearchPage, SearchSort, User, UserBoot, flag_at, need_obj, str_at,
};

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

    /// The `Cookie` header; `None` when a header cannot hold the cookie, which is then a session
    /// that ended.
    pub(crate) fn cookie_header(&self) -> Option<HeaderValue> {
        let mut cookie =
            HeaderValue::from_str(&format!("d={}", self.d_cookie.expose_secret())).ok()?;
        cookie.set_sensitive(true);
        Some(cookie)
    }
}

const DEFAULT_MAX_RETRY_WAIT: Duration = Duration::from_secs(60);
/// As [`DEFAULT_MAX_RETRY_WAIT`] for a preference write: core sends these one at a time, so a
/// long wait would hold every later one.
const PREF_RETRY_WAIT: Duration = Duration::from_secs(10);
/// Media redirects followed before giving up.
const MAX_MEDIA_REDIRECTS: usize = 3;
/// Media hosts that get the `d` cookie: any subdomain of these.
const SLACK_MEDIA_SUFFIXES: [&str; 3] = [".slack.com", ".slack-edge.com", ".slack-files.com"];
/// Allowed for avatars, without the cookie: gravatar and the wp.com proxy its
/// default-avatar redirect points to.
const AVATAR_HOSTS: [&str; 4] = ["secure.gravatar.com", "i0.wp.com", "i1.wp.com", "i2.wp.com"];
/// Slack's image proxy for link previews, without the cookie (D5).
const IMAGE_PROXY_HOST: &str = "slack-imgs.com";
/// The edge API host (web-only `users/search`, `users/list`).
pub(crate) const EDGE_HOST: &str = "edgeapi.slack.com";

/// Whether media from `host` gets the `d` cookie.
pub fn is_cookie_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    SLACK_MEDIA_SUFFIXES.iter().any(|s| host.ends_with(s))
}

/// Whether media from `host` may be fetched at all (with or without the cookie): what core
/// leaves alone, and sends everything else through the image proxy.
pub fn is_media_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    is_cookie_host(&host) || AVATAR_HOSTS.contains(&host.as_str()) || host == IMAGE_PROXY_HOST
}

/// Whether an API base is a local test server.
pub(crate) fn is_loopback(base: &Url) -> bool {
    matches!(base.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
}

/// Slack web API client. Every call is a form POST to `<api_base><method>`
/// with the token in the body and `Cookie: d=<d>`. Cheap to clone.
#[derive(Clone)]
pub struct Client {
    http: Http,
    /// For media: no default cookie (it is added per request for Slack hosts),
    /// redirects off (followed by hand within the allowlist).
    media_http: Http,
    /// `None`: no call is sent, each says the session has ended.
    cookie: Option<HeaderValue>,
    /// For upload POSTs: no cookie, redirects off, no total or read timeout (a large
    /// upload takes long; the upload code watches for a stall instead).
    upload_http: Http,
    /// The API base is loopback: a local test server.
    pub(crate) loopback: bool,
    api_base: Url,
    /// `https://edgeapi.slack.com/`; a test server under `test-support`.
    pub(crate) edge_base: Url,
    pub(crate) token: SecretString,
    pub(crate) max_retry_wait: Duration,
    pub(crate) limits: Limits,
    clock: Clock,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("api_base", &self.api_base.as_str())
            .field("edge_base", &self.edge_base.as_str())
            .field("max_retry_wait", &self.max_retry_wait)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// `api_base` is `<team url>/api/`; a missing trailing slash is added.
    /// Requests are https only, except to 127.0.0.1, `[::1]` or localhost. The first client for
    /// a real host reads the system's certificates ([`Network::system`]): not on the UI thread.
    ///
    /// # Panics
    /// If the HTTP client cannot be built (no TLS backend, or a user agent
    /// that is not a valid header value).
    pub fn new(session: Session, api_base: Url, user_agent: &str) -> Self {
        let network = Network::for_host(is_loopback(&api_base));
        Self::on(&network, session, api_base, user_agent)
    }

    /// [`Self::new`] over `network`.
    pub fn on(network: &Network, session: Session, mut api_base: Url, user_agent: &str) -> Self {
        if !api_base.path().ends_with('/') {
            let path = format!("{}/", api_base.path());
            api_base.set_path(&path);
        }
        let cookie = session.cookie_header();
        let mut headers = HeaderMap::new();
        if let Some(cookie) = &cookie {
            headers.insert(COOKIE, cookie.clone());
        }
        // The form body carries the token: never follow a redirect, never send it
        // over plain http. Loopback http is allowed for local test servers.
        let loopback = is_loopback(&api_base);
        let http = network.http(user_agent, loopback, |b| {
            b.default_headers(headers).timeout(Duration::from_secs(30))
        });
        // No total timeout: a large download may take long while it keeps progressing, so only
        // connecting and each read are bounded.
        let media_http = network.http(user_agent, loopback, |b| {
            b.read_timeout(Duration::from_secs(30))
        });
        // Nor a read timeout for uploads: reqwest starts it once per request, so it would cap
        // the whole upload.
        let upload_http = network.http(user_agent, loopback, |b| b);
        Self {
            http,
            media_http,
            upload_http,
            cookie,
            loopback,
            api_base,
            edge_base: Url::parse(&format!("https://{EDGE_HOST}/")).expect("edge URL"),
            token: session.token,
            max_retry_wait: DEFAULT_MAX_RETRY_WAIT,
            limits: Limits::default(),
            clock: Clock::default(),
        }
    }

    /// Caps how long a call waits for a rate limit to end: a longer one fails at once with
    /// [`Error::RateLimited`]. Zero turns waiting and remembering limits off.
    pub fn with_max_retry_wait(mut self, max: Duration) -> Self {
        self.max_retry_wait = max;
        self
    }

    /// Shares the rate limits and the clock of `other`, a client for the same session.
    pub fn with_limits_of(mut self, other: &Self) -> Self {
        self.limits = other.limits.clone();
        self.clock = other.clock.clone();
        self
    }

    /// Seconds to add to this computer's clock for Slack's time. 0 until an answer said it, and
    /// for a difference under [`crate::CLOCK_TOLERANCE`].
    pub fn clock_offset(&self) -> i64 {
        self.clock.offset()
    }

    /// Test seam: replaces the media HTTP client (tests pass one that resolves
    /// allowlisted host names to a local server). It must not follow redirects.
    ///
    /// # Panics
    /// If the API base is not loopback.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn with_media_http(mut self, http: reqwest::Client) -> Self {
        assert!(self.loopback, "media override needs a loopback API base");
        self.media_http = Http::plain(http);
        self
    }

    /// Test seam: replaces the API HTTP client (tests pass one with a short timeout).
    ///
    /// # Panics
    /// If the API base is not loopback.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn with_http(mut self, http: reqwest::Client) -> Self {
        assert!(self.loopback, "HTTP override needs a loopback API base");
        self.http = Http::plain(http);
        self
    }

    /// Test seam: sends edge API calls to `base` instead of Slack's edge host. Calls refuse
    /// any base but Slack's edge host or, for a loopback API base, a loopback one.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn with_edge_base(mut self, base: Url) -> Self {
        self.edge_base = base;
        self
    }

    /// The API client: carries the `d` cookie, follows no redirect. An error without a cookie.
    pub(crate) fn http(&self) -> Result<&Http> {
        match self.cookie {
            Some(_) => Ok(&self.http),
            None => Err(Error::InvalidAuth),
        }
    }

    /// The cookie-less client for upload POSTs, and whether loopback http is allowed.
    pub(crate) fn upload_http(&self) -> (&Http, bool) {
        (&self.upload_http, self.loopback)
    }

    /// GET an image or file from a Slack media host or an avatar host, at most
    /// `max_bytes` long. Only Slack hosts get the `d` cookie. Redirects are
    /// followed up to 3 times, each hop checked against the allowlist.
    pub async fn get_media(&self, url: &str, max_bytes: usize) -> Result<Media, MediaError> {
        let response = self.media_response(url).await?;
        read_capped(response, max_bytes).await
    }

    /// Like [`Self::get_media`] but streams the body into the file `dest` (created, or
    /// truncated) without holding it in memory; returns the content type. A web page is
    /// refused before any body is written unless `allow_html`. On any error `dest` is removed.
    pub async fn download_media(
        &self,
        url: &str,
        max_bytes: usize,
        allow_html: bool,
        dest: &Path,
    ) -> Result<Option<String>, MediaError> {
        let response = self.media_response(url).await?;
        let content_type = content_type_of(&response);
        if !allow_html && is_html(content_type.as_deref()) {
            return Err(MediaError::Html);
        }
        let r = write_capped(response, max_bytes, dest).await;
        if r.is_err() {
            let _ = tokio::fs::remove_file(dest).await;
        }
        r.map(|()| content_type)
    }

    /// The first successful response for `url`, following allowlisted redirects.
    async fn media_response(&self, url: &str) -> Result<reqwest::Response, MediaError> {
        let mut url = Url::parse(url).map_err(|_| MediaError::NotAllowed)?;
        let mut redirects = 0;
        loop {
            let cookie = match (self.media_host_rule(&url)?, &self.cookie) {
                (false, _) => None,
                (true, Some(cookie)) => Some(cookie),
                (true, None) => return Err(MediaError::Status(401)),
            };
            let send = || async {
                let mut request = self.media_http.get(url.clone());
                if let Some(cookie) = cookie {
                    request = request.header(COOKIE, cookie.clone());
                }
                let response = request.send().await?;
                if response.status() == StatusCode::TOO_MANY_REQUESTS {
                    let retry_after = retry_after(response.headers());
                    return Err(MediaError::RateLimited { retry_after });
                }
                Ok(response)
            };
            let host = format!("media/{}", url.host_str().unwrap_or_default());
            let response = self.limits.run(&host, self.max_retry_wait, send).await?;
            let status = response.status();
            if status.is_redirection() {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or(MediaError::Status(status.as_u16()))?;
                if redirects == MAX_MEDIA_REDIRECTS {
                    return Err(MediaError::TooManyRedirects);
                }
                redirects += 1;
                url = url.join(location).map_err(|_| MediaError::NotAllowed)?;
                continue;
            }
            if !status.is_success() {
                return Err(MediaError::Status(status.as_u16()));
            }
            return Ok(response);
        }
    }

    /// Whether [`Self::get_media`] would ask for `url` at all.
    pub fn may_load_media(&self, url: &str) -> bool {
        Url::parse(url).is_ok_and(|u| self.media_host_rule(&u).is_ok())
    }

    /// Whether `url` may be fetched, and if so whether it gets the cookie.
    fn media_host_rule(&self, url: &Url) -> Result<bool, MediaError> {
        let scheme_ok = match url.scheme() {
            "https" => true,
            "http" => self.loopback,
            _ => false,
        };
        if !scheme_ok || !url.username().is_empty() || url.password().is_some() {
            return Err(MediaError::NotAllowed);
        }
        match url.host() {
            Some(Host::Domain(host)) => {
                let host = host.to_ascii_lowercase();
                if is_cookie_host(&host) {
                    Ok(true)
                } else if AVATAR_HOSTS.contains(&host.as_str())
                    || host == IMAGE_PROXY_HOST
                    || (self.loopback && host == "localhost")
                {
                    Ok(false)
                } else {
                    Err(MediaError::NotAllowed)
                }
            }
            Some(Host::Ipv4(ip)) if self.loopback && ip == Ipv4Addr::LOCALHOST => Ok(false),
            Some(Host::Ipv6(ip)) if self.loopback && ip.is_loopback() => Ok(false),
            _ => Err(MediaError::NotAllowed),
        }
    }

    /// Web method `emoji.list`: the team's custom emoji.
    pub async fn emoji_list(&self) -> Result<EmojiList> {
        self.call("emoji.list", &[]).await
    }

    pub async fn auth_test(&self) -> Result<AuthTest> {
        self.call("auth.test", &[]).await
    }

    /// Web-only method `client.userBoot`.
    pub async fn user_boot(&self) -> Result<UserBoot> {
        self.call("client.userBoot", &[]).await
    }

    /// Web-only method `client.counts`, with followed thread counts.
    pub async fn counts(&self) -> Result<Counts> {
        self.call("client.counts", &[("thread_counts_by_channel", "true")])
            .await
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
        let read = |v: &Value| need_obj(v, "user").and_then(User::read);
        self.call_for("users.info", &[("user", user)], "user", read)
            .await
    }

    /// `conversations.history` between `oldest` and `latest` (either may be open),
    /// newest first. `inclusive` keeps messages at exactly the bounds.
    pub async fn history_range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> Result<HistoryPage> {
        let limit = limit.to_string();
        let mut params = vec![("channel", channel)];
        if let Some(oldest) = oldest {
            params.push(("oldest", oldest));
        }
        if let Some(latest) = latest {
            params.push(("latest", latest));
        }
        params.push(("inclusive", if inclusive { "true" } else { "false" }));
        params.push(("limit", limit.as_str()));
        self.call("conversations.history", &params).await
    }

    /// `search.messages` in order `sort` with highlight markers. `page` counts from 1.
    pub async fn search_messages(
        &self,
        query: &str,
        page: u32,
        count: u32,
        sort: SearchSort,
    ) -> Result<SearchPage> {
        let (page, count) = (page.to_string(), count.to_string());
        let (by, dir) = sort.params();
        let params = [
            ("query", query),
            ("page", page.as_str()),
            ("count", count.as_str()),
            ("sort", by),
            ("sort_dir", dir),
            ("highlight", "true"),
        ];
        self.call("search.messages", &params).await
    }

    /// Web-only `search.modules` with `module=files`. `page` counts from 1.
    pub async fn search_files(&self, query: &str, page: u32, count: u32) -> Result<FilePage> {
        let (number, per_page) = (page.to_string(), count.to_string());
        let params = [
            ("module", "files"),
            ("query", query),
            ("count", per_page.as_str()),
            ("page", number.as_str()),
        ];
        let read = |v: &Value| FilePage::read(v, page, count);
        self.call_with("search.modules", &params, read).await
    }

    /// The documented `search.files` in order `sort`. `page` counts from 1.
    pub async fn search_files_sorted(
        &self,
        query: &str,
        page: u32,
        count: u32,
        sort: SearchSort,
    ) -> Result<FilePage> {
        let (number, per_page) = (page.to_string(), count.to_string());
        let (by, dir) = sort.params();
        let params = [
            ("query", query),
            ("count", per_page.as_str()),
            ("page", number.as_str()),
            ("sort", by),
            ("sort_dir", dir),
        ];
        let read = |v: &Value| FilePage::read_files(v, page, count);
        self.call_with("search.files", &params, read).await
    }

    /// People matching `query`, through [`Self::edge_users_search`] without the deleted ones.
    /// That call has no paging: a page after the first is empty, without a request.
    pub async fn search_people(
        &self,
        scope_id: &str,
        query: &str,
        page: u32,
        count: u32,
    ) -> Result<PeoplePage> {
        if page > 1 {
            return Ok(PeoplePage {
                page,
                ..PeoplePage::default()
            });
        }
        let (mut people, sent) = self.users_search(scope_id, query, count, None).await?;
        let all = sent < count as usize;
        people.retain(|u| !u.deleted);
        Ok(PeoplePage {
            total: all.then_some(people.len() as u32),
            page,
            has_more: false,
            people,
        })
    }

    /// `conversations.replies`: the thread parent, then its replies oldest first.
    pub async fn replies(
        &self,
        channel: &str,
        ts: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<HistoryPage> {
        let limit = limit.to_string();
        let mut params = vec![("channel", channel), ("ts", ts), ("limit", limit.as_str())];
        if let Some(cursor) = cursor {
            params.push(("cursor", cursor));
        }
        self.call("conversations.replies", &params).await
    }

    /// `chat.postMessage` with plain `text`, already escaped by the caller.
    /// `reply_broadcast` is only sent with a `thread_ts`. Returns the posted message,
    /// with an empty ts when Slack took it but did not name it.
    pub async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> Result<Message> {
        let mut params = vec![("channel", channel), ("text", text)];
        if let Some(thread_ts) = thread_ts {
            params.push(("thread_ts", thread_ts));
            if reply_broadcast {
                params.push(("reply_broadcast", "true"));
            }
        }
        let sent = Message {
            text: text.to_owned(),
            thread_ts: thread_ts.map(str::to_owned),
            ..Message::default()
        };
        let read = |v: &Value| PostedMessage::read(v, channel, sent).message;
        self.post("chat.postMessage", channel, &params, read).await
    }

    /// [`Self::call_with`] that posts to `channel`, after the posts there before it.
    pub(crate) async fn post<T>(
        &self,
        method: &str,
        channel: &str,
        params: &[(&str, &str)],
        read: impl FnOnce(&Value) -> T,
    ) -> Result<T> {
        let _turn = self.limits.post_turn(channel).await;
        self.call_with(method, params, read).await
    }

    /// `chat.update` with new plain text.
    pub async fn update_message(&self, channel: &str, ts: &str, text: &str) -> Result<()> {
        let params = [("channel", channel), ("ts", ts), ("text", text)];
        self.call_ok("chat.update", &params).await
    }

    pub async fn delete_message(&self, channel: &str, ts: &str) -> Result<()> {
        self.call_ok("chat.delete", &[("channel", channel), ("ts", ts)])
            .await
    }

    /// `conversations.mark`: moves the read cursor to `ts`.
    pub async fn mark(&self, channel: &str, ts: &str) -> Result<()> {
        self.call_ok("conversations.mark", &[("channel", channel), ("ts", ts)])
            .await
    }

    /// `reactions.add`. A reaction that is already there counts as added.
    pub async fn add_reaction(&self, channel: &str, ts: &str, name: &str) -> Result<()> {
        let params = [("channel", channel), ("timestamp", ts), ("name", name)];
        ok_if_code(
            self.call_ok("reactions.add", &params).await,
            "already_reacted",
        )
    }

    /// `reactions.remove`. A reaction that is already gone counts as removed.
    pub async fn remove_reaction(&self, channel: &str, ts: &str, name: &str) -> Result<()> {
        let params = [("channel", channel), ("timestamp", ts), ("name", name)];
        ok_if_code(
            self.call_ok("reactions.remove", &params).await,
            "no_reaction",
        )
    }

    /// Any read method's reply as plain JSON. Exists for the dev probe (`tools/slack-probe`).
    #[doc(hidden)]
    pub async fn raw(&self, method: &str, params: &[(&str, &str)]) -> Result<serde_json::Value> {
        self.call(method, params).await
    }

    /// A call whose reply carries nothing past `ok`.
    pub(crate) async fn call_ok(&self, method: &str, params: &[(&str, &str)]) -> Result<()> {
        self.call::<serde::de::IgnoredAny>(method, params)
            .await
            .map(drop)
    }

    /// [`Self::call`], its reply read by `read`.
    pub(crate) async fn call_with<T>(
        &self,
        method: &str,
        params: &[(&str, &str)],
        read: impl FnOnce(&Value) -> T,
    ) -> Result<T> {
        let reply: Value = self.call(method, params).await?;
        Ok(at(method, || read(&reply)))
    }

    /// [`Self::call_with`] for a reply that says nothing without `field`.
    pub(crate) async fn call_for<T>(
        &self,
        method: &str,
        params: &[(&str, &str)],
        field: &'static str,
        read: impl FnOnce(&Value) -> Option<T>,
    ) -> Result<T> {
        let read = self.call_with(method, params, read).await?;
        read.ok_or_else(|| missing(method, field))
    }

    /// One call, waiting out rate limits up to the cap ([`Limits::run`]).
    pub(crate) async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: &[(&str, &str)],
    ) -> Result<T> {
        let cap = match method {
            "users.prefs.set"
            | "users.prefs.setNotifications"
            | "dnd.setSnooze"
            | "dnd.endSnooze" => self.max_retry_wait.min(PREF_RETRY_WAIT),
            _ => self.max_retry_wait,
        };
        let send = || async { self.request(method, params).await?.limited() };
        self.limits.run(method, cap, send).await?.read()
    }

    /// One request, never repeated, for calls that must not run twice. An `ok: false` reply is
    /// not an `Err` here, but for a rate limit: its body can say more than its code.
    pub(crate) async fn send_once(&self, method: &str, params: &[(&str, &str)]) -> Result<Reply> {
        let send = async { self.request(method, params).await?.limited() };
        self.limits.once(method, self.max_retry_wait, send).await
    }

    async fn request(&self, method: &str, params: &[(&str, &str)]) -> Result<Reply> {
        let url = self
            .api_base
            .join(method)
            .expect("method is a valid URL path");
        let mut form = Vec::with_capacity(params.len() + 1);
        form.push(("token", self.token.expose_secret()));
        form.extend_from_slice(params);
        let request = self.http()?.post(url).form(&form);
        let asked = Instant::now();
        let response = request.send().await?;
        self.clock
            .read(response.headers(), SystemTime::now(), asked.elapsed());

        let retry_after = retry_after(response.headers());
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::RateLimited { retry_after });
        }
        let body = response.error_for_status()?.bytes().await?;

        Reply::new(method, serde_json::from_slice(&body)?, retry_after)
    }
}

/// What Slack answered.
pub(crate) struct Reply {
    method: String,
    body: Value,
    /// Of an `ok: false` reply.
    error: Option<Error>,
}

impl Reply {
    fn new(method: &str, body: Value, retry_after: Duration) -> Result<Self> {
        let code = str_at(&body, "error");
        let ok = match body.get("ok") {
            // Refused, though it does not say so.
            None | Some(Value::Null) if code.is_some() => Some(false),
            _ => flag_at(&body, "ok"),
        };
        let Some(ok) = ok else {
            at(method, || lost("ok", "a bool", body.get("ok")));
            return Err(serde_json::Error::custom("not a Slack reply").into());
        };
        Ok(Self {
            method: method.to_owned(),
            error: (!ok).then(|| Error::from_code(code, retry_after)),
            body,
        })
    }

    /// A rate limit as an `Err`.
    fn limited(self) -> Result<Self> {
        match self.error {
            Some(e @ Error::RateLimited { .. }) => Err(e),
            _ => Ok(self),
        }
    }

    /// The body as `T`, or the reply's error.
    pub(crate) fn read<T: DeserializeOwned>(self) -> Result<T> {
        match self.error {
            Some(e) => Err(e),
            None => Ok(at(&self.method, || T::deserialize(self.body))?),
        }
    }

    /// The body, and the error of an `ok: false` reply.
    pub(crate) fn into_parts(self) -> (Value, Option<Error>) {
        (self.body, self.error)
    }
}

/// A downloaded image or file. `content_type` lets the caller reject Slack's
/// HTML login page, which is served with status 200.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    pub bytes: Vec<u8>,
    pub content_type: Option<String>,
}

fn content_type_of(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

/// Whether a reply is an HTML page: Slack's login page instead of the file.
pub fn is_html(content_type: Option<&str>) -> bool {
    content_type
        .and_then(|c| c.split(';').next())
        .is_some_and(|c| c.trim().eq_ignore_ascii_case("text/html"))
}

/// The next body chunk, refused past `max_bytes` by content-length up front and by the
/// running `total` while streaming.
async fn capped_chunk(
    response: &mut reqwest::Response,
    total: &mut usize,
    max_bytes: usize,
) -> Result<Option<impl AsRef<[u8]>>, MediaError> {
    let too_large = MediaError::TooLarge { max_bytes };
    if response
        .content_length()
        .is_some_and(|n| n > max_bytes as u64)
    {
        return Err(too_large);
    }
    let Some(chunk) = response.chunk().await? else {
        return Ok(None);
    };
    *total += chunk.len();
    if *total > max_bytes {
        return Err(too_large);
    }
    Ok(Some(chunk))
}

/// Streams the body into `dest`, refused past `max_bytes`.
async fn write_capped(
    mut response: reqwest::Response,
    max_bytes: usize,
    dest: &Path,
) -> Result<(), MediaError> {
    use tokio::io::AsyncWriteExt;
    let io = |e: std::io::Error| MediaError::Io(e.kind());
    let mut file = tokio::fs::File::create(dest).await.map_err(io)?;
    let mut total = 0;
    while let Some(chunk) = capped_chunk(&mut response, &mut total, max_bytes).await? {
        file.write_all(chunk.as_ref()).await.map_err(io)?;
    }
    file.flush().await.map_err(io)
}

/// The body, refused past `max_bytes`.
async fn read_capped(
    mut response: reqwest::Response,
    max_bytes: usize,
) -> Result<Media, MediaError> {
    let content_type = content_type_of(&response);
    let (mut body, mut total) = (Vec::new(), 0);
    while let Some(chunk) = capped_chunk(&mut response, &mut total, max_bytes).await? {
        body.extend_from_slice(chunk.as_ref());
    }
    Ok(Media {
        bytes: body,
        content_type,
    })
}

/// Treats the Slack error `code` as success.
pub(crate) fn ok_if_code(result: Result<()>, code: &str) -> Result<()> {
    match result {
        Err(Error::Slack { code: c }) if c == code => Ok(()),
        other => other,
    }
}
