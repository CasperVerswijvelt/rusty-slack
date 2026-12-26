//! Proxies and certificates, for the HTTP clients and the realtime socket. A local proxy and
//! local TLS servers with certificates made here: no network, no system settings, no key store.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::SinkExt;
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use slack_api::{
    Client, Error, FixedNetwork, GatewayConfig, GatewayEvent, Network, ProxyError, Session,
    SocketError, connect_on,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use url::Url;

const TOKEN: &str = "xoxc-1111-2222-test-token";
const COOKIE: &str = "xoxd-test-cookie-value";
const UA: &str = "rusty-slack-test/1.0";
const HOST: &str = "acme.slack.test";
/// Upper bound for anything a test waits on.
const WAIT: Duration = Duration::from_secs(30);

/// A certificate authority of this test.
struct Authority {
    issuer: Issuer<'static, KeyPair>,
    cert: CertificateDer<'static>,
}

impl Authority {
    fn new() -> Self {
        let mut params = CertificateParams::new(Vec::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let key = KeyPair::generate().unwrap();
        let cert = params.self_signed(&key).unwrap().der().clone();
        let issuer = Issuer::new(params, key);
        Self { issuer, cert }
    }

    /// A TLS server's side for `host`.
    fn acceptor(&self, host: &str) -> TlsAcceptor {
        let key = KeyPair::generate().unwrap();
        let params = CertificateParams::new(vec![host.to_owned()]).unwrap();
        let cert = params.signed_by(&key, &self.issuer).unwrap().der().clone();
        #[allow(deprecated)] // rustls deprecates ring for lacking post-quantum key exchange.
        let ring = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(ring)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert],
                PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
            )
            .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }

    /// Answers every request with `auth.test`'s reply; keeps what it was sent.
    async fn api(&self, host: &str) -> (SocketAddr, Seen) {
        let (listener, addr) = listen().await;
        let (tls, seen) = (self.acceptor(host), Seen::default());
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let (tls, log) = (tls.clone(), log.clone());
                tokio::spawn(async move {
                    let Ok(mut stream) = tls.accept(tcp).await else {
                        return;
                    };
                    log.add(&head(&mut stream).await);
                    let body = r#"{"ok":true,"url":"https://acme.slack.test/","team":"Acme",
                        "user":"bo","team_id":"T1","user_id":"U1"}"#;
                    let reply = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        (addr, seen)
    }

    /// A gateway that says hello to every socket.
    async fn gateway(&self, host: &str) -> SocketAddr {
        let (listener, addr) = listen().await;
        let tls = self.acceptor(host);
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let tls = tls.clone();
                tokio::spawn(async move {
                    let Ok(stream) = tls.accept(tcp).await else {
                        return;
                    };
                    let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
                        return;
                    };
                    let _ = ws.send(Frame::text(r#"{"type":"hello"}"#)).await;
                    std::future::pending::<()>().await;
                });
            }
        });
        addr
    }
}

async fn listen() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

/// Bytes up to the first empty line.
async fn head(stream: &mut (impl AsyncReadExt + Unpin)) -> Vec<u8> {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        match stream.read_u8().await {
            Ok(b) => bytes.push(b),
            Err(_) => break,
        }
    }
    bytes
}

#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<Vec<u8>>>>);

impl Seen {
    fn add(&self, bytes: &[u8]) {
        self.0.lock().unwrap().push(bytes.to_vec());
    }

    fn all(&self) -> Vec<String> {
        let seen = self.0.lock().unwrap();
        seen.iter()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .collect()
    }
}

/// A proxy that sends every tunnel to one server, whatever its name.
struct Proxy {
    addr: SocketAddr,
    /// What each connection asked for: the CONNECT, or the host over SOCKS.
    asked: Seen,
    /// Everything clients sent through the tunnels.
    passed: Seen,
}

impl Proxy {
    /// `refuse`: the status line instead of a tunnel.
    async fn start(to: SocketAddr, refuse: Option<&'static str>) -> Self {
        let (listener, addr) = listen().await;
        let (asked, passed) = (Seen::default(), Seen::default());
        let logs = (asked.clone(), passed.clone());
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let (asked, passed) = logs.clone();
                tokio::spawn(serve(tcp, to, refuse, asked, passed));
            }
        });
        Self {
            addr,
            asked,
            passed,
        }
    }
}

async fn serve(
    mut client: TcpStream,
    to: SocketAddr,
    refuse: Option<&str>,
    asked: Seen,
    passed: Seen,
) -> std::io::Result<()> {
    let mut first = [0];
    client.peek(&mut first).await?;
    if first == [5] {
        asked.add(&socks_host(&mut client).await?);
    } else {
        asked.add(&head(&mut client).await);
        let line = refuse.unwrap_or("200 Connection established");
        let reply = format!("HTTP/1.1 {line}\r\n\r\n");
        client.write_all(reply.as_bytes()).await?;
        if refuse.is_some() {
            return client.shutdown().await;
        }
    }
    let (mut from_server, mut to_server) = TcpStream::connect(to).await?.into_split();
    let (mut from_client, mut to_client) = client.into_split();
    tokio::spawn(async move { tokio::io::copy(&mut from_server, &mut to_client).await });
    let mut buf = [0; 4096];
    loop {
        let n = from_client.read(&mut buf).await?;
        if n == 0 {
            return to_server.shutdown().await;
        }
        passed.add(&buf[..n]);
        to_server.write_all(&buf[..n]).await?;
    }
}

