//! What each provider needs: address, key, subscription, and how to read its messages.

use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use crate::book::Book;

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Id {
    ReffBase,
    ReffFast,
    ReffDirect,
    Proliquid,
    Hypertracker,
    Hydromancer,
    Hyperdash,
    #[value(name = "0xarchive")]
    OxArchive,
    Borsa,
    Hyperliquid,
}

pub struct Target {
    pub name: &'static str,
    pub url: String,
    pub bearer: Option<String>,
    /// The key, to keep it out of anything printed.
    pub secret: Option<String>,
}

impl Id {
    pub fn name(self) -> &'static str {
        match self {
            Id::ReffBase => "reff-base",
            Id::ReffFast => "reff-fast",
            Id::ReffDirect => "reff-direct",
            Id::Proliquid => "proliquid",
            Id::Hypertracker => "hypertracker",
            Id::Hydromancer => "hydromancer",
            Id::Hyperdash => "hyperdash",
            Id::OxArchive => "0xarchive",
            Id::Borsa => "borsa",
            Id::Hyperliquid => "hyperliquid",
        }
    }

    /// Where to connect, or why this provider cannot take part.
    pub fn target(self, env: &HashMap<String, String>, market: &str) -> Result<Target, String> {
        let key = |names: &[&str]| {
            names
                .iter()
                .find_map(|name| env.get(*name).filter(|v| !v.is_empty()).cloned())
                .ok_or_else(|| format!("{} is not set", names[0]))
        };
        let open = |url: &str| (url.to_string(), None, None);
        let header = |url: &str, key: String| (url.to_string(), Some(key.clone()), Some(key));
        let query = |url: &str, key: String| (format!("{url}?token={key}"), None, Some(key));

        let (url, bearer, secret) = match self {
            Id::ReffBase => header("wss://ws.reff.sh", key(&["REFF_BASE_API_KEY"])?),
            Id::ReffFast => header("wss://ws.reff.sh", key(&["REFF_FAST_API_KEY"])?),
            Id::ReffDirect => header("wss://direct.reff.sh", key(&["REFF_DIRECT_API_KEY"])?),
            Id::Borsa => open("wss://ws2.borsa.cc/"),
            Id::Hyperliquid => open("wss://api.hyperliquid.xyz/ws"),
            Id::Proliquid => query("wss://ob.api-proliquid.com/ws", key(&["PROLIQUID_TOKEN"])?),
            Id::Hydromancer => query(
                "wss://api.hydromancer.xyz/ws",
                key(&["HYDROMANCER_API_KEY"])?,
            ),
            Id::Hypertracker => header(
                env.get("HYPERTRACKER_URL")
                    .map_or("wss://jp-ws.hypertracker.io/connection/websocket", |v| v),
                key(&["HYPERTRACKER_API_KEY"])?,
            ),
            Id::Hyperdash => header(
                "wss://data.hyperdash.com/v1/stream",
                key(&["HYPERDASH_API_KEY"])?,
            ),
            Id::OxArchive => {
                if market.starts_with(['@', '#']) || market.contains('/') {
                    return Err("no live full book for this market".into());
                }
                header(
                    "wss://api.0xarchive.io/ws",
                    key(&["0X_ARCHIVE_API_KEY", "OXARCHIVE_API_KEY"])?,
                )
            }
        };
        Ok(Target {
            name: self.name(),
            url,
            bearer,
            secret,
        })
    }

    /// The channel that is measured, for the recap.
    pub fn channel(self) -> &'static str {
        match self {
            Id::ReffBase | Id::ReffFast | Id::ReffDirect => "l2_book",
            Id::Hypertracker | Id::Hyperdash => "l2book",
            // Its "orderbook" sends a book only every 20 seconds or so.
            Id::OxArchive => "orderbook_full",
            // "l2Book" sends a book every 5 seconds, "l2" two a second.
            Id::Hyperliquid => "l2",
            Id::Proliquid | Id::Hydromancer | Id::Borsa => "l2Book",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Send(String),
    SendLater(Duration, String),
    /// The best levels changed in the block of this time.
    Update {
        time: u64,
        bid: u64,
        fingerprint: u64,
    },
    Notice(String),
    /// The local book can no longer be trusted.
    Reconnect(String),
    /// Trying again would not help.
    Fatal(String),
}

/// Reads one connection's messages. A new connection needs a new decoder.
pub struct Decoder {
    id: Id,
    market: String,
    depth: usize,
    book: Book,
    has_snapshot: bool,
    last: Option<u64>,
}

