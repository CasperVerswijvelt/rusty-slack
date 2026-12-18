//! Sign-in helper: a web view on Slack's sign-in page. Once signed in it writes
//! `{"teams":[{id,name,url,token,d_cookie}]}` to stdout and exits 0. Window
//! closed: exit 1. Nothing else goes to stdout, nothing secret to stderr. It
//! never touches the Keychain: the app saves what it prints. The web view uses
//! a non-persistent data store, so nothing Slack stores reaches the disk and
//! every sign-in starts clean. The decisions (leaving Slack's desktop handoff
//! page, the boot data fallback, giving up) live in `slack_auth::SigninFlow`.

use serde::Deserialize;
use slack_auth::{Action, CLIENT_URL, PageKind, SAFARI_USER_AGENT, SigninFlow, classify_url};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::{WebView, WebViewBuilder};

const SIGNIN_URL: &str = "https://app.slack.com/signin";
const POLL: Duration = Duration::from_secs(1);
/// What the page knows, as a JSON string. Only Slack's own app page may supply
/// `localConfig_v2` and only an https Slack handoff page its HTML (boot data):
/// the page checks its own origin. No `webview.url()`: wry panics while the
/// view has no URL (a failed first load).
const READ_PAGE: &str = "(function () {
  var https = location.protocol === 'https:', host = location.host;
  return JSON.stringify({
    href: location.href,
    config: https && host === 'app.slack.com' ? localStorage.getItem('localConfig_v2') : null,
    html: https && host.endsWith('.slack.com') && location.pathname.indexOf('/ssb/redirect') === 0
      ? document.documentElement.outerHTML : null
  });
})()";
const ERROR_PAGE: &str = "<!doctype html><meta charset=utf-8><body style=\"font: 15px -apple-system, sans-serif; padding: 32px\"><p>Sign-in did not finish. Close this window and try again.</p></body>";

/// One reading of [`READ_PAGE`].
#[derive(Deserialize)]
struct Snapshot {
    href: String,
    config: Option<String>,
    html: Option<String>,
}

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
        // Slack's handoff page opens `slack://` for the desktop app: stay in the view.
        .with_navigation_handler(|url| classify_url(&url) != PageKind::DesktopHandoff)
        .build(&window)
        .unwrap_or_else(|e| fail(&format!("cannot open web view: {e}")));

    // Filled by the script callback; read on the next tick.
    let snapshot: Arc<Mutex<Option<Snapshot>>> = Arc::default();
    let mut flow = SigninFlow::new();

    event_loop.run(move |event, _, control_flow| match event {
        Event::NewEvents(StartCause::Init | StartCause::ResumeTimeReached { .. }) => {
            poll(&webview, &snapshot, &mut flow);
            *control_flow = ControlFlow::WaitUntil(Instant::now() + POLL);
        }
        Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } => std::process::exit(1),
        _ => {}
    });
}

fn poll(webview: &WebView, snapshot: &Arc<Mutex<Option<Snapshot>>>, flow: &mut SigninFlow) {
    let now = Instant::now();
    if let Some(d) = d_cookie(webview) {
        flow.cookie_seen(now, &d);
    }
    if let Some(page) = snapshot.lock().unwrap().take() {
        if let Some(config) = &page.config {
            flow.local_config_seen(config);
        }
        if let Some(html) = &page.html {
            flow.boot_html_seen(&page.href, html);
        }
        flow.page_seen(&page.href);
    }

    match flow.next(now) {
        Action::Emit(output) => {
            let mut stdout = std::io::stdout().lock();
            if writeln!(stdout, "{}", output.to_json())
                .and_then(|()| stdout.flush())
                .is_err()
            {
                fail("cannot write to stdout");
            }
            std::process::exit(0);
        }
        Action::GiveUp => {
            eprintln!("rusty-slack-signin: no session token within a minute of sign-in");
            let _ = webview.load_html(ERROR_PAGE);
            return;
        }
        Action::NavigateToClient => {
            let _ = webview.load_url(CLIENT_URL);
            return;
        }
        Action::Wait => {}
    }

    let slot = Arc::clone(snapshot);
    let _ = webview.evaluate_script_with_callback(READ_PAGE, move |result| {
        // The result is JSON: the string READ_PAGE returns, itself JSON.
        if let Ok(serde_json::Value::String(json)) = serde_json::from_str(&result)
            && let Ok(page) = serde_json::from_str::<Snapshot>(&json)
        {
            *slot.lock().unwrap() = Some(page);
        }
    });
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
