//! Which proxy a connection takes: the environment variables, then the system's setting, then none.

use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hyper_util::client::proxy::matcher::Matcher;
use tokio_tungstenite::tungstenite::http::Uri;
use url::Url;

use super::is_loopback;

/// How long settings once read stay in use: a change applies to connections made after this.
const FRESH: Duration = Duration::from_secs(5);

/// The proxy settings. No `Debug`: they may hold credentials.
pub(super) struct Settings {
    /// None: fixed.
    read: Option<fn() -> Option<Rules>>,
    now: Mutex<(Instant, Option<Arc<Rules>>)>,
    proxy_loopback: bool,
}

impl Settings {
    pub(super) fn system() -> Self {
        let read: fn() -> Option<Rules> = || rules(|name| std::env::var(name).ok(), os::proxy);
        Self {
            read: Some(read),
            now: Mutex::new((Instant::now(), read().map(Arc::new))),
            proxy_loopback: false,
        }
    }

    #[cfg(feature = "test-support")]
    pub(super) fn fixed(proxy: &str, bypass: &str, proxy_loopback: bool) -> Self {
        let rules = Rules::new(proxy, bypass, &[]).map(Arc::new);
        Self {
            read: None,
            now: Mutex::new((Instant::now(), rules)),
            proxy_loopback,
        }
    }

    fn rules(&self) -> Option<Arc<Rules>> {
        let mut now = self.now.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(read) = self.read
            && now.0.elapsed() >= FRESH
        {
            *now = (Instant::now(), read().map(Arc::new));
        }
        now.1.clone()
    }

    /// The proxy for a connection to `url`, with its credentials; `None` goes direct. Always
    /// `None` for anything but https: a plain request would show the proxy its content.
    pub(super) fn proxy_for(&self, url: &Url) -> Option<Url> {
        if url.scheme() != "https" || (is_loopback(url) && !self.proxy_loopback) {
            return None;
        }
        let rules = self.rules()?;
        rules.apply_to(url).then(|| rules.proxy.clone())
    }
}

/// One proxy and the hosts that skip it.
struct Rules {
    proxy: Url,
    /// Skips the hosts of `NO_PROXY` and the system's addresses.
    matcher: Matcher,
    /// The system's host names and patterns.
    exceptions: Vec<String>,
}

impl Rules {
    /// `no_proxy` as in the variable, `exceptions` as the system has them.
    fn new(proxy: &str, no_proxy: &str, exceptions: &[String]) -> Option<Self> {
        let proxy = proxy_url(proxy)?;
        let mut no_proxy = vec![no_proxy.to_owned()];
        let mut names = Vec::new();
        for entry in exceptions.iter().map(|e| e.trim()) {
            match address_range(entry) {
                Some(range) => no_proxy.push(range),
                None => names.push(entry.to_owned()),
            }
        }
        let matcher = Matcher::builder().all(proxy.as_str());
        Some(Self {
            matcher: matcher.no(no_proxy.join(",")).build(),
            proxy,
            exceptions: names,
        })
    }

    fn apply_to(&self, url: &Url) -> bool {
        let Ok(dst) = url[..url::Position::BeforePath].parse::<Uri>() else {
            return false;
        };
        let host = url.host_str().unwrap_or_default();
        self.matcher.intercept(&dst).is_some() && !self.exceptions.iter().any(|e| matches(e, host))
    }
}

/// A proxy the system's setting names, and its exceptions.
#[derive(Debug, PartialEq, Eq)]
struct OsProxy {
    proxy: String,
    exceptions: Vec<String>,
}