impl Decoder {
    pub fn new(id: Id, market: &str, depth: usize) -> Self {
        Self {
            id,
            market: market.to_string(),
            depth,
            book: Book::default(),
            has_snapshot: false,
            last: None,
        }
    }

    fn subscription(&self) -> String {
        let (coin, channel) = (&self.market, self.id.channel());
        match self.id {
            Id::ReffBase | Id::ReffFast | Id::ReffDirect => {
                json!({"op": "subscribe", "args": [format!("{channel}:{coin}")]})
            }
            Id::Hypertracker => {
                json!({"id": 2, "subscribe": {"channel": format!("{channel}:{coin}")}})
            }
            Id::Hyperdash => {
                json!({"op": "subscribe", "channel": channel, "coin": coin, "levels": 20})
            }
            Id::OxArchive => {
                let prefix = if coin.contains(':') { "hip3_" } else { "" };
                json!({"op": "subscribe", "channel": format!("{prefix}{channel}"), "symbol": coin})
            }
            Id::Hydromancer => {
                json!({"method": "subscribe", "subscription": {"type": channel, "coins": [coin]}})
            }
            Id::Hyperliquid => {
                json!({"method": "subscribe", "subscription": {"type": channel, "c": coin}})
            }
            Id::Proliquid | Id::Borsa => {
                json!({"method": "subscribe", "subscription": {"type": channel, "coin": coin}})
            }
        }
        .to_string()
    }

    /// What to send as soon as the connection opens.
    pub fn on_open(&self) -> Option<String> {
        match self.id {
            Id::Hypertracker => Some(json!({"id": 1, "connect": {}}).to_string()),
            Id::Hyperdash => None, // it says when it is ready
            _ => Some(self.subscription()),
        }
    }

    pub fn on_text(&mut self, text: &str, out: &mut Vec<Action>) {
        // HyperTracker packs several messages in one frame, one per line.
        for line in text.lines().filter(|line| line.starts_with('{')) {
            match serde_json::from_str(line) {
                Ok(message) => self.on_message(&message, out),
                Err(error) => out.push(Action::Notice(format!("unreadable message: {error}"))),
            }
        }
    }

    fn on_message(&mut self, m: &Value, out: &mut Vec<Action>) {
        match self.id {
            Id::ReffBase | Id::ReffFast | Id::ReffDirect => {
                if let Some(error) = m.get("error") {
                    return out.push(refused(error));
                }
                for data in m["data"].as_array().into_iter().flatten() {
                    let snapshot = data["isSnapshot"].as_bool();
                    self.on_book(data, snapshot != Some(false), out);
                }
            }
            Id::Proliquid | Id::Borsa | Id::Hyperliquid => match m["channel"].as_str() {
                Some("error") => out.push(refused(&m["data"])),
                Some("l2") => self.on_hyperliquid_l2(&m["data"], out),
                Some("l2Book") => {
                    // Borsa sends the whole book once, then only the levels that changed.
                    let whole = self.id != Id::Borsa || !self.has_snapshot;
                    self.on_book(&m["data"], whole, out);
                }
                _ => {}
            },
            Id::Hydromancer => match m["type"].as_str() {
                Some("ping") => out.push(Action::Send(json!({"type": "pong"}).to_string())),
                Some("error") => out.push(refused(&m["message"])),
                Some("l2Book") => self.on_book(&m["data"], true, out),
                _ if m["failed"].as_array().is_some_and(|f| !f.is_empty()) => {
                    out.push(refused(&m["failed"]));
                }
                _ => {}
            },
            Id::Hypertracker => {
                if m.as_object().is_some_and(|o| o.is_empty()) {
                    out.push(Action::Send("{}".into())); // answer to a ping
                } else if let Some(error) = m.get("error") {
                    out.push(refused(&error["message"]));
                } else if m["id"] == 1 {
                    out.push(Action::Send(self.subscription()));
                } else if let Some(data) = m.pointer("/push/pub/data/data") {
                    self.on_book(data, true, out);
                }
            }
            Id::Hyperdash => match m["op"].as_str() {
                Some("ready") => out.push(Action::Send(self.subscription())),
                Some("ping") => out.push(Action::Send(json!({"op": "pong"}).to_string())),
                Some("data") => {
                    for event in m["events"].as_array().into_iter().flatten() {
                        self.on_book(event, true, out);
                    }
                }
                Some("error") => match m["code"].as_str() {
                    // One subscription per key: the last run's outlives it for a moment.
                    Some("already_subscribed" | "subscription_superseded") => {
                        let seconds = m["retry_after_s"].as_f64().unwrap_or(5.0).clamp(1.0, 60.0);
                        out.push(Action::Notice(format!(
                            "its key is in use by another run, trying again in {seconds:.0} s"
                        )));
                        out.push(Action::SendLater(
                            Duration::from_secs_f64(seconds),
                            self.subscription(),
                        ));
                    }
                    _ => out.push(refused(&json!(format!(
                        "{} {}",
                        m["code"].as_str().unwrap_or("error"),
                        m["detail"].as_str().unwrap_or_default()
                    )))),
                },
                _ => {}
            },
            Id::OxArchive => match m["type"].as_str() {
                Some("error") => out.push(refused(&m["message"])),
                Some("gap_detected") => out.push(Action::Reconnect("gap in the stream".into())),
                Some("l4_snapshot") => {
                    self.has_snapshot = true;
                    self.book.clear();
                    self.book.set_all(true, &m["data"]["bids"]);
                    self.book.set_all(false, &m["data"]["asks"]);
                    self.emit(m["block_time"].as_u64(), out);
                }
                Some("l4_batch") if self.has_snapshot => {
                    // One message can hold several blocks.
                    let changes = m["data"].as_array().map_or(&[][..], |v| v);
                    for block in changes.chunk_by(|a, b| a["block_time_ms"] == b["block_time_ms"]) {
                        for change in block {
                            if let Some(level) = crate::book::level(change) {
                                self.book.set(change["side"] == "B", level);
                            }
                        }
                        self.emit(block[0]["block_time_ms"].as_u64(), out);
                    }
                }
                _ => {}
            },
        }
    }

