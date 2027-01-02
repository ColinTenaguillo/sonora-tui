//! The WebSocket to the Sonora Session server, run on a task of its own. Requests go in through a channel and
//! replies come out of another, so the shell never touches the socket itself.

use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{ensure, Result};
use futures::{SinkExt as _, StreamExt as _};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::WebSocketStream;

use super::server::over_http;
use super::wire::{held, Reply, Request};

/// How often the server's clock is asked for. It also keeps the connection from going idle,
/// which the server hangs up on after a minute.
const PING: Duration = Duration::from_secs(5);
/// How many pings go out quickly once connected, so the clock is read well before playback is
/// first brought in step, and how far apart they are.
const BURST: u32 = 10;
const BURST_GAP: Duration = Duration::from_millis(150);
/// How many pings after that burst may go unanswered in a row before the
/// connection counts as gone, as in Sonora. A computer that changes networks
/// is never told that its old connection is dead.
const UNANSWERED: u32 = 3;
/// How long connecting may take before it counts as out of reach.
const CONNECT: Duration = Duration::from_secs(10);
/// The largest message taken from the server, far above a state with a
/// full queue: sonora's own limit.
const LARGEST_REPLY: usize = 4 * 1024 * 1024;

/// What the link hears.
#[derive(Clone, Debug)]
pub enum Heard {
    Reply(Box<Reply>),
    /// The connection could not be made, dropped, or went silent. Nothing
    /// more comes after it.
    Lost,
}

impl Heard {
    /// What the server said, as the link passes it on: held to what this
    /// app takes of a reply.
    pub fn said(reply: Reply) -> Self {
        Self::Reply(Box::new(held(reply)))
    }
}

