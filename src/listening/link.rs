//! The WebSocket to the Sonora Session server, run on a task of its own. Requests go in through a channel and
//! replies come out of another, so the shell never touches the socket itself.

use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{ensure, Result};
use futures::{SinkExt as _, StreamExt as _};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};
use tokio_tungstenite::tungstenite::{protocol::Role, Message};
use tokio_tungstenite::WebSocketStream;

use super::server::over_http;
use super::wire::{Reply, Request};

/// How often the server's clock is asked for. It also keeps the connection from going idle,
/// which the server hangs up on after a minute.
const PING: Duration = Duration::from_secs(5);
/// How many pings go out quickly once connected, so the clock is read well before playback is
/// first brought in step, and how far apart they are.
const BURST: u32 = 10;
const BURST_GAP: Duration = Duration::from_millis(150);
/// How long connecting may take before it counts as out of reach.
const CONNECT: Duration = Duration::from_secs(10);

/// What the link hears.
pub enum Heard {
    Reply(Box<Reply>),
    /// The connection could not be made or dropped. Nothing more comes after it.
    Lost,
}

/// An open link. Dropping it closes the socket once the requests already sent are written.
pub struct Link {
    requests: UnboundedSender<Request>,
}

impl Link {
    /// Connects to `url` and sends `first` once it is open. What the server answers comes
    /// out of the receiver, which ends with `Heard::Lost` when the socket goes.
    pub fn open(url: String, first: Request) -> (Self, UnboundedReceiver<Heard>) {
        let (requests, outgoing) = mpsc::unbounded_channel();
        let (heard, incoming) = mpsc::unbounded_channel();
        tokio::spawn(run(url, first, outgoing, heard));
        (Self { requests }, incoming)
    }

    pub fn send(&self, request: Request) {
        self.requests.send(request).ok();
    }
}

/// This client's clock in milliseconds since the Unix epoch. It is read once and runs on the
/// monotonic clock from there, so the system clock being set or slewed never moves it under the
/// offsets measured against the server.
pub fn now() -> u64 {
    static ORIGIN: OnceLock<(Instant, u64)> = OnceLock::new();
    let (start, epoch) = ORIGIN.get_or_init(|| {
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64);
        (Instant::now(), epoch)
    });
    epoch + start.elapsed().as_millis() as u64
}

/// The WebSocket at `url`, opened over HTTP by the client every service is
/// asked with, so it goes through the proxy the config names and trusts the
/// certificates they do.
async fn connect(url: &str) -> Result<WebSocketStream<reqwest::Upgraded>> {
    let url = over_http(reqwest::Url::parse(url)?)?;
    let key = generate_key();
    let builder = music::tls::preconfigure(reqwest::Client::builder());
    // HTTP/2 has no upgrade to a WebSocket.
    let asked = builder.http1_only().build()?.get(url);
    let answer = asked
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", &key)
        .send()
        .await?;
    let status = answer.status();
    ensure!(
        status == reqwest::StatusCode::SWITCHING_PROTOCOLS,
        "the server answered {status}"
    );
    let accepted = answer.headers().get("Sec-WebSocket-Accept");
    ensure!(
        accepted.is_some_and(|accept| accept.as_bytes() == derive_accept_key(key.as_bytes()).as_bytes()),
        "the server did not take the WebSocket"
    );
    let socket = answer.upgrade().await?;
    Ok(WebSocketStream::from_raw_socket(socket, Role::Client, None).await)
}

