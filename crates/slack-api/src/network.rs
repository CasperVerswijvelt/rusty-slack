//! How everything here reaches the internet: the one place that decides the proxy and the
//! trusted certificates, for the HTTP clients and the realtime socket alike.
//!
//! A proxy only ever sees `CONNECT host:port`: only https and wss go through one, and the `User-Agent`
//! is added per request, since reqwest repeats a client-wide one in the CONNECT.

mod settings;

use std::error::Error as StdError;
use std::fmt;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::connect::proxy::{SocksV4, SocksV5, Tunnel};
use hyper_util::client::proxy::matcher::{Intercept, Matcher};
use hyper_util::rt::TokioIo;
use reqwest::header::{HeaderValue, USER_AGENT};
use reqwest::{RequestBuilder, redirect};
use rustls::pki_types::CertificateDer;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::tungstenite;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::{StatusCode, Uri};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};
use tower_service::Service;
use url::{Host, Url};

use settings::Settings;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a proxy did not let a connection through. Never says which proxy, nor its credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProxyError {
    /// 407: it wants a name and password, or refused the ones it got.
    #[error("the network proxy asks for a sign-in")]
    AuthRequired,
    #[error("the network proxy refused the connection")]
    Refused,
    #[error("the network proxy could not be reached")]
    Unreachable,
}

impl ProxyError {
    /// The proxy's part in a failed connection. The error itself must then be dropped: its
    /// `Debug` holds the proxy's address. The types are private to hyper-util and reqwest, so
    /// this goes by their texts (pinned by `tests/network.rs`).
    pub(crate) fn find(e: &(dyn StdError + 'static)) -> Option<Self> {
        let mut next = Some(e);
        while let Some(e) = next {
            match e.to_string().as_str() {
                "tunnel error: proxy authorization required" => return Some(Self::AuthRequired),
                "tunnel error: failed to create underlying connection"
                | "tunnel error: io error establishing tunnel"
                | "error connecting to socks proxy"
                | "error resolving for socks proxy" => return Some(Self::Unreachable),
                text if text.starts_with("tunnel error: ") => return Some(Self::Refused),
                _ => next = e.source(),
            }
        }
        None
    }
}

/// The proxy settings and trusted certificates connections use. Cheap to clone.
#[derive(Clone)]
pub struct Network {
    /// None: always direct.
    settings: Option<Arc<Settings>>,
    tls: Arc<rustls::ClientConfig>,
}

impl fmt::Debug for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Network").finish_non_exhaustive()
    }
}

impl Network {
    /// The computer's own: proxy from the environment variables, else the system's setting,
    /// and the system's certificates besides the bundled ones. The first call reads the
    /// certificates, which takes tens of ms: never make it on the UI thread.
    pub fn system() -> Self {
        static SYSTEM: LazyLock<Network> = LazyLock::new(|| Network {
            settings: Some(Arc::new(Settings::system())),
            tls: tls_config(bundled_roots(), os_store()),
        });
        SYSTEM.clone()
    }

    /// No proxy and only the bundled certificates: for local test servers.
    pub fn direct() -> Self {
        static DIRECT: LazyLock<Network> = LazyLock::new(|| Network {
            settings: None,
            tls: tls_config(bundled_roots(), Vec::new()),
        });
        DIRECT.clone()
    }

    /// `direct` for a loopback server, else `system`.
    pub(crate) fn for_host(loopback: bool) -> Self {
        if loopback {
            Self::direct()
        } else {
            Self::system()
        }
    }

    /// Test seam: fixed settings instead of the computer's.
    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn fixed(net: FixedNetwork) -> Self {
        let mut roots = bundled_roots();
        roots.add_parsable_certificates(net.bundled);
        Self {
            settings: Some(Arc::new(Settings::fixed(
                &net.proxy,
                &net.bypass,
                net.proxy_loopback,
            ))),
            tls: tls_config(roots, net.os_store),
        }
    }

    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn tls(&self) -> Arc<rustls::ClientConfig> {
        self.tls.clone()
    }

