//! Helpers shared by the wiremock test files. No network.
#![allow(dead_code)]

use std::time::Duration;

use slack_api::{Client, Session};
use url::Url;
use wiremock::{MockServer, Request, ResponseTemplate};

pub const TOKEN: &str = "xoxc-1111-2222-test-token";
pub const COOKIE: &str = "xoxd-test-cookie-value";
const UA: &str = "rusty-slack-test/1.0";

pub fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).expect("fixture")
}

pub fn ok_json(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(fixture(name), "application/json")
}

pub fn ok_body(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.to_owned(), "application/json")
}

pub fn slack_error(code: &str) -> ResponseTemplate {
    ok_body(&format!(r#"{{"ok":false,"error":"{code}"}}"#))
}

pub fn client(server: &MockServer) -> Client {
    let base = Url::parse(&format!("{}/api/", server.uri())).unwrap();
    Client::new(Session::new(TOKEN, COOKIE), base, UA)
        .with_max_retry_wait(Duration::from_millis(100))
}

/// The form fields of a request, decoded, without the token.
pub fn form(request: &Request) -> Vec<(String, String)> {
    url::form_urlencoded::parse(&request.body)
        .into_owned()
        .filter(|(k, _)| k != "token")
        .collect()
}

/// The value of form field `key`, if sent.
pub fn field(request: &Request, key: &str) -> Option<String> {
    form(request)
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
}

/// Form field `key` parsed as JSON.
pub fn json_field(request: &Request, key: &str) -> serde_json::Value {
    let raw = field(request, key).unwrap_or_else(|| panic!("no {key} field"));
    serde_json::from_str(&raw).expect("field is JSON")
}

/// Every request the server received for `method`.
pub async fn requests(server: &MockServer, method: &str) -> Vec<Request> {
    let path = format!("/api/{method}");
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter(|r| r.url.path() == path)
        .collect()
}