/// An open link. Dropping it closes the socket once the requests already sent are written.
#[derive(Debug)]
pub struct Link {
    requests: UnboundedSender<Request>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl Link {
    /// Connects to `url` and sends `first` once it is open. What the server answers comes
    /// out of the receiver, which ends with `Heard::Lost` when the socket goes.
    pub fn open(url: String, first: Request) -> (Self, UnboundedReceiver<Heard>) {
        let (requests, outgoing) = mpsc::unbounded_channel();
        let (heard, incoming) = mpsc::unbounded_channel();
        let task = Some(tokio::spawn(run(url, first, outgoing, heard)));
        (Self { requests, task }, incoming)
    }

    /// A link whose requests are only kept, for a test to read.
    #[cfg(test)]
    pub fn kept() -> (Self, UnboundedReceiver<Request>) {
        let (requests, sent) = mpsc::unbounded_channel();
        (
            Self {
                requests,
                task: None,
            },
            sent,
        )
    }

    pub fn send(&self, request: Request) {
        self.requests.send(request).ok();
    }

    /// Closes the link once what was sent on it has gone out, and hands
    /// back the task to wait for that.
    pub fn close(self) -> Option<tokio::task::JoinHandle<()>> {
        self.task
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

/// The WebSocket at `url`, opened over HTTP by a client that goes through
/// the proxy the config names and trusts the system's certificates, as the
/// one every service is asked with does.
async fn connect(url: &str) -> Result<WebSocketStream<reqwest::Upgraded>> {
    let url = over_http(reqwest::Url::parse(url)?)?;
    let key = generate_key();
    // Not over the setup of `music::tls`: it offers HTTP/2, which has no
    // upgrade to a WebSocket, whatever `http1_only` says. reqwest's own
    // panics where no TLS provider is installed, as in a test.
    crate::config::install_tls_provider();
    let asked = reqwest::Client::builder().http1_only().build()?.get(url);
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
    // A frame is read whole before the message it is of is measured.
    let limits = WebSocketConfig::default()
        .max_message_size(Some(LARGEST_REPLY))
        .max_frame_size(Some(LARGEST_REPLY));
    Ok(WebSocketStream::from_raw_socket(socket, Role::Client, Some(limits)).await)
}

/// The pings sent, and how many of those after the first `BURST` went with
/// no word from the server since.
#[derive(Default)]
struct Pings {
    sent: u32,
    unanswered: u32,
}

impl Pings {
    /// Counts one more, or says that none is to be sent, as nobody answers.
    fn another(&mut self) -> bool {
        if self.unanswered >= UNANSWERED {
            return false;
        }
        self.unanswered += u32::from(self.sent >= BURST);
        self.sent += 1;
        true
    }
}

/// When to ping once the first `BURST` has gone. A computer back from sleep
/// asks once, and not once for each ping it slept through, which would all
/// go before the server could answer one.
fn steady() -> tokio::time::Interval {
    let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + PING, PING);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ping
}

async fn run(
    url: String,
    first: Request,
    mut outgoing: UnboundedReceiver<Request>,
    heard: UnboundedSender<Heard>,
) {
    let Some(socket) = reached(&url).await else {
        heard.send(Heard::Lost).ok();
        return;
    };
    let (mut sink, mut stream) = socket.split();
    let mut ping = tokio::time::interval(BURST_GAP);
    let mut pings = Pings::default();
    let mut pending = Some(first);

    loop {
        let request = match pending.take() {
            Some(request) => request,
            None => tokio::select! {
                request = outgoing.recv() => match request {
                    Some(request) => request,
                    None => {
                        sink.close().await.ok();
                        return;
                    }
                },
                message = stream.next() => {
                    pings.unanswered = 0;
                    match hear(message, &heard) {
                        true => continue,
                        false => return,
                    }
                }
                _ = ping.tick() => {
                    if !pings.another() {
                        tracing::warn!("listening: the server went silent");
                        heard.send(Heard::Lost).ok();
                        return;
                    }
                    if pings.sent == BURST {
                        ping = steady();
                    }
                    Request::Ping { t: now() }
                }
            },
        };
        // A dead connection takes what is written until its buffer is full,
        // and no ping is counted while that waits.
        let sent = tokio::time::timeout(PING * UNANSWERED, send(&mut sink, &request));
        if let Err(error) = sent.await.unwrap_or_else(|late| Err(late.into())) {
            tracing::warn!("listening: cannot send to the server: {error:#}");
            heard.send(Heard::Lost).ok();
            return;
        }
    }
}

/// The socket at `url`, or none, said in the log, where it could not be
/// opened in time.
async fn reached(url: &str) -> Option<WebSocketStream<reqwest::Upgraded>> {
    match tokio::time::timeout(CONNECT, connect(url)).await {
        Ok(Ok(socket)) => Some(socket),
        Ok(Err(error)) => {
            tracing::warn!("listening: cannot reach {url}: {error:#}");
            None
        }
        Err(_) => {
            tracing::warn!("listening: {url} did not answer in time");
            None
        }
    }
}

/// Passes on what the server said, held to sizes this app can draw and
/// count with, and answers whether the link goes on. What cannot be read
/// is passed over.
fn hear(message: Option<Result<Message, WsError>>, heard: &UnboundedSender<Heard>) -> bool {
    match message {
        Some(Ok(Message::Text(text))) => match serde_json::from_str(&text) {
            Ok(reply) => {
                heard.send(Heard::said(reply)).ok();
            }
            // Not the error itself, which quotes what the server wrote.
            Err(error) => {
                let (kind, at) = (error.classify(), error.column());
                tracing::warn!("listening: unreadable reply: {kind:?} at column {at}");
            }
        },
        Some(Err(error)) => {
            tracing::warn!("listening: the link to the server broke: {error}");
            heard.send(Heard::Lost).ok();
            return false;
        }
        Some(Ok(Message::Close(_))) | None => {
            heard.send(Heard::Lost).ok();
            return false;
        }
        Some(Ok(_)) => {}
    }
    true
}

async fn send(
    sink: &mut futures::stream::SplitSink<WebSocketStream<reqwest::Upgraded>, Message>,
    request: &Request,
) -> Result<()> {
    let text = serde_json::to_string(request)?;
    sink.send(Message::Text(text.into())).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// A server on this machine which answers the first requests with
    /// `answers` and hangs up, and what it was asked.
    async fn server(
        answers: Vec<impl Into<Message> + Send + 'static>,
    ) -> (String, tokio::task::JoinHandle<Vec<String>>) {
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
            // A client that hung up first hears no more.
            for answer in answers {
                if socket.send(answer.into()).await.is_err() {
                    break;
                }
            }
            socket.close(None).await.ok();
            asked
        });
        (url, heard)
    }