/// The SOCKS 5 steps without a sign-in; the host name asked for.
async fn socks_host(client: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut hello = [0; 2];
    client.read_exact(&mut hello).await?;
    client.read_exact(&mut vec![0; hello[1].into()]).await?;
    client.write_all(&[5, 0]).await?;
    let mut ask = [0; 5];
    client.read_exact(&mut ask).await?;
    assert_eq!(ask[..4], [5, 1, 0, 3], "CONNECT to a host name");
    let mut host = vec![0; ask[4].into()];
    client.read_exact(&mut host).await?;
    client.read_u16().await?;
    client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
    Ok(host)
}

fn client(network: &Network, host: &str, port: u16) -> Client {
    let base = Url::parse(&format!("https://{host}:{port}/api/")).unwrap();
    Client::on(network, Session::new(TOKEN, COOKIE), base, UA)
}

/// The gateway's first event.
async fn gateway_event(network: &Network, host: &str, port: u16) -> GatewayEvent {
    let mut config = GatewayConfig::new("T1");
    config.base = Url::parse(&format!("wss://{host}:{port}/")).unwrap();
    let session = Session::new(TOKEN, COOKIE);
    let mut gateway = connect_on(network.clone(), session, config, UA);
    let event = tokio::time::timeout(WAIT, gateway.next()).await;
    event.expect("a gateway event").expect("a running gateway")
}

async fn socket_error(network: &Network, host: &str, port: u16) -> SocketError {
    let request = format!("wss://{host}:{port}/?token={TOKEN}");
    let request = request.into_client_request().unwrap();
    match network.open_socket(request).await {
        Ok(_) => panic!("the socket opened"),
        Err(e) => e,
    }
}

fn through(proxy: SocketAddr, authority: &Authority) -> FixedNetwork {
    FixedNetwork {
        proxy: format!("http://{proxy}"),
        os_store: vec![authority.cert.clone()],
        ..FixedNetwork::default()
    }
}

fn assert_no_secret(what: &str, text: &str) {
    for secret in [TOKEN, COOKIE, UA, "hunter2", "aHVudGVyMg", "Basic "] {
        assert!(!text.contains(secret), "{what} holds {secret}: {text}");
    }
}

#[tokio::test]
async fn api_and_gateway_go_through_the_proxy_which_sees_only_connect() {
    let ca = Authority::new();
    let (api, seen) = ca.api(HOST).await;
    let proxy = Proxy::start(api, None).await;
    let network = Network::fixed(through(proxy.addr, &ca));
    client(&network, HOST, 443).auth_test().await.unwrap();
    // The server, unlike the proxy, got the cookie and the user agent.
    let sent = seen.all().concat();
    assert!(sent.contains(COOKIE) && sent.contains(UA), "{sent}");

    let ws = Proxy::start(ca.gateway("wss.slack.test").await, None).await;
    let network = Network::fixed(through(ws.addr, &ca));
    let event = gateway_event(&network, "wss.slack.test", 443).await;
    assert_eq!(event, GatewayEvent::Connected);

    for (proxy, host) in [(proxy, HOST), (ws, "wss.slack.test")] {
        let connect = format!("CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n");
        assert_eq!(proxy.asked.all(), [connect]);
        // A TLS handshake comes first in the tunnel, and nothing in the clear.
        assert_eq!(proxy.passed.0.lock().unwrap()[0][0], 0x16);
        assert_no_secret("the tunnel", &proxy.passed.all().concat());
    }
}

#[tokio::test]
async fn both_use_a_socks_proxy_with_the_host_name() {
    let ca = Authority::new();
    let api = Proxy::start(ca.api(HOST).await.0, None).await;
    let ws = Proxy::start(ca.gateway(HOST).await, None).await;
    let socks = |proxy: &Proxy| {
        Network::fixed(FixedNetwork {
            proxy: format!("socks5h://{}", proxy.addr),
            ..through(proxy.addr, &ca)
        })
    };
    client(&socks(&api), HOST, 443).auth_test().await.unwrap();
    let event = gateway_event(&socks(&ws), HOST, 443).await;
    assert_eq!(event, GatewayEvent::Connected);
    assert_eq!(
        (api.asked.all(), ws.asked.all()),
        (vec![HOST.into()], vec![HOST.into()])
    );
}

