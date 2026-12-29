//! One provider's connection, on two threads of its own.
//!
//! The network thread only reads, stamps the time and hands the message over. Decoding happens on
//! the second thread, so neither another provider nor a large message can delay a timestamp.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Bytes, Message, Utf8Bytes};

use crate::providers::{Action, Decoder, Id, Target};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PING_EVERY: Duration = Duration::from_secs(10);
/// Nothing at all for this long, not even an answer to a ping: the connection is dead.
const SILENCE: Duration = Duration::from_secs(45);
const MAX_BACKOFF: Duration = Duration::from_secs(30);

pub struct Event {
    pub source: usize,
    pub kind: Kind,
}

pub enum Kind {
    Update {
        at: Instant,
        wall_ms: f64,
        time: u64,
        bid: u64,
        fingerprint: u64,
    },
    Ping(Duration),
    Notice(String),
    Down(String),
    Fatal(String),
}

enum Raw {
    Open(u64),
    Text {
        at: Instant,
        wall_ms: f64,
        text: Utf8Bytes,
    },
}

enum Command {
    Send(String),
    Reconnect(String),
    Stop,
}

/// Commands carry the connection they are for, so that none reaches the next one.
type Commands = (u64, Command);

pub fn spawn(
    source: usize,
    id: Id,
    target: Target,
    market: String,
    depth: usize,
    events: Sender<Event>,
) {
    let (raw_tx, raw_rx) = channel();
    let (command_tx, command_rx) = unbounded_channel();
    let name = target.name;

    let decoder_events = events.clone();
    let secret = target.secret.clone();
    thread::Builder::new()
        .name(format!("{name}-decode"))
        .spawn(move || {
            let new_decoder = || Decoder::new(id, &market, depth);
            decode(
                source,
                new_decoder,
                secret,
                raw_rx,
                command_tx,
                decoder_events,
            );
        })
        .expect("cannot start a thread");

    thread::Builder::new()
        .name(format!("{name}-net"))
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("cannot start a runtime")
                .block_on(network(source, id, target, raw_tx, command_rx, events));
        })
        .expect("cannot start a thread");
}

fn redact(text: String, secret: &Option<String>) -> String {
    match secret {
        Some(secret) => text.replace(secret.as_str(), "***"),
        None => text,
    }
}

fn decode(
    source: usize,
    new_decoder: impl Fn() -> Decoder,
    secret: Option<String>,
    raw: Receiver<Raw>,
    commands: UnboundedSender<Commands>,
    events: Sender<Event>,
) {
    let mut decoder = new_decoder();
    let mut connection = 0;
    let mut has_sent = false;
    let mut actions = Vec::new();

    for message in raw {
        let (at, wall_ms, text) = match message {
            Raw::Open(id) => {
                connection = id;
                decoder = new_decoder();
                if let Some(text) = decoder.on_open() {
                    let _ = commands.send((connection, Command::Send(text)));
                }
                continue;
            }
            Raw::Text { at, wall_ms, text } => (at, wall_ms, text),
        };
        decoder.on_text(&text, &mut actions);
        for action in actions.drain(..) {
            let kind = match action {
                Action::Update {
                    time,
                    bid,
                    fingerprint,
                } => {
                    has_sent = true;
                    Kind::Update {
                        at,
                        wall_ms,
                        time,
                        bid,
                        fingerprint,
                    }
                }
                Action::Notice(text) => Kind::Notice(redact(text, &secret)),
                // It worked before: a server that restarts can refuse until it has loaded.
                Action::Fatal(reason) if has_sent => {
                    let _ = commands.send((connection, Command::Reconnect(reason)));
                    continue;
                }
                Action::Fatal(reason) => {
                    let _ = commands.send((connection, Command::Stop));
                    Kind::Fatal(redact(reason, &secret))
                }
                Action::Send(text) => {
                    let _ = commands.send((connection, Command::Send(text)));
                    continue;
                }
                Action::SendLater(delay, text) => {
                    let commands = commands.clone();
                    thread::spawn(move || {
                        thread::sleep(delay);
                        let _ = commands.send((connection, Command::Send(text)));
                    });
                    continue;
                }
                Action::Reconnect(reason) => {
                    let _ = commands.send((connection, Command::Reconnect(reason)));
                    continue;
                }
            };
            let _ = events.send(Event { source, kind });
        }
    }
}

enum End {
    Retry(String),
    Fatal(String),
    Stopped,
}

