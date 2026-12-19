//! Read-only shape probe: with the first stored session, calls `auth.test`, `client.userBoot`,
//! `client.counts` and, with `--history`, `conversations.history` (limit 1) on the first channel,
//! and prints only each reply's shape. Reading the session may show a Keychain prompt.

use serde_json::Value;
use slack_api::{Client, Error, Session};
use slack_auth::{KeychainStore, SAFARI_USER_AGENT, SessionStore};
use slack_probe::{error_code, shape};
use std::process::ExitCode;
use url::Url;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let history = std::env::args().any(|a| a == "--history");
    let sessions = match KeychainStore::new().and_then(|s| s.load_all()) {
        Ok(s) => s,
        Err(_) => {
            eprintln!("could not read the stored sessions");
            return ExitCode::FAILURE;
        }
    };
    let Some(s) = sessions.into_iter().next() else {
        eprintln!("no stored session: sign in with the app first");
        return ExitCode::FAILURE;
    };
    let session = Session {
        token: s.token,
        d_cookie: s.d_cookie,
    };
    let client = |base: &Url| {
        let mut api = base.clone();
        api.set_path("/api/");
        Client::new(session.clone(), api, SAFARI_USER_AGENT)
    };
    let mut c = client(&s.team_url);

    let auth = call(&c, "auth.test", &[]).await;
    // Later calls go to the team url `auth.test` gives, if it is Slack's (never printed).
    if let Some(url) = auth
        .as_ref()
        .and_then(|v| v["url"].as_str())
        .and_then(|u| Url::parse(u).ok())
        .filter(|u| {
            u.scheme() == "https"
                && u.host_str()
                    .is_some_and(|h| h == "slack.com" || h.ends_with(".slack.com"))
        })
    {
        c = client(&url);
    }
    let boot = call(&c, "client.userBoot", &[]).await;
    call(&c, "client.counts", &[]).await;
    if history {
        let first = boot.as_ref().and_then(|b| {
            b["channels"].as_array()?.first()?["id"]
                .as_str()
                .map(String::from)
        });
        match first {
            Some(id) => {
                call(
                    &c,
                    "conversations.history",
                    &[("channel", &id), ("limit", "1")],
                )
                .await;
            }
            None => println!("== conversations.history\nskipped: no channel in userBoot\n"),
        }
    }
    ExitCode::SUCCESS
}

/// Calls `method` and prints its shape or its error class. Returns the reply for later calls.
async fn call(c: &Client, method: &str, params: &[(&str, &str)]) -> Option<Value> {
    println!("== {method}");
    match c.raw(method, params).await {
        Ok(v) => {
            print!("{}", shape(&v));
            println!();
            Some(v)
        }
        Err(e) => {
            let class = match e {
                Error::InvalidAuth => "invalid_auth (session not valid)".to_string(),
                Error::RateLimited { .. } => "ratelimited".to_string(),
                Error::Slack { code } => format!("slack error {}", error_code(&code)),
                Error::Http(_) => "http error".to_string(),
                Error::Decode(_) => "reply is not JSON".to_string(),
                Error::Unsupported => "unsupported".to_string(),
                Error::Status(status) => format!("http status {status}"),
                Error::Stalled => "stalled".to_string(),
            };
            println!("error: {class}\n");
            None
        }
    }
}
