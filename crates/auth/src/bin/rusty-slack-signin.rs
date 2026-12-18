//! Sign-in helper: a web view on Slack's sign-in page. Once signed in it writes
//! `{"teams":[{id,name,url,token,d_cookie}]}` to stdout and exits 0. Window
//! closed: exit 1. Nothing else goes to stdout, nothing secret to stderr. It
//! never touches the Keychain: the app saves what it prints. The web view uses
//! a non-persistent data store, so nothing Slack stores reaches the disk and
//! every sign-in starts clean.

use slack_auth::{HelperOutput, SAFARI_USER_AGENT};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use url::Url;
use wry::{WebView, WebViewBuilder};

const SIGNIN_URL: &str = "https://app.slack.com/signin";
const POLL: Duration = Duration::from_secs(1);
const SLACK_APP_HOST: &str = "app.slack.com";
/// The page checks its own origin too, in case it navigated since `url()`.
const READ_LOCAL_CONFIG: &str = "location.protocol === 'https:' && location.host === 'app.slack.com' ? localStorage.getItem('localConfig_v2') : null";

fn main() {
    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Sign in to Slack")
        .with_inner_size(LogicalSize::new(480.0, 720.0))
        .build(&event_loop)
        .unwrap_or_else(|e| fail(&format!("cannot open window: {e}")));
    let webview = WebViewBuilder::new()
        .with_url(SIGNIN_URL)
        .with_user_agent(SAFARI_USER_AGENT)
        // macOS: WKWebsiteDataStore.nonPersistentDataStore; `cookies()` reads the same store.
        .with_incognito(true)
        .build(&window)
        .unwrap_or_else(|e| fail(&format!("cannot open web view: {e}")));

    // Filled by the script callback; read on the next tick.
    let local_config: Arc<Mutex<Option<String>>> = Arc::default();

    event_loop.run(move |event, _, control_flow| match event {
        Event::NewEvents(StartCause::Init) => {
            // No poll yet: wry's `url()` panics while the view has no URL.
            *control_flow = ControlFlow::WaitUntil(Instant::now() + POLL);
        }
        Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
            poll(&webview, &local_config);
            *control_flow = ControlFlow::WaitUntil(Instant::now() + POLL);
        }
        Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } => std::process::exit(1),
        _ => {}
    });
}

fn poll(webview: &WebView, local_config: &Arc<Mutex<Option<String>>>) {
    let captured = local_config.lock().unwrap().clone();
    if let (Some(config), Some(d)) = (captured, d_cookie(webview))
        && let Some(output) = HelperOutput::from_capture(&config, &d)
    {
        let mut stdout = std::io::stdout().lock();
        if writeln!(stdout, "{}", output.to_json())
            .and_then(|()| stdout.flush())
            .is_err()
        {
            fail("cannot write to stdout");
        }
        std::process::exit(0);
    }

    if !on_slack_app(webview) {
        return;
    }
    let slot = Arc::clone(local_config);
    let _ = webview.evaluate_script_with_callback(READ_LOCAL_CONFIG, move |result| {
        // The result is JSON: a string when the entry exists, else null or empty.
        if let Ok(serde_json::Value::String(config)) = serde_json::from_str(&result) {
            *slot.lock().unwrap() = Some(config);
        }
    });
}

/// Only Slack's own app page may supply `localConfig_v2`.
fn on_slack_app(webview: &WebView) -> bool {
    webview
        .url()
        .ok()
        .and_then(|u| Url::parse(&u).ok())
        .is_some_and(|u| u.scheme() == "https" && u.host_str() == Some(SLACK_APP_HOST))
}

/// Slack's `d` session cookie (HttpOnly, domain `.slack.com`). `cookies()`
/// rather than `cookies_for_url`: the latter matches the cookie domain exactly,
/// so `app.slack.com` would miss a `.slack.com` cookie.
fn d_cookie(webview: &WebView) -> Option<String> {
    let cookies = webview.cookies().ok()?;
    cookies
        .iter()
        .find(|c| {
            c.name() == "d"
                && !c.value().is_empty()
                && c.domain()
                    .is_some_and(|d| d == "slack.com" || d.ends_with(".slack.com"))
        })
        .map(|c| c.value().to_owned())
}

fn fail(message: &str) -> ! {
    eprintln!("rusty-slack-signin: {message}");
    std::process::exit(2);
}