async fn run(
    url: String,
    first: Request,
    mut outgoing: UnboundedReceiver<Request>,
    heard: UnboundedSender<Heard>,
) {
    let socket = match tokio::time::timeout(CONNECT, connect(&url)).await {
        Ok(Ok(socket)) => socket,
        Ok(Err(error)) => {
            tracing::warn!("listening: cannot reach {url}: {error:#}");
            heard.send(Heard::Lost).ok();
            return;
        }
        Err(_) => {
            tracing::warn!("listening: {url} did not answer in time");
            heard.send(Heard::Lost).ok();
            return;
        }
    };
    let (mut sink, mut stream) = socket.split();
    let mut ping = tokio::time::interval(BURST_GAP);
    let mut pinged = 0;
    let mut pending = Some(first);

    loop {
        let request = match pending.take() {
            Some(request) => Some(request),
            None => tokio::select! {
                request = outgoing.recv() => match request {
                    Some(request) => Some(request),
                    None => {
                        sink.close().await.ok();
                        return;
                    }
                },
                message = stream.next() => {
                    match message {
                        Some(Ok(Message::Text(text))) => match serde_json::from_str(&text) {
                            Ok(reply) => {
                                heard.send(Heard::Reply(Box::new(reply))).ok();
                            }
                            Err(error) => tracing::warn!("listening: unreadable reply: {error}"),
                        },
                        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                            heard.send(Heard::Lost).ok();
                            return;
                        }
                        Some(Ok(_)) => {}
                    }
                    None
                }
                _ = ping.tick() => Some(Request::Ping { t: now() }),
            },
        };
        let Some(request) = request else {
            continue;
        };
        if matches!(request, Request::Ping { .. }) {
            pinged += 1;
            if pinged == BURST {
                ping = tokio::time::interval_at(tokio::time::Instant::now() + PING, PING);
            }
        }
        let text = match serde_json::to_string(&request) {
            Ok(text) => text,
            Err(error) => {
                tracing::error!("listening: cannot encode a request: {error}");
                continue;
            }
        };
        if let Err(error) = sink.send(Message::Text(text.into())).await {
            tracing::warn!("listening: cannot send to the server: {error}");
            heard.send(Heard::Lost).ok();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// A server on this machine which answers the first request with
    /// `answer` and hangs up, and what it was asked.
    async fn server(answer: &'static str) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("ws://{}/ws", listener.local_addr().expect("an address"));
        let heard = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("a client");
            let mut socket = tokio_tungstenite::accept_async(stream)
                .await
                .expect("a WebSocket");
            let mut asked = Vec::new();
            while asked.len() < 3 {
                match socket.next().await {
                    Some(Ok(Message::Text(text))) => asked.push(text.to_string()),
                    _ => break,
                }
            }
            for text in ["not a reply", answer] {
                socket.send(Message::Text(text.into())).await.expect("sent");
            }
            socket.close(None).await.expect("closed");
            asked
        });
        (url, heard)
    }

    #[tokio::test]
    async fn the_link_asks_hears_and_says_when_the_server_hangs_up() {
        let (url, asked) = server(r#"{"type":"pong","t":1,"now":2}"#).await;
        let (link, mut heard) = Link::open(url, Request::Leave);
        link.send(Request::Kick { member: "m".into() });
        // What could not be read is passed over.
        let first = heard.recv().await;
        assert!(
            matches!(first, Some(Heard::Reply(reply)) if matches!(*reply, Reply::Pong { t: 1, now: 2 }))
        );
        assert!(matches!(heard.recv().await, Some(Heard::Lost)));
        assert!(heard.recv().await.is_none(), "nothing comes after");
        let asked = asked.await.expect("the server");
        assert_eq!(asked[0], r#"{"type":"leave"}"#, "what opens it goes first");
        assert!(asked.iter().any(|a| a == r#"{"type":"kick","member":"m"}"#));
        assert!(asked
            .iter()
            .any(|a| a.starts_with(r#"{"type":"ping","t":"#)));
    }

    #[tokio::test]
    async fn a_server_out_of_reach_or_of_another_kind_is_lost() {
        let closed = {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
            listener.local_addr().expect("an address")
        };
        let (_link, mut heard) = Link::open(format!("ws://{closed}/ws"), Request::Leave);
        assert!(matches!(heard.recv().await, Some(Heard::Lost)));

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("ws://{}/ws", listener.local_addr().expect("an address"));
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
            let (mut stream, _) = listener.accept().await.expect("a client");
            let _ = stream.read(&mut [0; 2048]).await;
            let page = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
            let _ = stream.write_all(page).await;
        });
        let (_link, mut heard) = Link::open(url, Request::Leave);
        assert!(matches!(heard.recv().await, Some(Heard::Lost)));
    }
}
