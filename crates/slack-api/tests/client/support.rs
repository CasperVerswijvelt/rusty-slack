//! Shared helpers for the suite.

use std::time::Duration;

use slack_api::{Client, Session};
use url::Url;
use wiremock::{MockServer, ResponseTemplate};

pub(crate) const TOKEN: &str = "xoxc-1111-2222-test-token";

pub(crate) const COOKIE: &str = "xoxd-test-cookie-value";

pub(crate) const UA: &str = "rusty-slack-test/1.0";

pub(crate) fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).expect("fixture")
}

pub(crate) fn ok_json(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(fixture(name), "application/json")
}

pub(crate) fn slack_error(code: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(
        format!(r#"{{"ok":false,"error":"{code}"}}"#),
        "application/json",
    )
}

pub(crate) fn api_base(server_uri: &str) -> Url {
    Url::parse(&format!("{server_uri}/api/")).unwrap()
}

pub(crate) fn client(server: &MockServer) -> Client {
    Client::new(Session::new(TOKEN, COOKIE), api_base(&server.uri()), UA)
        .with_max_retry_wait(Duration::from_millis(100))
}

pub(crate) fn assert_clean(what: &str, text: &str) {
    assert!(!text.contains(TOKEN), "{what} leaks the token: {text}");
    assert!(!text.contains(COOKIE), "{what} leaks the cookie: {text}");
}

/// A loopback client whose media requests go to `addr` whatever the host name,
/// so allowlisted host names can be served locally. Redirects stay off, as in
/// the real media client.
pub(crate) fn media_client_to(server: &MockServer, addr: std::net::SocketAddr) -> Client {
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(std::sync::Arc::new(FixedResolver(addr)))
        .build()
        .unwrap();
    client(server).with_media_http(http)
}

pub(crate) fn media_client(server: &MockServer) -> Client {
    media_client_to(server, *server.address())
}

pub(crate) struct FixedResolver(std::net::SocketAddr);

impl reqwest::dns::Resolve for FixedResolver {
    fn resolve(&self, _name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let addrs: reqwest::dns::Addrs = Box::new(std::iter::once(self.0));
        Box::pin(std::future::ready(Ok(addrs)))
    }
}

/// `http://<host>:<port><path>`: the test resolver sends it to the mock server.
pub(crate) fn media_url(server: &MockServer, host: &str, path_and_query: &str) -> String {
    format!("http://{host}:{}{path_and_query}", server.address().port())
}

pub(crate) fn bytes(body: &[u8]) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.to_vec(), "image/png")
}

pub(crate) fn redirect_to(location: &str) -> ResponseTemplate {
    ResponseTemplate::new(302).insert_header("Location", location)
}

pub(crate) fn cookie_of(request: &wiremock::Request) -> Option<String> {
    request
        .headers
        .get("cookie")
        .map(|v| v.to_str().unwrap().to_owned())
}
