//! Relay mode: the Mac dials out to the mojiroku gateway and answers claude.ai's requests over that
//! one WebSocket (ADR-0053 part 2, Issue #265).
//!
//! The connection leaves on port 443 and nothing listens on this Mac, so it works on networks that
//! block Cloudflare Tunnel's port 7844. The gateway side is `workers/mcp-gateway/src/device-relay.ts`,
//! and the messages are defined in `relay-protocol.ts` next to it. Both ends must change together.
//!
//! Requests and answers carry meeting content. Never log a body here, at any level.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

use axum::{
    body::{to_bytes, Body},
    http::{header, HeaderName, HeaderValue, Request, StatusCode, Uri},
    Router,
};
use futures_util::{stream::SplitSink, SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpStream,
    sync::mpsc,
    task::JoinSet,
    time::{interval_at, timeout, Instant, MissedTickBehavior},
};
use tokio_tungstenite::{
    client_async_tls,
    tungstenite::{client::IntoClientRequest, Error as WsError, Message},
    MaybeTlsStream, WebSocketStream,
};
use tower::ServiceExt;

const PROTOCOL_VERSION: &str = "1";
/// The gateway sends this close code when the same device ID connects from somewhere else.
const CLOSE_REPLACED: u16 = 4000;
/// The gateway answers this text without waking up. It treats 90 s without one as a dead Mac.
const PING: &str = "ping";
const PING_EVERY: Duration = Duration::from_secs(30);
/// How long one address may take, so that an address family that leads nowhere (some networks
/// advertise IPv6 and drop it) does not use up the whole `CONNECT_TIMEOUT`.
const ADDRESS_TIMEOUT: Duration = Duration::from_secs(4);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// Nothing is read or pinged during a send, so it must end before the gateway's 90 s are over.
const SEND_TIMEOUT: Duration = Duration::from_secs(45);
/// Has to get through within `SEND_TIMEOUT`, or claude.ai is told that the Mac is offline: 4 MiB need
/// about 0.75 Mbit/s. An hour's transcript is well under 1 MiB. This counts the message as sent, since
/// wrapping a body in JSON makes it longer.
const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct RelayConfig {
    /// `wss://…/relay/connect`.
    pub url: Uri,
    pub device_id: String,
    bearer: HeaderValue,
    device: HeaderValue,
    pub exe_path: PathBuf,
}

impl RelayConfig {
    /// The secret comes from the environment, like `MOJIROKU_MCP_TOKEN`, because arguments show in `ps`.
    pub fn new(url: &str, device_id: String, exe_path: PathBuf) -> Result<Self, String> {
        let secret = std::env::var("MOJIROKU_RELAY_SECRET").unwrap_or_default();
        if secret.len() < 32 {
            return Err(
                "--relay requires env MOJIROKU_RELAY_SECRET (>= 32 chars, e.g. `openssl rand -hex 32`)"
                    .into(),
            );
        }
        // Checked here, because a value that cannot be sent would otherwise fail on every attempt.
        let mut bearer = HeaderValue::from_str(&format!("Bearer {secret}"))
            .map_err(|_| "MOJIROKU_RELAY_SECRET has a line break or another control character")?;
        bearer.set_sensitive(true);
        if device_id.is_empty() || !device_id.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("--device must be printable ASCII without spaces".into());
        }
        let device = HeaderValue::from_str(&device_id).map_err(|e| e.to_string())?;
        Ok(Self {
            url: parse_url(url)?,
            device_id,
            bearer,
            device,
            exe_path,
        })
    }
}

/// Only TLS, except to this computer (tests and `wrangler dev`).
fn parse_url(url: &str) -> Result<Uri, String> {
    let uri: Uri = url
        .parse()
        .map_err(|e| format!("invalid --relay URL: {e}"))?;
    let local = matches!(uri.host(), Some("127.0.0.1" | "localhost"));
    match uri.scheme_str() {
        Some("wss") => Ok(uri),
        Some("ws") if local => Ok(uri),
        _ => Err("--relay must be a wss:// URL".into()),
    }
}