    /// Either `{levels: [bids, asks]}` or `{bids, asks}`.
    fn on_book(&mut self, data: &Value, whole: bool, out: &mut Vec<Action>) {
        if data["coin"]
            .as_str()
            .is_some_and(|coin| coin != self.market)
        {
            return;
        }
        if whole {
            self.book.clear();
            self.has_snapshot = true;
        } else if !self.has_snapshot {
            return;
        }
        if let Some(sides) = data["levels"].as_array().filter(|sides| sides.len() == 2) {
            self.book.set_all(true, &sides[0]);
            self.book.set_all(false, &sides[1]);
        } else {
            self.book.set_all(true, &data["bids"]);
            self.book.set_all(false, &data["asks"]);
        }
        self.emit(data["time"].as_u64(), out);
    }

    /// `{s: book}` once, then `{u: diff}` or `{c: compressed diff}`.
    fn on_hyperliquid_l2(&mut self, data: &Value, out: &mut Vec<Action>) {
        if let Some(book) = data.get("s") {
            return self.on_book(book, true, out);
        }
        let inflated;
        let diff = match data["c"].as_str() {
            Some(packed) => match inflate(packed) {
                Some(value) => {
                    inflated = value;
                    &inflated
                }
                None => return out.push(Action::Reconnect("unreadable diff".into())),
            },
            None => &data["u"],
        };
        if !self.has_snapshot || diff["c"].as_str() != Some(&self.market) {
            return;
        }
        for (i, bid) in [(0, true), (1, false)] {
            self.book.remove_at(bid, &diff["r"][i]);
            self.book.set_all(bid, &diff["l"][i]);
        }
        self.emit(diff["t"].as_u64(), out);
    }

    /// Some providers send every block, some only those that changed the book: count changes.
    fn emit(&mut self, time: Option<u64>, out: &mut Vec<Action>) {
        let (Some(time), Some(bid)) = (time, self.book.best_bid()) else {
            return;
        };
        let fingerprint = self.book.fingerprint(self.depth);
        if self.last.replace(fingerprint) != Some(fingerprint) {
            out.push(Action::Update {
                time,
                bid,
                fingerprint,
            });
        }
    }
}

fn refused(reason: &Value) -> Action {
    let reason = reason
        .as_str()
        .map_or_else(|| reason.to_string(), str::to_string);
    Action::Fatal(format!("it refused: {}", reason.trim()))
}