async fn network(
    source: usize,
    id: Id,
    target: Target,
    raw: Sender<Raw>,
    mut commands: UnboundedReceiver<Commands>,
    events: Sender<Event>,
) {
    let mut backoff = Duration::from_secs(1);
    for connection in 1.. {
        let began = Instant::now();
        let end = connect(
            source,
            id,
            &target,
            connection,
            &raw,
            &mut commands,
            &events,
        )
        .await;
        let reason = match end {
            End::Stopped => return,
            End::Fatal(reason) => {
                let kind = Kind::Fatal(redact(reason, &target.secret));
                let _ = events.send(Event { source, kind });
                return;
            }
            End::Retry(reason) => redact(reason, &target.secret),
        };
        if began.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(1);
        }
        let _ = events.send(Event {
            source,
            kind: Kind::Down(reason),
        });
        sleep(backoff).await;
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

async fn connect(
    source: usize,
    id: Id,
    target: &Target,
    connection: u64,
    raw: &Sender<Raw>,
    commands: &mut UnboundedReceiver<Commands>,
    events: &Sender<Event>,
) -> End {
    let mut request = match target.url.as_str().into_client_request() {
        Ok(request) => request,
        Err(error) => return End::Fatal(format!("bad address: {error}")),
    };
    if let Some(key) = &target.bearer {
        match format!("Bearer {key}").parse() {
            Ok(value) => request.headers_mut().insert("Authorization", value),
            Err(_) => return End::Fatal("its key has characters a header cannot hold".into()),
        };
    }

    // `true` turns Nagle's algorithm off.
    let handshake = tokio_tungstenite::connect_async_with_config(request, None, true);
    let mut ws = match timeout(CONNECT_TIMEOUT, handshake).await {
        Err(_) => return End::Retry("no answer to the connection".into()),
        Ok(Ok((ws, _))) => ws,
        Ok(Err(tungstenite::Error::Http(response))) => {
            let status = response.status();
            let reason = format!("it answered {status}");
            // A bad key or plan stays bad; a 404 or 502 can be a provider restarting.
            return if matches!(status.as_u16(), 401..=403) {
                End::Fatal(reason)
            } else {
                End::Retry(reason)
            };
        }
        Ok(Err(error)) => return End::Retry(error.to_string()),
    };
    let _ = raw.send(Raw::Open(connection));

    let mut ticks = interval(PING_EVERY);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut pinged: Option<(u64, Instant)> = None;
    let mut heard = Instant::now();
    let mut pings = 0u64;

    loop {
        let sent = tokio::select! {
            biased;
            message = ws.next() => {
                let at = Instant::now();
                let wall_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0.0, |d| d.as_secs_f64() * 1e3);
                heard = at;
                match message {
                    Some(Ok(Message::Text(text))) => {
                        let _ = raw.send(Raw::Text { at, wall_ms, text });
                    }
                    Some(Ok(Message::Pong(payload))) => {
                        if let Some((number, sent)) = pinged
                            && payload[..] == number.to_be_bytes()
                        {
                            pinged = None;
                            let _ = events.send(Event { source, kind: Kind::Ping(at - sent) });
                        }
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let (code, reason) = frame
                            .map_or((1005, String::new()), |f| (f.code.into(), f.reason.to_string()));
                        let text = format!("it closed the connection, {code} {reason}");
                        let text = text.trim_end().to_string();
                        // 1008: against its rules, such as a bad key or no credits left.
                        return if code == 1008 { End::Fatal(text) } else { End::Retry(text) };
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return End::Retry(error.to_string()),
                    None => return End::Retry("it closed the connection".into()),
                }
                continue;
            }
            command = commands.recv() => match command {
                None => return End::Stopped,
                Some((for_connection, _)) if for_connection != connection => continue,
                Some((_, Command::Stop)) => return End::Stopped,
                Some((_, Command::Reconnect(reason))) => return End::Retry(reason),
                Some((_, Command::Send(text))) => ws.send(Message::text(text)).await,
            },
            _ = ticks.tick() => {
                if heard.elapsed() > SILENCE {
                    return End::Retry(format!("silent for {} s", SILENCE.as_secs()));
                }
                // Hyperliquid closes quiet connections unless it gets a ping of its own kind.
                if id == Id::Hyperliquid
                    && let Err(error) = ws.send(Message::text(r#"{"method":"ping"}"#)).await
                {
                    return End::Retry(error.to_string());
                }
                pings += 1;
                pinged = Some((pings, Instant::now()));
                ws.send(Message::Ping(Bytes::copy_from_slice(&pings.to_be_bytes()))).await
            }
        };
        if let Err(error) = sent {
            return End::Retry(error.to_string());
        }
    }
}
