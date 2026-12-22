//! Sign-in helper: a web view on Slack's sign-in page. Once signed in it writes
//! `{"teams":[{id,name,url,token,d_cookie}]}` to stdout and exits 0. Window
//! closed: exit 1, or 3 once it gave up (see `slack_auth::EXIT_*`). Nothing else goes to stdout, nothing secret to stderr. It
//! never touches the Keychain: the app saves what it prints. The web view uses
//! a non-persistent data store, so nothing Slack stores reaches the disk and
//! every sign-in starts clean. The decisions (leaving Slack's desktop handoff
//! page, the boot data fallback, giving up) live in `slack_auth::SigninFlow`.

// A release build on Windows is a GUI program (no console window); the piped stdout still works.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use serde::Deserialize;
use slack_auth::{
    Action, CLIENT_URL, EXIT_CANCELLED, EXIT_FAILED, EXIT_GAVE_UP, PageKind, SAFARI_USER_AGENT,
    SigninFlow, classify_url, follow_new_window,
};
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Window, WindowBuilder};
use wry::{NewWindowResponse, WebView, WebViewBuilder};

const SIGNIN_URL: &str = "https://app.slack.com/signin";
const POLL: Duration = Duration::from_secs(1);
/// Installs `window.__rustySlackSnapshot`, the only reader the poll calls.
/// Runs as a WebKit user script at document start in the main frame, before
/// any page script, on every new document. It keeps pristine references
/// (`Reflect.apply`, `JSON.stringify`, the `location` and `outerHTML` getters,
/// `Storage.prototype.getItem`) in a closure, and the reader is a
/// non-writable, non-configurable property. So a page that is not Slack (an
/// SSO sign-in page) cannot forge `href`, `config` or `html` by overriding
/// builtins or the reader. The reader keeps the origin checks: `config` only
/// from https `app.slack.com`, `html` only from an https `*.slack.com` page
/// at `/ssb/redirect`. It does not protect against Slack's own pages, which
/// are trusted to supply the token, nor against subframes, which it never reads.
const INSTALL_READER: &str = r#"(function () {
  var O = Object, apply = Reflect.apply, gopd = O.getOwnPropertyDescriptor,
    proto = O.getPrototypeOf, create = O.create, stringify = JSON.stringify,
    slice = String.prototype.slice, getItem = Storage.prototype.getItem;
  function getter(o, name) {
    for (; o; o = proto(o)) {
      var d = gopd(o, name);
      if (d && d.get) return d.get;
    }
    return null;
  }
  var win = window, loc = location, doc = document;
  var href = getter(loc, 'href'), protocol = getter(loc, 'protocol'),
    host = getter(loc, 'host'), pathname = getter(loc, 'pathname'),
    storage = getter(win, 'localStorage'), root = getter(doc, 'documentElement'),
    outer = getter(Element.prototype, 'outerHTML');
  function read() {
    var h = apply(host, loc, []), p = apply(pathname, loc, []);
    var https = apply(protocol, loc, []) === 'https:';
    var out = create(null);
    out.href = apply(href, loc, []);
    out.config = null;
    out.html = null;
    if (https && h === 'app.slack.com') {
      try { out.config = apply(getItem, apply(storage, win, []), ['localConfig_v2']); } catch (e) {}
    }
    if (https && h.length > 10 && apply(slice, h, [-10]) === '.slack.com'
      && (p === '/ssb/redirect' || apply(slice, p, [0, 14]) === '/ssb/redirect/')) {
      var r = apply(root, doc, []);
      out.html = r ? apply(outer, r, []) : null;
    }
    return apply(stringify, null, [out]);
  }
  O.defineProperty(win, '__rustySlackSnapshot',
    { value: read, writable: false, configurable: false, enumerable: false });
})();"#;
/// What the page knows, as a JSON string. No `webview.url()`: wry panics while
/// the view has no URL (a failed first load).
const READ_PAGE: &str = "window.__rustySlackSnapshot()";
const ERROR_PAGE: &str = "<!doctype html><meta charset=utf-8><body style=\"font: 15px -apple-system, system-ui, sans-serif; padding: 32px\"><p>Sign-in did not finish. Close this window and try again.</p></body>";

/// One reading of [`READ_PAGE`].
#[derive(Deserialize)]
struct Snapshot {
    href: String,
    config: Option<String>,
    html: Option<String>,
}

fn main() {
    // User event: a url a page asked to open in a new window, to load in this view.
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Sign in to Slack")
        .with_inner_size(LogicalSize::new(480.0, 720.0))
        .build(&event_loop)
        .unwrap_or_else(|e| fail(&format!("cannot open window: {e}")));
    let builder = WebViewBuilder::new()
        .with_url(SIGNIN_URL)
        .with_user_agent(SAFARI_USER_AGENT)
        .with_initialization_script(INSTALL_READER)
        // Non-persistent store on every platform (macOS WKWebsiteDataStore.nonPersistentDataStore,
        // WebView2 InPrivate, an ephemeral WebKitGTK context); `cookies()` reads the same store.
        .with_incognito(true)
        // Slack's handoff page opens `slack://` for the desktop app: stay in the view.
        .with_navigation_handler(|url| classify_url(&url) != PageKind::DesktopHandoff)
        // The workspace picker opens the chosen workspace in a new window (`target=_blank`).
        // There is one view, so a Slack page is loaded here; anything else is dropped.
        .with_new_window_req_handler(move |url, _| {
            if follow_new_window(&url) {
                let _ = proxy.send_event(url);
            }
            NewWindowResponse::Deny
        });
    let webview = build_webview(builder, &window)
        .unwrap_or_else(|e| fail(&format!("cannot open web view: {e}")));

    // Filled by the script callback; read on the next tick.
    let snapshot: Arc<Mutex<Option<Snapshot>>> = Arc::default();
    let mut flow = SigninFlow::new();

    event_loop.run(move |event, _, control_flow| match event {
        Event::NewEvents(StartCause::Init | StartCause::ResumeTimeReached { .. }) => {
            poll(&webview, &snapshot, &mut flow);
            *control_flow = ControlFlow::WaitUntil(Instant::now() + POLL);
        }
        Event::UserEvent(url) => {
            let _ = webview.load_url(&url);
        }
        Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } => std::process::exit(if flow.gave_up() {
            EXIT_GAVE_UP
        } else {
            EXIT_CANCELLED
        }),
        _ => {}
    });
}

/// macOS and Windows: the web view fills the window.
#[cfg(not(target_os = "linux"))]
fn build_webview<'a>(builder: WebViewBuilder<'a>, window: &'a Window) -> wry::Result<WebView> {
    builder.build(window)
}

/// Linux: `build` supports X11 only, so the web view goes in the window's GTK box
/// (X11 and Wayland). tao initialises GTK and drives its loop.
#[cfg(target_os = "linux")]
fn build_webview<'a>(builder: WebViewBuilder<'a>, window: &'a Window) -> wry::Result<WebView> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;
    let Some(vbox) = window.default_vbox() else {
        fail("window has no GTK box");
    };
    builder.build_gtk(vbox)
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
    std::process::exit(EXIT_FAILED);
}
