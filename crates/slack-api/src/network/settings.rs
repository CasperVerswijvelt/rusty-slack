//! Which proxy a connection takes: the environment variables, then the system's setting, then none.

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
        let rules = Rules::new(proxy, bypass).map(Arc::new);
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
        let dst: Uri = url[..url::Position::BeforePath].parse().ok()?;
        let rules = self.rules()?;
        rules.matcher.intercept(&dst)?;
        Some(rules.proxy.clone())
    }
}

/// One proxy and the hosts that skip it.
struct Rules {
    proxy: Url,
    matcher: Matcher,
}

impl Rules {
    fn new(proxy: &str, bypass: &str) -> Option<Self> {
        let proxy = proxy_url(proxy)?;
        let matcher = Matcher::builder().all(proxy.as_str()).no(bypass).build();
        Some(Self { proxy, matcher })
    }
}

/// A proxy the system's setting names, and its bypass list in the form of `NO_PROXY`.
#[derive(Debug, PartialEq, Eq)]
struct OsProxy {
    proxy: String,
    bypass: String,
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
        .find_map(|proxy| Rules::new(&proxy, &no_proxy));
    from_env.or_else(|| {
        let os = os()?;
        Rules::new(&os.proxy, &format!("{no_proxy},{}", os.bypass))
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

/// A system's bypass list as `NO_PROXY` text: `*.corp` and `*corp` become `.corp` and `corp`,
/// address ranges with a `*` or a short CIDR (`169.254/16`) become full ones. A pattern with
/// another `*` in it matches nothing.
#[cfg(any(target_os = "macos", windows, test))]
fn bypass_list<'a>(entries: impl IntoIterator<Item = &'a str>) -> String {
    let entries = entries.into_iter().map(|entry| {
        let entry = entry.trim();
        address_range(entry).unwrap_or_else(|| match entry.strip_prefix('*') {
            Some(rest) if !rest.is_empty() => rest.to_owned(),
            _ => entry.to_owned(),
        })
    });
    entries.collect::<Vec<_>>().join(",")
}

/// `10.*` and `10/8` as `10.0.0.0/8`.
#[cfg(any(target_os = "macos", windows, test))]
fn address_range(entry: &str) -> Option<String> {
    let (address, bits) = match entry.split_once('/') {
        Some((a, bits)) => (a, Some(bits.parse::<u8>().ok()?)),
        None => (entry, None),
    };
    let fixed: Vec<&str> = address.split('.').take_while(|p| *p != "*").collect();
    let parts = address.split('.').count();
    let wild = parts > fixed.len();
    let all_wild = address.split('.').skip(fixed.len()).all(|p| p == "*");
    if fixed.is_empty() || parts > 4 || !all_wild || (bits.is_none() && !wild) {
        return None;
    }
    let mut octets = [0u8; 4];
    for (octet, part) in octets.iter_mut().zip(&fixed) {
        *octet = part.parse().ok()?;
    }
    let bits = bits.unwrap_or(fixed.len() as u8 * 8);
    let [a, b, c, d] = octets;
    Some(format!("{a}.{b}.{c}.{d}/{bits}"))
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
        bypass: bypass_list(bypass.split(';')),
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
            let port = port
                .filter(|p| *p > 0)
                .map_or(String::new(), |p| format!(":{p}"));
            (!host.is_empty()).then(|| format!("{scheme}://{host}{port}"))
        };
        let proxy = named("HTTPS", "http").or_else(|| named("SOCKS", "socks5h"))?;
        let exceptions: Vec<String> = entry("ExceptionsList")
            .and_then(|v| v.downcast::<CFArray>())
            .map(|list| {
                list.iter()
                    // SAFETY: a property list's array holds valid CF objects, kept alive by it.
                    .map(|item| unsafe { CFType::wrap_under_get_rule(*item) })
                    .filter_map(|item| Some(item.downcast::<CFString>()?.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        Some(super::OsProxy {
            proxy,
            bypass: super::bypass_list(exceptions.iter().map(String::as_str)),
        })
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
        let dst = format!("https://{host}").parse().unwrap();
        rules.matcher.intercept(&dst).is_some()
    }

    fn os(proxy: &str, bypass: &str) -> Option<OsProxy> {
        Some(OsProxy {
            proxy: proxy.into(),
            bypass: bypass.into(),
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
        let system = || os("os.test:1", "skip.test");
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
        let mac = ["*.local", "169.254/16", "10.0.0.0/8", "files.slack.com"];
        let list = bypass_list(mac);
        assert_eq!(list, ".local,169.254.0.0/16,10.0.0.0/8,files.slack.com");
        let r = Rules::new("p.test:1", &list).unwrap();
        assert!(!via(&r, "printer.local") && !via(&r, "files.slack.com"));
        assert!(!via(&r, "169.254.3.4") && via(&r, "169.253.3.4") && via(&r, "slack.com"));

        assert_eq!(
            windows_proxy("p.test:8080", "10.*;*slack.com;<local>"),
            os("p.test:8080", "10.0.0.0/8,slack.com,<local>")
        );
        // `https=` names the proxy for https, not one that speaks https.
        let each = windows_proxy("http=a.test:1;https=b.test:2;socks=c.test:3", "").unwrap();
        assert_eq!(proxy_url(&each.proxy).unwrap().as_str(), "http://b.test:2/");
        assert_eq!(windows_proxy("socks=c.test:3", ""), None);
        assert_eq!(windows_proxy("", ""), None);
    }

    #[test]
    fn proxy_addresses() {
        let url = |v| proxy_url(v).map(String::from);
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