/// The rules in force. Everything here is https, so `HTTP_PROXY` has no part in it.
fn rules(env: impl Fn(&str) -> Option<String>, os: impl Fn() -> Option<OsProxy>) -> Option<Rules> {
    let first = |names: [&str; 2]| {
        let mut values = names.iter().filter_map(|n| env(n));
        values.find(|v| !v.trim().is_empty())
    };
    let no_proxy = first(["NO_PROXY", "no_proxy"]).unwrap_or_default();
    let from_env = [["HTTPS_PROXY", "https_proxy"], ["ALL_PROXY", "all_proxy"]]
        .into_iter()
        .filter_map(first)
        .find_map(|proxy| Rules::new(&proxy, &no_proxy, &[]));
    from_env.or_else(|| {
        let os = os()?;
        Rules::new(&os.proxy, &no_proxy, &os.exceptions)
    })
}

/// `host:port` or a URL as a proxy URL; `None` for a kind not supported.
fn proxy_url(value: &str) -> Option<Url> {
    let value = value.trim();
    let mut url = if value.contains("://") {
        Url::parse(value).ok()?
    } else {
        Url::parse(&format!("http://{value}")).ok()?
    };
    if !url.has_host() {
        return None;
    }
    match url.scheme() {
        "http" | "https" => {}
        "socks4" | "socks4a" | "socks5" | "socks5h" => {
            if url.port().is_none() {
                url.set_port(Some(1080)).ok()?;
            }
        }
        _ => return None,
    }
    Some(url)
}

/// An address, or a range in CIDR form, as `NO_PROXY` takes it: macOS writes `169.254/16` for
/// `169.254.0.0/16`. None for a host name or a pattern.
fn address_range(entry: &str) -> Option<String> {
    let (address, bits) = match entry.split_once('/') {
        Some((address, bits)) => (address, bits.parse::<u8>().ok()?),
        None => return entry.parse::<IpAddr>().is_ok().then(|| entry.to_owned()),
    };
    if address.parse::<IpAddr>().is_ok() {
        return Some(entry.to_owned());
    }
    let missing = 3_usize.checked_sub(address.matches('.').count())?;
    let address = format!("{address}{}", ".0".repeat(missing));
    address.parse::<IpAddr>().ok()?;
    Some(format!("{address}/{bits}"))
}

/// Whether `host` is `pattern`, in which a `*` stands for any text. Without one it is that host
/// alone, as macOS and Windows read their exceptions, not its subdomains too.
fn matches(pattern: &str, host: &str) -> bool {
    let (pattern, host) = (pattern.to_ascii_lowercase(), host.to_ascii_lowercase());
    let Some((start, rest)) = pattern.split_once('*') else {
        return pattern == host;
    };
    let Some(mut host) = host.strip_prefix(start) else {
        return false;
    };
    let (middle, end) = rest.rsplit_once('*').unwrap_or(("", rest));
    for part in middle.split('*') {
        match host.find(part) {
            Some(at) => host = &host[at + part.len()..],
            None => return false,
        }
    }
    host.ends_with(end)
}

/// A proxy's URL from the parts macOS gives. An IPv6 address gets its brackets.
#[cfg(any(target_os = "macos", test))]
fn proxy_address(scheme: &str, host: &str, port: Option<i32>) -> String {
    let port = port.filter(|p| *p > 0);
    let port = port.map_or(String::new(), |p| format!(":{p}"));
    if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("{scheme}://[{host}]{port}")
    } else {
        format!("{scheme}://{host}{port}")
    }
}

/// Windows' `ProxyServer` (`host:port`, or `http=host:port;https=host:port`) and
/// `ProxyOverride`. Its `socks=` means SOCKS 4 and is not used.
#[cfg(any(windows, test))]
fn windows_proxy(server: &str, bypass: &str) -> Option<OsProxy> {
    let entries = || server.split([';', ' ']).map(str::trim);
    let https = entries().find_map(|e| e.strip_prefix("https="));
    let any = || entries().find(|e| !e.is_empty() && !e.contains('='));
    Some(OsProxy {
        proxy: https.or_else(any)?.to_owned(),
        exceptions: bypass.split(';').map(str::to_owned).collect(),
    })
}