    /// An HTTP client that follows no redirect, https only unless `loopback`.
    ///
    /// # Panics
    /// If `user_agent` is not a valid header value.
    pub(crate) fn http(
        &self,
        user_agent: &str,
        loopback: bool,
        more: impl FnOnce(reqwest::ClientBuilder) -> reqwest::ClientBuilder,
    ) -> Http {
        let mut tls = (*self.tls).clone();
        tls.alpn_protocols = vec![b"http/1.1".to_vec()];
        let builder = reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .redirect(redirect::Policy::none())
            .https_only(!loopback)
            .connect_timeout(CONNECT_TIMEOUT);
        let builder = match self.settings.clone() {
            Some(s) => builder.proxy(reqwest::Proxy::custom(move |url| s.proxy_for(url))),
            None => builder.no_proxy(),
        };
        Http {
            client: more(builder).build().expect("HTTP client"),
            user_agent: Some(HeaderValue::from_str(user_agent).expect("user agent is a header")),
        }
    }

    /// Opens a WebSocket. TLS (for wss) is verified against the request's host, inside the
    /// proxy's tunnel if there is one. No time limit of its own.
    pub async fn open_socket(&self, request: Request) -> Result<Socket, SocketError> {
        let stream = self.dial(request.uri()).await?;
        let tls = Connector::Rustls(self.tls.clone());
        let opened =
            tokio_tungstenite::client_async_tls_with_config(request, stream, None, Some(tls));
        match opened.await {
            Ok((socket, _)) => Ok(socket),
            Err(tungstenite::Error::Http(r))
                if matches!(r.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) =>
            {
                Err(SocketError::Auth)
            }
            Err(_) => Err(SocketError::Failed),
        }
    }

    async fn dial(&self, uri: &Uri) -> Result<Box<dyn Stream>, SocketError> {
        let host = uri.host().ok_or(SocketError::Failed)?;
        // As https (http for ws), with only host and port: nothing else of the URL goes on.
        let (scheme, port) = match uri.scheme_str() {
            Some("wss") => ("https", 443),
            _ => ("http", 80),
        };
        let port = uri.port_u16().unwrap_or(port);
        let url =
            Url::parse(&format!("{scheme}://{host}:{port}/")).map_err(|_| SocketError::Failed)?;
        let dst: Uri = format!("{scheme}://{host}:{port}/")
            .parse()
            .map_err(|_| SocketError::Failed)?;

        let mut tcp = HttpConnector::new();
        tcp.enforce_http(false);
        tcp.set_nodelay(true);
        tcp.set_connect_timeout(Some(CONNECT_TIMEOUT));

        let proxy = self.settings.as_ref().and_then(|s| s.proxy_for(&url));
        let Some(proxy) = proxy.and_then(|p| intercept(&p, &dst)) else {
            let tcp = tcp.call(dst).await.map_err(|_| SocketError::Failed)?;
            return Ok(Box::new(tcp.into_inner()));
        };
        let at = proxy.uri().clone();
        let unreachable = SocketError::Proxy(ProxyError::Unreachable);
        let auth = proxy.raw_auth().map(|(u, p)| (u.to_owned(), p.to_owned()));
        match at.scheme_str() {
            Some(s @ ("socks5" | "socks5h")) => {
                let mut socks = SocksV5::new(at.clone(), tcp).local_dns(s == "socks5");
                if let Some((user, pass)) = auth {
                    socks = socks.with_auth(user, pass);
                }
                let tcp = socks.call(dst).await.map_err(|_| unreachable)?;
                Ok(Box::new(tcp.into_inner()))
            }
            Some(s @ ("socks4" | "socks4a")) => {
                let mut socks = SocksV4::new(at.clone(), tcp).local_dns(s == "socks4");
                let tcp = socks.call(dst).await.map_err(|_| unreachable)?;
                Ok(Box::new(tcp.into_inner()))
            }
            // An https proxy gets TLS of its own around the tunnel.
            _ => {
                let https = hyper_rustls::HttpsConnector::from((tcp, self.tls.clone()));
                let mut tunnel = Tunnel::new(at, https);
                if let Some(auth) = proxy.basic_auth() {
                    tunnel = tunnel.with_auth(auth.clone());
                }
                let stream = tunnel.call(dst).await.map_err(|e| {
                    SocketError::Proxy(ProxyError::find(&e).unwrap_or(ProxyError::Refused))
                })?;
                Ok(Box::new(TokioIo::new(stream)))
            }
        }
    }
}