    /// A server on this machine that hears one client out and never hangs
    /// up, answering its pings where it `answers`. It says when it has heard
    /// the first word.
    async fn lasting(answers: bool) -> (String, tokio::sync::oneshot::Receiver<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("ws://{}/ws", listener.local_addr().expect("an address"));
        let (first, heard) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("a client");
            let mut socket = tokio_tungstenite::accept_async(stream)
                .await
                .expect("a WebSocket");
            let mut first = Some(first);
            while let Some(Ok(asked)) = socket.next().await {
                first.take().map(|first| first.send(()));
                if answers && asked.to_text().is_ok_and(|asked| asked.contains("ping")) {
                    let pong = r#"{"type":"pong","t":1,"now":2}"#;
                    socket.send(pong.into()).await.expect("a client");
                }
            }
        });
        (url, heard)
    }

    #[tokio::test]
    async fn a_server_that_goes_silent_is_lost_after_three_pings_it_leaves_unanswered() {
        let (url, connected) = lasting(false).await;
        let (_link, mut heard) = Link::open(url, Request::Leave);
        connected.await.expect("a connection");
        tokio::time::pause();
        let since = tokio::time::Instant::now();
        assert!(matches!(heard.recv().await, Some(Heard::Lost)));
        // The burst first, which counts for nothing and may have begun while
        // the clock ran, then the three and the time the last of them had.
        let waited = since.elapsed().as_secs();
        assert!((19..=22).contains(&waited), "{waited} seconds");
    }

    #[tokio::test]
    async fn a_server_that_reads_nothing_more_is_lost_as_well() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("ws://{}/ws", listener.local_addr().expect("an address"));
        let (link, mut heard) = Link::open(url, Request::Leave);
        let (stream, _) = listener.accept().await.expect("a client");
        let _socket = tokio_tungstenite::accept_async(stream).await;
        // More than what the system holds for a connection.
        for _ in 0..64 {
            link.send(Request::Kick {
                member: "x".repeat(1024 * 1024),
            });
        }
        tokio::time::pause();
        let lost = tokio::time::timeout(Duration::from_secs(60), heard.recv()).await;
        assert!(matches!(lost, Ok(Some(Heard::Lost))), "{lost:?}");
    }

    #[tokio::test]
    async fn a_server_that_answers_is_never_taken_for_silent() {
        let (url, connected) = lasting(true).await;
        let (_link, mut heard) = Link::open(url, Request::Leave);
        connected.await.expect("a connection");
        // The clock only runs on by hand, or it would run past the time the
        // answers take to come over the socket.
        let gaps = std::iter::repeat_n(BURST_GAP, BURST as usize - 1);
        let waits = gaps.chain(std::iter::repeat_n(PING, 3 * UNANSWERED as usize));
        for wait in std::iter::once(Duration::ZERO).chain(waits) {
            tokio::time::pause();
            tokio::time::advance(wait).await;
            tokio::time::resume();
            assert!(matches!(heard.recv().await, Some(Heard::Reply(_))));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_computer_back_from_sleep_asks_the_server_once() {
        let mut ping = steady();
        tokio::time::advance(12 * PING).await;
        ping.tick().await;
        let another = futures::FutureExt::now_or_never(ping.tick());
        assert!(another.is_none(), "one for the whole time it slept");
    }

    #[tokio::test]
    async fn the_link_asks_hears_and_says_when_the_server_hangs_up() {
        let pong = r#"{"type":"pong","t":1,"now":2}"#;
        let (url, asked) = server(vec!["not a reply", pong]).await;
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
    async fn what_another_listener_wrote_in_a_reply_is_held_to_a_size_before_it_is_heard() {
        // The server passes a member's names and songs on unread. All of it
        // here is still a message the link takes.
        let long = "n".repeat(2_000);
        // Longer than an id or an address is.
        let endless = "i".repeat(3_000);
        let track = |id: &str| {
            serde_json::json!({
                "id": id, "name": long, "provider": long, "album_id": endless,
                "cover": format!("https://pictures.example/{endless}"),
                "artist_refs": [{"name": "x", "id": endless}, {"name": "y", "id": "ar-2"}],
                "duration": {"secs": u64::MAX, "nanos": 0},
                "isrc": long, "work": long, "genres": [long],
                "added_by": {"id": "x", "name": "x", "avatar": "https://pictures.example/x.jpg"},
            })
        };
        let mut queue: Vec<_> = (0..150).map(|n| track(&n.to_string())).collect();
        queue[1] = track(&endless);
        let said = serde_json::json!({
            "type": "joined", "code": long, "provider": long, "you": "me",
            "needs": [long],
            "members": [{
                "id": "me", "name": long, "host": true, "provider": long,
                "image": "https://pictures.example/me.jpg",
            }],
            "state": {
                "track": track("a"), "upcoming": queue, "queued": [0, 0, 149],
                "playing": true, "position": u64::MAX,
            },
        });
        let (url, _asked) = server(vec![said.to_string()]).await;
        let (_link, mut heard) = Link::open(url, Request::Leave);
        let Some(Heard::Reply(reply)) = heard.recv().await else {
            panic!("a reply");
        };
        let Reply::Joined {
            code,
            provider,
            needs,
            members,
            state,
            ..
        } = *reply
        else {
            panic!("the reply to joining");
        };
        let state = state.expect("what plays");
        let playing = state.track.as_ref().expect("a song");
        let names = [
            Some(&code),
            Some(&provider),
            needs.first(),
            Some(&members[0].name),
            members[0].provider.as_ref(),
            Some(&playing.name),
            playing.provider.as_ref(),
        ];
        let drawn = |name: &Option<&String>| name.is_some_and(|name| name.len() < long.len());
        assert!(names.iter().all(drawn), "every name is one to draw");
        assert_eq!(members[0].image, None, "a picture this app has no use for");
        let last = state.upcoming.last().expect("songs to come");
        assert!(last.name.len() < long.len(), "those to come as well");

        // A song is read as an app tells of one: the rest is not taken.
        assert!(playing.duration <= music::LONGEST_TRACK);
        let meta = &playing.meta;
        assert!(meta.added_by.is_none() && meta.work.is_none() && playing.genres.is_empty());
        // What names nothing at that length is taken off.
        assert_eq!(playing.id, Some(music::TrackId::Provider("a".into())));
        assert_eq!(state.upcoming[1].id, None, "an id");
        assert_eq!(playing.album_id, None, "an album");
        assert_eq!(playing.cover, None, "a cover");
        let credited: Vec<_> = playing.artist_refs.iter().map(|a| a.id.clone()).collect();
        assert_eq!(credited, [None, Some(music::ItemId::provider("ar-2"))]);
        assert_eq!(meta.isrc, None, "no code of a recording");

        assert_eq!(state.upcoming.len(), super::super::UPCOMING);
        assert_eq!(state.queued, [0], "the marks of the songs kept, once each");
        let at = Duration::from_millis(state.position);
        assert!(at <= music::LONGEST_TRACK, "{at:?}");
    }

    #[tokio::test]
    async fn what_a_reply_may_open_is_left_for_the_session_to_tell() {
        // The server echoes the listener's own station and cover in every
        // state, and the link cannot tell them from another member's:
        // nothing is dropped or noted as another's here.
        let station = "http://heard-whole.example/live";
        let cover = "https://heard-whole.example/a.jpg";
        // One this app fetches from nobody.
        let private = "http://192.168.1.2/a.jpg";
        let track = |id: String, cover| serde_json::json!({"id": id, "name": "a", "cover": cover});
        let said = serde_json::json!({
            "type": "state", "by": "me", "seq": 1,
            "state": {
                "track": track(format!("station:{station}"), cover),
                "upcoming": [track("local:/home/me/a.flac".into(), private)],
                "playing": true, "position": 0,
            },
        });
        let (url, _asked) = server(vec![said.to_string()]).await;
        let (_link, mut heard) = Link::open(url, Request::Leave);
        let Some(Heard::Reply(reply)) = heard.recv().await else {
            panic!("a reply");
        };
        let Reply::State { state, .. } = *reply else {
            panic!("a state");
        };
        let playing = state.track.expect("the station");
        assert_eq!(playing.cover.as_deref(), Some(cover), "with its cover");
        assert_eq!(state.upcoming.len(), 1, "the file a member named");
        assert_eq!(state.upcoming[0].cover.as_deref(), Some(private));
        assert!(!music::stations::is_shared(station));
        assert!(!music::picture::is_distrusted(cover));
    }

    #[test]
    fn a_reply_that_cannot_be_read_is_said_in_the_log_without_what_it_wrote() {
        use crate::config::log;
        let (heard, mut hears) = mpsc::unbounded_channel();
        let file = log::tests::Sink::default();
        let said = r#"{"type":"written by the server"}"#;
        tracing::subscriber::with_default(log::to(file.clone()), || {
            let goes_on = hear(Some(Ok(Message::Text(said.into()))), &heard);
            assert!(goes_on, "what cannot be read is passed over");
        });
        let written = file.text();
        assert!(written.contains("unreadable reply"), "{written}");
        assert!(!written.contains("written by the server"), "{written}");
        assert!(hears.try_recv().is_err(), "nothing is heard");
    }

    #[tokio::test]
    async fn a_message_larger_than_any_state_ends_the_link_whatever_frames_bring_it() {
        use tokio_tungstenite::tungstenite::protocol::frame::coding::{Data, OpCode};
        use tokio_tungstenite::tungstenite::protocol::frame::Frame;
        // Each frame is one the link takes; the message they make is not.
        let half = || "x".repeat(LARGEST_REPLY / 2 + 1);
        let pong = r#"{"type":"pong","t":1,"now":2}"#;
        let said = vec![
            Message::Frame(Frame::message(half(), OpCode::Data(Data::Text), false)),
            Message::Frame(Frame::message(half(), OpCode::Data(Data::Continue), true)),
            Message::Text(pong.into()),
        ];
        let (url, _asked) = server(said).await;
        let (_link, mut heard) = Link::open(url, Request::Leave);
        let first = heard.recv().await;
        assert!(matches!(first, Some(Heard::Lost)), "{first:?}");
    }

    #[tokio::test]
    async fn a_frame_larger_than_any_state_ends_the_link_before_it_is_read() {
        use tokio::io::AsyncWriteExt as _;
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("ws://{}/ws", listener.local_addr().expect("an address"));
        let (_link, mut heard) = Link::open(url, Request::Leave);
        let (stream, _) = listener.accept().await.expect("a client");
        let mut socket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("a WebSocket");
        // What opens a frame of text and says how long it is, and none of
        // the text: a link that waited for it would hear nothing.
        let length = (LARGEST_REPLY as u64 + 1).to_be_bytes();
        let opening = [&[0x81, 127][..], &length].concat();
        socket.get_mut().write_all(&opening).await.expect("sent");
        let first = tokio::time::timeout(Duration::from_secs(5), heard.recv()).await;
        assert!(matches!(first, Ok(Some(Heard::Lost))), "{first:?}");
    }

    #[tokio::test]
    async fn a_secure_link_offers_http_1_alone_which_a_websocket_needs() {
        use tokio::io::AsyncReadExt as _;
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let url = format!("wss://{}/ws", listener.local_addr().expect("an address"));
        let (_link, _heard) = Link::open(url, Request::Leave);
        // What a TLS client says first, in the clear: a header that ends with
        // the length of the rest.
        let hello = async {
            let (mut stream, _) = listener.accept().await.expect("a client");
            let mut header = [0; 5];
            stream.read_exact(&mut header).await.expect("a header");
            let mut hello = vec![0; u16::from_be_bytes([header[3], header[4]]).into()];
            stream.read_exact(&mut hello).await.expect("the rest");
            hello
        };
        let hello = tokio::time::timeout(CONNECT, hello).await.expect("in time");
        // The protocols offered, the whole extension: its type and lengths,
        // then each name after its own length.
        let alone = b"\x00\x10\x00\x0b\x00\x09\x08http/1.1";
        assert!(
            hello.windows(alone.len()).any(|part| part == alone),
            "{}",
            hello.escape_ascii()
        );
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