#[tokio::test]
async fn a_server_needs_a_trusted_authority_and_the_right_name() {
    let (ca, stranger) = (Authority::new(), Authority::new());
    let api = Proxy::start(ca.api(HOST).await.0, None).await;
    let ws = Proxy::start(ca.gateway(HOST).await, None).await;
    let refused = |e: GatewayEvent| matches!(e, GatewayEvent::Disconnected { .. });

    for (trusted, host, ok) in [
        (&ca, HOST, true),
        (&stranger, HOST, false),
        (&ca, "other.slack.test", false),
    ] {
        let network = Network::fixed(through(api.addr, trusted));
        let answer = client(&network, host, 443).auth_test().await;
        assert_eq!(answer.is_ok(), ok, "{host}: {answer:?}");
        // Not the proxy's fault.
        assert!(ok || matches!(answer, Err(Error::Http(_))), "{answer:?}");
        let network = Network::fixed(through(ws.addr, trusted));
        let event = gateway_event(&network, host, 443).await;
        assert_eq!(refused(event), !ok, "{host}");
    }
}

#[tokio::test]
async fn a_store_that_cannot_be_read_leaves_the_bundled_certificates() {
    let ca = Authority::new();
    let api = Proxy::start(ca.api(HOST).await.0, None).await;
    let ws = Proxy::start(ca.gateway(HOST).await, None).await;
    for os_store in [Vec::new(), vec![CertificateDer::from(b"odd".to_vec())]] {
        let network = |proxy: &Proxy| {
            Network::fixed(FixedNetwork {
                bundled: vec![ca.cert.clone()],
                os_store: os_store.clone(),
                ..through(proxy.addr, &ca)
            })
        };
        client(&network(&api), HOST, 443).auth_test().await.unwrap();
        let event = gateway_event(&network(&ws), HOST, 443).await;
        assert_eq!(event, GatewayEvent::Connected);
    }
}

#[tokio::test]
async fn hosts_on_the_bypass_list_and_loopback_go_direct() {
    let ca = Authority::new();
    let ip = "127.0.0.1";
    let (api, ws) = (ca.api(ip).await.0, ca.gateway(ip).await);
    for (bypass, proxy_loopback, proxied) in
        [("", true, true), (ip, true, false), ("", false, false)]
    {
        let (http, socket) = (Proxy::start(api, None).await, Proxy::start(ws, None).await);
        let network = |proxy: &Proxy| {
            Network::fixed(FixedNetwork {
                bypass: bypass.into(),
                proxy_loopback,
                ..through(proxy.addr, &ca)
            })
        };
        client(&network(&http), ip, api.port())
            .auth_test()
            .await
            .unwrap();
        let event = gateway_event(&network(&socket), ip, ws.port()).await;
        assert_eq!(event, GatewayEvent::Connected);
        let used = [&http, &socket].map(|p| !p.asked.all().is_empty());
        assert_eq!(
            used, [proxied; 2],
            "bypass {bypass:?}, loopback {proxy_loopback}"
        );
    }
}

#[tokio::test]
async fn a_refusing_proxy_gives_a_clear_error_without_its_address_or_password() {
    let ca = Authority::new();
    let nowhere = "127.0.0.1:9".parse().unwrap();
    let asks = Proxy::start(nowhere, Some("407 Proxy Authentication Required")).await;
    let refuses = Proxy::start(nowhere, Some("403 Forbidden")).await;
    let gone = listen().await.1;
    for (scheme, addr, expected) in [
        ("http", asks.addr, ProxyError::AuthRequired),
        ("http", refuses.addr, ProxyError::Refused),
        ("http", gone, ProxyError::Unreachable),
        ("socks5h", gone, ProxyError::Unreachable),
    ] {
        let network = Network::fixed(FixedNetwork {
            proxy: format!("{scheme}://bo:hunter2@{addr}"),
            ..through(addr, &ca)
        });
        let api = client(&network, HOST, 443);
        let e = api.auth_test().await.unwrap_err();
        assert!(matches!(e, Error::Proxy(p) if p == expected), "{e:?}");
        assert!(!e.may_have_run());
        let media = api.get_media("https://files.slack.com/x.png", 1024).await;
        let media = media.unwrap_err();
        let socket = socket_error(&network, HOST, 443).await;
        assert_eq!(socket, SocketError::Proxy(expected));
        for text in [
            format!("{e} {e:?}"),
            format!("{media} {media:?}"),
            format!("{socket} {socket:?} {network:?}"),
        ] {
            assert_no_secret("an error", &text);
            assert!(!text.contains(&addr.port().to_string()), "{text}");
            assert!(text.contains("proxy"), "{text}");
        }
    }
    // The password went to the proxy, as Basic (`bo:hunter2`), for all three.
    let asked = asks.asked.all();
    assert_eq!(asked.len(), 3);
    for connect in asked {
        assert!(
            connect.contains("Proxy-Authorization: Basic Ym86aHVudGVyMg==\r\n"),
            "{connect}"
        );
        assert!(!connect.contains(UA), "{connect}");
    }
}