#[derive(Deserialize)]
struct RelayRequest {
    id: String,
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

#[derive(Serialize)]
struct RelayResponse {
    r#type: &'static str,
    id: String,
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

impl RelayResponse {
    fn empty(id: String, status: StatusCode) -> Self {
        Self {
            r#type: "response",
            id,
            status: status.as_u16(),
            headers: BTreeMap::new(),
            body: String::new(),
        }
    }
}

/// Stays connected for as long as the process runs. `router` serves `/mcp`.
pub async fn run(router: Router, config: RelayConfig) -> std::convert::Infallible {
    // An error means another provider is already installed, which is just as good.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut reconnect = Reconnect::new();
    let mut last_error = String::new();
    loop {
        let wait = match connect(&config).await {
            Ok(socket) => {
                last_error.clear();
                tracing::info!("connected to the relay as {}", config.device_id);
                let connected = Instant::now();
                let end = serve(socket, &router).await;
                let wait = reconnect.after(&end, connected.elapsed());
                if end == End::Replaced {
                    tracing::warn!(
                        "the relay connection ended: {end}; stop one of them. Trying again in {} min",
                        wait.as_secs() / 60
                    );
                } else {
                    tracing::info!("the relay connection ended: {end}");
                }
                wait
            }
            Err(e) => {
                // An offline Mac retries every minute, so log a reason only when it changes.
                if e != last_error {
                    tracing::warn!("cannot connect to the relay: {e}; retrying");
                    last_error = e;
                }
                reconnect.after_failure()
            }
        };
        tokio::time::sleep(wait).await;
    }
}

async fn connect(config: &RelayConfig) -> Result<Socket, String> {
    let mut request = config
        .url
        .clone()
        .into_client_request()
        .map_err(|e| e.to_string())?;
    let headers = request.headers_mut();
    headers.insert(header::AUTHORIZATION, config.bearer.clone());
    headers.insert("mojiroku-device", config.device.clone());
    headers.insert(
        "mojiroku-relay-version",
        HeaderValue::from_static(PROTOCOL_VERSION),
    );
    let handshake = async {
        let stream = open_tcp(&config.url).await?;
        client_async_tls(request, stream).await
    };
    match timeout(CONNECT_TIMEOUT, handshake).await {
        Err(_) => Err("timed out".into()),
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(WsError::Http(response))) => Err(match response.status() {
            StatusCode::UNAUTHORIZED => {
                "the relay does not know this device ID and secret (HTTP 401)".into()
            }
            status => format!("the relay answered HTTP {status}"),
        }),
        Ok(Err(e)) => Err(e.to_string()),
    }
}

/// Tries the relay's addresses in the order the system prefers.
async fn open_tcp(url: &Uri) -> std::io::Result<TcpStream> {
    let host = url.host().unwrap_or_default();
    let tls = url.scheme_str() == Some("wss");
    let port = url.port_u16().unwrap_or(if tls { 443 } else { 80 });
    let mut last = std::io::Error::from(std::io::ErrorKind::NotFound);
    for address in tokio::net::lookup_host((host, port)).await? {
        match timeout(ADDRESS_TIMEOUT, TcpStream::connect(address)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => last = e,
            Err(_) => last = std::io::ErrorKind::TimedOut.into(),
        }
    }
    Err(last)
}

/// Why a connection ended.
#[derive(Debug, PartialEq, Eq)]
enum End {
    Replaced,
    Closed,
    NoPong,
    Stalled,
    Error(String),
}

impl std::fmt::Display for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            End::Replaced => write!(f, "another process connected with the same device ID"),
            End::Closed => write!(f, "closed by the relay"),
            End::NoPong => write!(f, "no answer to a ping (sleep or a network change)"),
            End::Stalled => write!(f, "an answer could not be sent (sleep or a network change)"),
            End::Error(e) => write!(f, "{e}"),
        }
    }
}