/// `proxy` split into address and credentials, as reqwest does it.
fn intercept(proxy: &Url, dst: &Uri) -> Option<Intercept> {
    Matcher::builder()
        .all(proxy.as_str())
        .build()
        .intercept(dst)
}

/// An open WebSocket from [`Network::open_socket`].
pub type Socket = WebSocketStream<MaybeTlsStream<Box<dyn Stream>>>;

#[doc(hidden)]
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// A WebSocket that did not open. Carries nothing of the underlying error, which may hold the
/// URL with the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SocketError {
    #[error("the session was refused")]
    Auth,
    #[error(transparent)]
    Proxy(#[from] ProxyError),
    #[error("could not connect")]
    Failed,
}

/// An HTTP client and the `User-Agent` its requests carry.
#[derive(Clone)]
pub(crate) struct Http {
    client: reqwest::Client,
    user_agent: Option<HeaderValue>,
}

impl Http {
    /// A client as it is (test seams).
    #[cfg(feature = "test-support")]
    pub(crate) fn plain(client: reqwest::Client) -> Self {
        Self {
            client,
            user_agent: None,
        }
    }

    pub(crate) fn get(&self, url: Url) -> RequestBuilder {
        self.tagged(self.client.get(url))
    }

    pub(crate) fn post(&self, url: Url) -> RequestBuilder {
        self.tagged(self.client.post(url))
    }

    fn tagged(&self, request: RequestBuilder) -> RequestBuilder {
        match &self.user_agent {
            Some(ua) => request.header(USER_AGENT, ua.clone()),
            None => request,
        }
    }
}

/// What a test connects with instead of the computer's settings.
#[cfg(feature = "test-support")]
#[doc(hidden)]
#[derive(Default)]
pub struct FixedNetwork {
    /// As in `HTTPS_PROXY`; empty for none.
    pub proxy: String,
    /// As in `NO_PROXY`.
    pub bypass: String,
    /// Send loopback servers through the proxy too.
    pub proxy_loopback: bool,
    /// DER certificates trusted like the bundled ones.
    pub bundled: Vec<CertificateDer<'static>>,
    /// What the system's store gave.
    pub os_store: Vec<CertificateDer<'static>>,
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(d)) => d == "localhost" || d.ends_with(".localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

fn bundled_roots() -> rustls::RootCertStore {
    rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())
}

/// The certificates the system trusts. None, or those that could be read, when its store has a
/// problem: the bundled ones stay. On Windows the crate panics on an odd certificate.
fn os_store() -> Vec<CertificateDer<'static>> {
    std::panic::catch_unwind(rustls_native_certs::load_native_certs)
        .map(|store| store.certs)
        .unwrap_or_default()
}

/// The TLS client config: the ring provider, trusting `roots` and what can be read of `os_store`.
fn tls_config(
    mut roots: rustls::RootCertStore,
    os_store: Vec<CertificateDer<'static>>,
) -> Arc<rustls::ClientConfig> {
    roots.add_parsable_certificates(os_store);
    // rustls 0.23.48 deprecates ring for lacking post-quantum key exchange.
    // ring stays the provider: no aws-lc-rs.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
}