fn inflate(packed: &str) -> Option<Value> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(packed)
        .ok()?;
    let mut text = String::new();
    flate2::read::DeflateDecoder::new(&bytes[..])
        .read_to_string(&mut text)
        .ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn updates(id: Id, messages: &[Value]) -> Vec<(u64, u64)> {
        let mut decoder = Decoder::new(id, "BTC", 20);
        let mut out = Vec::new();
        for message in messages {
            decoder.on_text(&message.to_string(), &mut out);
        }
        out.into_iter()
            .filter_map(|action| match action {
                Action::Update {
                    time, fingerprint, ..
                } => Some((time, fingerprint)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_book_format_matches() {
        let short = json!({"coin": "BTC", "time": 7, "levels": [
            [{"px": "10", "sz": "1.5", "n": 1}, {"px": "9", "sz": "3", "n": 1}],
            [{"px": "11", "sz": "2", "n": 1}]]});
        let long = json!({"coin": "BTC", "time": 7, "levels": [
            [{"px": "10.0", "sz": "1.5", "n": 1}, {"px": "9.0", "sz": "3.0", "n": 1}],
            [{"px": "11.0", "sz": "2.0", "n": 1}]]});
        let mut snapshot = short.clone();
        snapshot["isSnapshot"] = json!(true);
        let expected = updates(
            Id::ReffBase,
            &[json!({"channel": "l2_book:BTC", "data": [snapshot]})],
        );
        assert_eq!(expected.len(), 1);
        for (id, message) in [
            (Id::Borsa, json!({"channel": "l2Book", "data": short})),
            (Id::Proliquid, json!({"channel": "l2Book", "data": short})),
            (
                Id::Hyperliquid,
                json!({"channel": "l2", "data": {"s": long}}),
            ),
            (
                Id::Hydromancer,
                json!({"type": "l2Book", "channel": "l2Book", "data": short}),
            ),
            (
                Id::Hypertracker,
                json!({"push": {"channel": "l2book:BTC", "pub": {"data": {"channel": "l2Book", "data": long}}}}),
            ),
            (
                Id::Hyperdash,
                json!({"op": "data", "events": [{"time": 7, "coin": "BTC", "bids": [["10", "1.5", 1], ["9", "3", 1]], "asks": [["11", "2", 1]]}]}),
            ),
            (
                Id::OxArchive,
                json!({"type": "l4_snapshot", "block_time": 7, "data": {"bids": [{"px": 10.0, "sz": 1.49999999999997}, {"px": 9.0, "sz": 3.0}], "asks": [{"px": 11.0, "sz": 2.0}]}}),
            ),
        ] {
            assert_eq!(updates(id, &[message]), expected, "{id:?}");
        }
    }

    #[test]
    fn diffs_rebuild_the_same_book() {
        let whole = |time, bids: Value, asks: Value| json!({"channel": "l2Book", "data": {"coin": "BTC", "time": time, "levels": [bids, asks]}});
        let start = whole(1, json!([["10", "1"], ["9", "1"]]), json!([["11", "1"]]));
        let end = whole(2, json!([["10", "4"]]), json!([["11", "1"], ["12", "5"]]));
        let expected = updates(Id::Proliquid, &[start.clone(), end]);
        assert_eq!(expected.len(), 2);

        let diff = whole(2, json!([["9", "0"], ["10", "4"]]), json!([["12", "5"]]));
        assert_eq!(updates(Id::Borsa, &[start.clone(), diff]), expected);

        let snapshot = json!({"channel": "l2", "data": {"s": start["data"]}});
        let diff = json!({"channel": "l2", "data": {"u": {"c": "BTC", "t": 2, "r": [[1], []], "l": [[{"p": "10", "s": "4"}], [{"p": "12", "s": "5"}]]}}});
        assert_eq!(updates(Id::Hyperliquid, &[snapshot, diff]), expected);
    }

    #[test]
    fn one_message_can_hold_several_blocks() {
        let snapshot = json!({"type": "l4_snapshot", "block_time": 1, "data": {"bids": [{"px": 10.0, "sz": 1.0}], "asks": []}});
        let batch = json!({"type": "l4_batch", "data": [
            {"block_time_ms": 2, "px": 10.0, "sz": 2.0, "side": "B"},
            {"block_time_ms": 3, "px": 10.0, "sz": 3.0, "side": "B"}]});
        let times: Vec<u64> = updates(Id::OxArchive, &[snapshot, batch])
            .iter()
            .map(|u| u.0)
            .collect();
        assert_eq!(times, [1, 2, 3]);
    }

    #[test]
    fn unchanged_books_are_not_updates() {
        let book = |time| json!({"channel": "l2Book", "data": {"coin": "BTC", "time": time, "levels": [[["10", "1"]], [["11", "1"]]]}});
        assert_eq!(updates(Id::Proliquid, &[book(1), book(2)]).len(), 1);
    }
}