/// Answers requests until the connection ends. Requests still running then are cancelled.
async fn serve<S>(socket: WebSocketStream<S>, router: &Router) -> End
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (mut sink, mut stream) = socket.split();
    let (answers, mut outbox) = mpsc::channel::<String>(16);
    let mut running = JoinSet::new();
    let mut ping = interval_at(Instant::now() + PING_EVERY, PING_EVERY);
    // A long send delays the next ping. Do not fire the missed ones in a burst after it.
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut waiting_for_pong = false;
    loop {
        tokio::select! {
            // Read first: a pong that came in during a long send counts before the next tick.
            biased;
            message = stream.next() => match message {
                None => return End::Closed,
                Some(Err(e)) => return End::Error(e.to_string()),
                Some(Ok(Message::Close(frame))) => {
                    // Reading once more lets tungstenite send the closing handshake.
                    let _ = timeout(Duration::from_secs(1), stream.next()).await;
                    return match frame {
                        Some(f) if u16::from(f.code) == CLOSE_REPLACED => End::Replaced,
                        _ => End::Closed,
                    };
                }
                Some(Ok(message)) => {
                    // Any traffic shows that the connection is alive.
                    waiting_for_pong = false;
                    let Message::Text(text) = message else { continue };
                    // "pong" and anything else that is not a request falls out here.
                    let Ok(request) = serde_json::from_str::<RelayRequest>(&text) else { continue };
                    let (router, answers) = (router.clone(), answers.clone());
                    running.spawn(async move {
                        let _ = answers.send(answer(router, request).await).await;
                    });
                }
            },
            _ = ping.tick() => {
                if waiting_for_pong {
                    return End::NoPong;
                }
                if let Err(end) = send(&mut sink, PING.into()).await {
                    return end;
                }
                waiting_for_pong = true;
            }
            Some(json) = outbox.recv() => {
                if let Err(end) = send(&mut sink, json).await {
                    return end;
                }
            }
            Some(_) = running.join_next() => {}
        }
    }
}

async fn send<S>(sink: &mut SplitSink<WebSocketStream<S>, Message>, text: String) -> Result<(), End>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    match timeout(SEND_TIMEOUT, sink.send(Message::text(text))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(End::Error(e.to_string())),
        Err(_) => Err(End::Stalled),
    }
}

/// The message that answers `request`. One that would be too long becomes an empty 413.
async fn answer(router: Router, request: RelayRequest) -> String {
    let id = request.id.clone();
    let encode = |response: &RelayResponse| serde_json::to_string(response).unwrap_or_default();
    let message = encode(&respond(router, request).await);
    if message.len() > MAX_MESSAGE_BYTES {
        return encode(&RelayResponse::empty(id, StatusCode::PAYLOAD_TOO_LARGE));
    }
    message
}

/// Runs one request through the `/mcp` router.
async fn respond(router: Router, request: RelayRequest) -> RelayResponse {
    let id = request.id;
    let mut builder = Request::builder()
        .method(request.method.as_str())
        .uri(request.path)
        // rmcp checks the Host against DNS rebinding. There is no DNS here.
        .header(header::HOST, "localhost");
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let Ok(request) = builder.body(Body::from(request.body)) else {
        return RelayResponse::empty(id, StatusCode::BAD_REQUEST);
    };
    let Ok(response) = router.oneshot(request).await;
    let status = response.status();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value): (&HeaderName, &HeaderValue)| {
            Some((name.to_string(), value.to_str().ok()?.to_owned()))
        })
        .collect();
    // The router has built the whole body already, so there is no point in a limit here.
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .ok()
        .and_then(|bytes| String::from_utf8(bytes.to_vec()).ok());
    match body {
        Some(body) => RelayResponse {
            status: status.as_u16(),
            headers,
            body,
            ..RelayResponse::empty(id, status)
        },
        None => RelayResponse::empty(id, StatusCode::BAD_GATEWAY),
    }
}