#[cfg(target_os = "macos")]
mod os {
    use system_configuration::core_foundation::array::CFArray;
    use system_configuration::core_foundation::base::{CFType, TCFType};
    use system_configuration::core_foundation::number::CFNumber;
    use system_configuration::core_foundation::string::CFString;
    use system_configuration::dynamic_store::SCDynamicStoreBuilder;

    /// The secure web proxy of the network in use, else its SOCKS proxy.
    pub(super) fn proxy() -> Option<super::OsProxy> {
        let all = SCDynamicStoreBuilder::new("rusty-slack")
            .build()?
            .get_proxies()?;
        let entry = |name: &str| all.find(CFString::new(name)).map(|v| v.clone());
        let number = |name: &str| entry(name)?.downcast::<CFNumber>()?.to_i32();
        let named = |kind: &str, scheme: &str| {
            if number(&format!("{kind}Enable")) != Some(1) {
                return None;
            }
            let host = entry(&format!("{kind}Proxy"))?.downcast::<CFString>()?;
            let host = host.to_string();
            let port = number(&format!("{kind}Port"));
            (!host.is_empty()).then(|| super::proxy_address(scheme, &host, port))
        };
        let proxy = named("HTTPS", "http").or_else(|| named("SOCKS", "socks5h"))?;
        let exceptions = entry("ExceptionsList")
            .and_then(|v| v.downcast::<CFArray>())
            .map(|list| {
                list.iter()
                    // SAFETY: a property list's array holds valid CF objects, kept alive by it.
                    .map(|item| unsafe { CFType::wrap_under_get_rule(*item) })
                    .filter_map(|item| Some(item.downcast::<CFString>()?.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        Some(super::OsProxy { proxy, exceptions })
    }
}

#[cfg(windows)]
mod os {
    /// The user's manual proxy (Settings, Network and internet, Proxy).
    pub(super) fn proxy() -> Option<super::OsProxy> {
        let settings = windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
            .ok()?;
        if settings.get_u32("ProxyEnable").unwrap_or(0) == 0 {
            return None;
        }
        let bypass = settings.get_string("ProxyOverride").unwrap_or_default();
        super::windows_proxy(&settings.get_string("ProxyServer").ok()?, &bypass)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod os {
    /// Linux has no one system setting: only the environment variables.
    pub(super) fn proxy() -> Option<super::OsProxy> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn via(rules: &Rules, host: &str) -> bool {
        rules.apply_to(&Url::parse(&format!("https://{host}")).unwrap())
    }

    fn os(proxy: &str, exceptions: &[&str]) -> Option<OsProxy> {
        Some(OsProxy {
            proxy: proxy.into(),
            exceptions: exceptions.iter().map(|e| e.to_string()).collect(),
        })
    }

    #[test]
    fn environment_goes_before_the_system_setting() {
        let env = |set: &'static [(&str, &str)]| {
            move |name: &str| {
                let hit = set.iter().find(|(n, _)| *n == name)?;
                Some(hit.1.to_owned())
            }
        };
        let system = || os("os.test:1", &["skip.test"]);
        let port = |r: Option<Rules>| r.and_then(|r| r.proxy.port());

        let both = env(&[("ALL_PROXY", "all.test:3"), ("https_proxy", "env.test:2")]);
        assert_eq!(port(rules(both, system)), Some(2));
        assert_eq!(
            port(rules(env(&[("all_proxy", "a.test:3")]), system)),
            Some(3)
        );
        // Not for https, empty, or of an unknown kind: the system's setting.
        let none = env(&[
            ("HTTP_PROXY", "plain.test:4"),
            ("HTTPS_PROXY", " "),
            ("ALL_PROXY", "ftp://x.test:5"),
        ]);
        assert_eq!(port(rules(none, system)), Some(1));
        assert!(rules(|_| None, || None).is_none());

        // The system's exceptions belong to its own proxy; NO_PROXY always counts.
        let r = rules(env(&[("NO_PROXY", "a.test")]), system).unwrap();
        assert!(!via(&r, "a.test") && !via(&r, "skip.test") && via(&r, "b.test"));
        let own = env(&[("HTTPS_PROXY", "env.test:2"), ("NO_PROXY", "a.test")]);
        let r = rules(own, system).unwrap();
        assert!(!via(&r, "a.test") && via(&r, "skip.test"));
    }

    #[test]
    fn only_https_to_other_computers_takes_the_proxy() {
        let s = Settings::fixed("proxy.test:8080", "", false);
        let proxied = |url: &str| s.proxy_for(&Url::parse(url).unwrap()).is_some();
        assert!(proxied("https://acme.slack.com/api/"));
        for direct in [
            "http://acme.slack.com/api/",
            "https://localhost:1/",
            "https://127.0.0.1:1/",
            "https://[::1]:1/",
        ] {
            assert!(!proxied(direct), "{direct}");
        }
    }

    #[test]
    fn bypass_lists_of_the_systems() {
        for (exception, direct, proxied) in [
            ("slack.com", "slack.com", "app.slack.com"),
            ("*.slack.com", "app.slack.com", "slack.com"),
            ("*.Slack.com", "a.b.slack.com", "notslack.com"),
            ("*slack.com", "notslack.com", "slack.com.test"),
            ("wss-*.slack.com", "wss-primary.slack.com", "app.slack.com"),
            ("a*b*c.test", "aXbXbc.test", "ac.test"),
            ("aba*aba", "ababa.aba", "aba"),
            ("*", "slack.com", ""),
            ("169.254/16", "169.254.3.4", "169.253.3.4"),
            ("10.0.0.0/8", "10.1.2.3", "11.1.2.3"),
            ("10.*", "10.1.2.3", "110.1.2.3"),
            ("fd00::/8", "[fd00::1]", "[fe00::1]"),
            ("::1", "[::1]", "[::2]"),
        ] {
            let r = Rules::new("p.test:1", "", &[exception.to_owned()]).unwrap();
            assert!(!via(&r, direct), "{exception}: {direct}");
            assert!(
                proxied.is_empty() || via(&r, proxied),
                "{exception}: {proxied}"
            );
        }
        // `NO_PROXY` keeps its own meaning: subdomains too.
        let r = Rules::new("p.test:1", "slack.com", &[]).unwrap();
        assert!(!via(&r, "slack.com") && !via(&r, "app.slack.com"));

        assert_eq!(
            windows_proxy("p.test:8080", "10.*;*slack.com;<local>"),
            os("p.test:8080", &["10.*", "*slack.com", "<local>"])
        );
        // `https=` names the proxy for https, not one that speaks https.
        let each = windows_proxy("http=a.test:1;https=b.test:2;socks=c.test:3", "").unwrap();
        assert_eq!(proxy_url(&each.proxy).unwrap().as_str(), "http://b.test:2/");
        assert_eq!(windows_proxy("socks=c.test:3", ""), None);
        assert_eq!(windows_proxy("", ""), None);
    }

    #[test]
    fn proxy_addresses() {
        let url = |v: &str| proxy_url(v).map(String::from);
        let mac = |host| url(&proxy_address("http", host, Some(8080))).unwrap();
        assert_eq!(mac("fd00::1"), "http://[fd00::1]:8080/");
        assert_eq!(mac("[fd00::1]"), "http://[fd00::1]:8080/");
        assert_eq!(mac("p.test"), "http://p.test:8080/");
        assert_eq!(proxy_address("socks5h", "p.test", None), "socks5h://p.test");
        assert_eq!(url("p.test:8080").unwrap(), "http://p.test:8080/");
        assert_eq!(url("socks5h://p.test").unwrap(), "socks5h://p.test:1080");
        assert_eq!(
            url("https://u:p%40s@p.test").unwrap(),
            "https://u:p%40s@p.test/"
        );
        assert_eq!(url("ftp://p.test"), None);
        assert_eq!(url(""), None);
    }
}