/// How long to stay away after a connection ended or could not be made.
struct Reconnect {
    retry: Backoff,
    conflict: Backoff,
    last_conflict: Option<Instant>,
}

impl Reconnect {
    const RETRY_MAX: Duration = Duration::from_secs(60);
    const CONFLICT_MAX: Duration = Duration::from_secs(60 * 60);
    /// Two processes at their longest waits meet again after 2 h, or 2.5 h with the spread. A longer
    /// gap means that the other one went away.
    const CONFLICT_OVER: Duration = Duration::from_secs(3 * 60 * 60);

    fn new() -> Self {
        Self {
            retry: Backoff::new(Duration::from_secs(1), Self::RETRY_MAX),
            conflict: Backoff::new(Duration::from_secs(60), Self::CONFLICT_MAX),
            last_conflict: None,
        }
    }

    fn after_failure(&mut self) -> Duration {
        self.retry.next()
    }

    fn after(&mut self, end: &End, lasted: Duration) -> Duration {
        if lasted >= Self::RETRY_MAX {
            self.retry.reset();
        }
        if *end != End::Replaced {
            return self.retry.next();
        }
        // Two processes with one device ID replace each other, and each swap fails the calls in
        // flight. Both back off, so the swaps become rare.
        let now = Instant::now();
        if self
            .last_conflict
            .is_some_and(|last| now - last >= Self::CONFLICT_OVER)
        {
            self.conflict.reset();
        }
        self.last_conflict = Some(now);
        self.conflict.next()
    }
}

/// Doubles from `first` up to `max`. Each wait is spread by up to a quarter, so that many Macs do not
/// return at the same moment after the relay restarts.
struct Backoff {
    first: Duration,
    max: Duration,
    used: u32,
}

impl Backoff {
    fn new(first: Duration, max: Duration) -> Self {
        Self {
            first,
            max,
            used: 0,
        }
    }

    fn reset(&mut self) {
        self.used = 0;
    }

    fn next(&mut self) -> Duration {
        let base = (self.first * (1 << self.used.min(10))).min(self.max);
        self.used += 1;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        base + base.mul_f64(0.25 * f64::from(nanos) / 1e9)
    }
}

/// The `/mcp` router for the relay. Every request gets one JSON answer, with no session and no open
/// stream, because the tools never send anything on their own.
pub fn router<S, F>(factory: F) -> Router
where
    S: rmcp::ServerHandler + Send + 'static,
    F: Fn() -> Result<S, std::io::Error> + Send + Sync + 'static,
{
    use rmcp::transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
    };
    let mut config = StreamableHttpServerConfig::default().with_json_response(true);
    config.legacy_session_mode = false;
    Router::new().nest_service(
        "/mcp",
        StreamableHttpService::new(factory, Arc::new(LocalSessionManager::default()), config),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tls_urls_or_this_computer_are_accepted() {
        for ok in [
            "wss://relay.example.com/relay/connect",
            "ws://127.0.0.1:8787/relay/connect",
            "ws://localhost:8787/relay/connect",
        ] {
            assert!(parse_url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "ws://relay.example.com/relay/connect",
            "https://relay.example.com/relay/connect",
            "ws://localhost.example.com/",
            "relay.example.com",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
    }

    /// A connected pair: the Mac's side, and the relay's side for the test to play.
    async fn pair() -> (
        WebSocketStream<tokio::io::DuplexStream>,
        WebSocketStream<tokio::io::DuplexStream>,
    ) {
        use tokio_tungstenite::tungstenite::protocol::Role;
        let (mac, relay) = tokio::io::duplex(64 * 1024);
        (
            WebSocketStream::from_raw_socket(mac, Role::Client, None).await,
            WebSocketStream::from_raw_socket(relay, Role::Server, None).await,
        )
    }

    /// Answers with more than the pair above can buffer.
    fn large_answers() -> Router {
        Router::new().route(
            "/mcp",
            axum::routing::post(|| async { "x".repeat(1 << 20) }),
        )
    }

    fn request() -> Message {
        Message::text(
            r#"{"type":"request","id":"1","method":"POST","path":"/mcp","headers":{},"body":""}"#,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_that_nobody_takes_ends_the_connection() {
        let (mac, mut relay) = pair().await;
        relay.send(request()).await.unwrap();
        // The relay stays open and reads nothing, like a network that went away.
        let end = serve(mac, &large_answers()).await;
        assert_eq!(end, End::Stalled);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_answer_does_not_look_like_a_dead_connection() {
        let (mac, mut relay) = pair().await;
        let relay_side = async {
            // The first ping, answered. The next request's answer then takes 40 s to get through.
            assert_eq!(relay.next().await.unwrap().unwrap(), Message::text(PING));
            relay.send(request()).await.unwrap();
            tokio::time::sleep(Duration::from_secs(1)).await;
            relay.send(Message::text("pong")).await.unwrap();
            tokio::time::sleep(Duration::from_secs(40)).await;
            let answer = relay.next().await.unwrap().unwrap();
            assert!(answer.len() > 1 << 20);
            assert_eq!(relay.next().await.unwrap().unwrap(), Message::text(PING));
            relay.close(None).await.unwrap();
            while relay.next().await.is_some() {}
        };
        let router = large_answers();
        let (end, ()) = tokio::join!(serve(mac, &router), relay_side);
        assert_eq!(end, End::Closed);
    }

    async fn answer_with(body: Vec<u8>) -> serde_json::Value {
        let router = Router::new().route("/mcp", axum::routing::post(|| async { body }));
        let request = serde_json::from_str(request().to_text().unwrap()).unwrap();
        serde_json::from_str(&answer(router, request).await).unwrap()
    }

    #[tokio::test]
    async fn an_answer_that_cannot_be_sent_is_named() {
        let fits = answer_with(vec![b'x'; MAX_MESSAGE_BYTES - 1024]).await;
        assert_eq!(fits["status"], 200);
        // Under the limit until JSON escapes every quote.
        let quotes = answer_with(vec![b'"'; MAX_MESSAGE_BYTES - 1024]).await;
        assert_eq!(quotes["status"], 413);
        assert_eq!(quotes["body"], "");
        assert_eq!(quotes["id"], "1");
        let not_text = answer_with(vec![0xff]).await;
        assert_eq!(not_text["status"], 502);
    }

    fn assert_wait(wait: Duration, base_secs: u64) {
        let base = Duration::from_secs(base_secs);
        assert!(wait >= base && wait <= base.mul_f64(1.25), "{wait:?}");
    }

    #[test]
    fn failures_back_off_to_a_minute_and_stay_there() {
        let mut reconnect = Reconnect::new();
        for base in [1, 2, 4, 8, 16, 32, 60, 60, 60, 60, 60, 60, 60, 60] {
            assert_wait(reconnect.after_failure(), base);
        }
        // A connection that lasted starts over.
        assert_wait(reconnect.after(&End::NoPong, Duration::from_secs(600)), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn processes_that_replace_each_other_swap_less_and_less() {
        let mut reconnect = Reconnect::new();
        for minutes in [1, 2, 4, 8, 16, 32, 60, 60, 60] {
            let wait = reconnect.after(&End::Replaced, Duration::ZERO);
            assert_wait(wait, minutes * 60);
            // The other process waits as long before it takes the connection back.
            tokio::time::advance(2 * wait).await;
        }
        // Sleep and network changes since the last swap do not matter, only the time.
        tokio::time::advance(Duration::from_secs(4 * 60 * 60)).await;
        reconnect.after(&End::NoPong, Duration::ZERO);
        assert_wait(reconnect.after(&End::Replaced, Duration::ZERO), 60);
    }
}
