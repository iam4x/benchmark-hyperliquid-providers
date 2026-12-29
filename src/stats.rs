//! Matches the same update across providers and keeps the score.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use hdrhistogram::Histogram;

use crate::conn::{Event, Kind};

/// A provider counts once it has been sending for this long.
const WARM_UP: Duration = Duration::from_secs(1);
/// Do not wait longer than this for every provider before counting starts.
const START_LIMIT: Duration = Duration::from_secs(15);
/// Room for the decoding threads to catch up before an update is settled.
const GRACE: Duration = Duration::from_millis(250);
const REMEMBERED: usize = 20_000;
/// The longest time the histograms tell apart.
const HOUR_US: u64 = 3_600_000_000;

/// Block time and the fingerprint of the best levels after that block.
type Key = (u64, u64);

struct Row {
    /// When the first copy reached this thread's view, corrected by earlier timestamps.
    first: Instant,
    bid: u64,
    /// When each provider's copy came in, and how old its block was then.
    seen: Vec<Option<(Instant, f64)>>,
}

pub struct Source {
    pub name: &'static str,
    pub channel: &'static str,
    /// Why it is out for good.
    pub out: Option<String>,
    /// Why its last connection ended.
    pub down: Option<String>,
    live_since: Option<Instant>,
    pub first: u64,
    /// Updates it could have delivered, and those it did.
    pub expected: u64,
    pub delivered: u64,
    /// Behind the fastest provider, in microseconds.
    behind: Histogram<u64>,
    /// From the block's time to here, in microseconds.
    age: Histogram<u64>,
    pub last_ms: Option<f64>,
    pub ping: Option<Duration>,
    pub reconnects: u64,
}

fn quantile(histogram: &Histogram<u64>, q: f64) -> Option<f64> {
    (!histogram.is_empty()).then(|| histogram.value_at_quantile(q) as f64 / 1e3)
}

impl Source {
    pub fn new(name: &'static str, channel: &'static str, out: Option<String>) -> Self {
        let histogram = || Histogram::new_with_bounds(1, HOUR_US, 3).expect("valid bounds");
        Self {
            name,
            channel,
            out,
            down: None,
            live_since: None,
            first: 0,
            expected: 0,
            delivered: 0,
            behind: histogram(),
            age: histogram(),
            last_ms: None,
            ping: None,
            reconnects: 0,
        }
    }

    pub fn is_live(&self) -> bool {
        self.live_since.is_some()
    }

    pub fn behind_ms(&self, q: f64) -> Option<f64> {
        quantile(&self.behind, q)
    }

    pub fn age_ms(&self, q: f64) -> Option<f64> {
        quantile(&self.age, q)
    }

    pub fn first_share(&self) -> f64 {
        100.0 * self.first as f64 / self.expected.max(1) as f64
    }

    pub fn delivered_share(&self) -> f64 {
        100.0 * self.delivered as f64 / self.expected.max(1) as f64
    }

    fn counts_at(&self, at: Instant) -> bool {
        self.out.is_none() && self.live_since.is_some_and(|since| since + WARM_UP <= at)
    }
}

pub struct Stats {
    pub sources: Vec<Source>,
    pub began: Instant,
    /// When every provider was sending, or the wait for them ended.
    pub counting_since: Option<Instant>,
    pub count: u64,
    /// Updates that too few providers agreed on.
    pub unconfirmed: u64,
    pub bid: Option<u64>,
    pub log: VecDeque<String>,
    limit: Duration,
    rows: HashMap<Key, Row>,
    settled: HashSet<Key>,
    settled_order: VecDeque<Key>,
}

impl Stats {
    pub fn new(sources: Vec<Source>, limit: Duration, began: Instant) -> Self {
        Self {
            sources,
            began,
            counting_since: None,
            count: 0,
            unconfirmed: 0,
            bid: None,
            log: VecDeque::new(),
            limit,
            rows: HashMap::new(),
            settled: HashSet::new(),
            settled_order: VecDeque::new(),
        }
    }

    fn say(&mut self, source: usize, text: &str) {
        let seconds = self.began.elapsed().as_secs();
        let name = self.sources[source].name;
        self.log.push_back(format!(
            "{}:{:02} {name}: {text}",
            seconds / 60,
            seconds % 60
        ));
        if self.log.len() > 5 {
            self.log.pop_front();
        }
    }

    pub fn on_event(&mut self, Event { source, kind }: Event) {
        match kind {
            Kind::Ping(duration) => self.sources[source].ping = Some(duration),
            Kind::Notice(text) => self.say(source, &text),
            Kind::Down(reason) => {
                self.sources[source].live_since = None;
                self.sources[source].reconnects += 1;
                self.say(source, &format!("{reason}, reconnecting"));
                self.sources[source].down = Some(reason);
            }
            Kind::Fatal(reason) => {
                self.sources[source].live_since = None;
                self.say(source, &format!("left out, {reason}"));
                self.sources[source].out = Some(reason);
            }
            Kind::Update {
                at,
                wall_ms,
                time,
                bid,
                fingerprint,
            } => {
                if self.sources[source].live_since.is_none() {
                    // The first message is the current state, sent on subscribing: not an update.
                    self.sources[source].live_since = Some(at);
                    return;
                }
                let key = (time, fingerprint);
                if self.settled.contains(&key) {
                    return;
                }
                let width = self.sources.len();
                let row = self.rows.entry(key).or_insert_with(|| Row {
                    first: at,
                    bid,
                    seen: vec![None; width],
                });
                row.first = row.first.min(at);
                row.seen[source].get_or_insert((at, wall_ms - time as f64));
                let complete = self
                    .sources
                    .iter()
                    .zip(&row.seen)
                    .all(|(s, seen)| seen.is_some() || !s.is_live());
                if complete {
                    self.settle(key);
                }
            }
        }
    }

    /// Settles the updates that nobody can deliver in time anymore.
    pub fn tick(&mut self, now: Instant) {
        if self.counting_since.is_none() {
            let ready = self.sources.iter().all(|s| s.out.is_some() || s.is_live());
            if ready || now.duration_since(self.began) > START_LIMIT {
                self.counting_since = Some(now + WARM_UP);
            }
        }
        let wait = self.limit + GRACE;
        let mut due: Vec<(Instant, Key)> = self
            .rows
            .iter()
            .filter(|(_, row)| now.saturating_duration_since(row.first) > wait)
            .map(|(key, row)| (row.first, *key))
            .collect();
        due.sort_unstable();
        for (_, key) in due {
            self.settle(key);
        }
    }

    fn settle(&mut self, key: Key) {
        let Some(row) = self.rows.remove(&key) else {
            return;
        };
        self.settled.insert(key);
        self.settled_order.push_back(key);
        if self.settled_order.len() > REMEMBERED
            && let Some(oldest) = self.settled_order.pop_front()
        {
            self.settled.remove(&oldest);
        }
        if self.counting_since.is_none_or(|since| row.first < since) {
            return;
        }

        let taking_part: Vec<usize> = (0..self.sources.len())
            .filter(|&i| self.sources[i].counts_at(row.first))
            .collect();
        let Some(first) = taking_part
            .iter()
            .filter_map(|&i| row.seen[i])
            .map(|s| s.0)
            .min()
        else {
            return;
        };
        let in_time =
            |i: usize| row.seen[i].filter(|(at, _)| at.duration_since(first) <= self.limit);

        // Half of the providers must agree. This leaves out what a single one made up, such as a
        // state it corrected later within the same block.
        let agreeing = taking_part
            .iter()
            .filter(|&&i| in_time(i).is_some())
            .count();
        if agreeing < 2.max(taking_part.len().div_ceil(2)) {
            self.unconfirmed += 1;
            return;
        }

        self.count += 1;
        self.bid = Some(row.bid);
        for i in taking_part {
            let seen = in_time(i);
            let source = &mut self.sources[i];
            source.expected += 1;
            source.last_ms = None;
            let Some((at, age_ms)) = seen else { continue };
            let behind = at.duration_since(first);
            source.delivered += 1;
            source.first += u64::from(behind.is_zero());
            source.last_ms = Some(behind.as_secs_f64() * 1e3);
            source.behind.saturating_record(behind.as_micros() as u64);
            source.age.saturating_record((age_ms.max(0.0) * 1e3) as u64);
        }
    }

    /// Fastest first: smallest median delay, then most times first.
    pub fn ranking(&self) -> Vec<&Source> {
        let mut ranking: Vec<&Source> = self.sources.iter().filter(|s| s.expected > 0).collect();
        let median = |s: &Source| s.behind_ms(0.5).unwrap_or(f64::INFINITY);
        ranking.sort_by(|a, b| median(a).total_cmp(&median(b)).then(b.first.cmp(&a.first)));
        ranking
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_millis(1_000);

    /// Every provider live and warmed up; returns the time to count from.
    fn stats(names: &[&'static str]) -> (Stats, Instant) {
        let began = Instant::now();
        let sources = names
            .iter()
            .map(|name| Source::new(name, "l2Book", None))
            .collect();
        let mut stats = Stats::new(sources, LIMIT, began);
        for source in 0..names.len() {
            send(&mut stats, source, began, 0);
        }
        stats.tick(began);
        (stats, began + Duration::from_secs(10))
    }

    fn send(stats: &mut Stats, source: usize, at: Instant, time: u64) {
        let kind = Kind::Update {
            at,
            wall_ms: time as f64 + 50.0,
            time,
            bid: 1,
            fingerprint: time,
        };
        stats.on_event(Event { source, kind });
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn delay_is_measured_from_the_first_arrival_in_any_order() {
        let (mut stats, t) = stats(&["a", "b"]);
        send(&mut stats, 1, t + ms(20), 1);
        send(&mut stats, 0, t, 1); // decoded later, received earlier
        assert_eq!(stats.count, 1);
        assert_eq!((stats.sources[0].first, stats.sources[1].first), (1, 0));
        assert_eq!(stats.sources[1].last_ms, Some(20.0));
        assert_eq!(stats.ranking()[0].name, "a");
        assert!((stats.sources[1].behind_ms(0.5).unwrap() - 20.0).abs() < 0.1);
        assert!((stats.sources[0].age_ms(0.5).unwrap() - 50.0).abs() < 0.1);
    }

    #[test]
    fn late_and_absent_updates_are_missed() {
        let (mut stats, t) = stats(&["a", "b", "c", "d"]);
        send(&mut stats, 0, t, 1);
        send(&mut stats, 1, t + ms(5), 1);
        send(&mut stats, 2, t + ms(1_100), 1);
        stats.tick(t + ms(2_000));
        assert_eq!(stats.count, 1);
        let delivered: Vec<u64> = stats.sources.iter().map(|s| s.delivered).collect();
        assert_eq!(delivered, [1, 1, 0, 0]);
        assert!(stats.sources.iter().all(|s| s.expected == 1));
    }

    #[test]
    fn a_state_only_one_provider_saw_does_not_count() {
        let (mut stats, t) = stats(&["a", "b", "c"]);
        send(&mut stats, 0, t, 1);
        stats.tick(t + ms(2_000));
        assert_eq!((stats.count, stats.unconfirmed), (0, 1));
        assert_eq!(stats.sources[1].expected, 0);
    }

    #[test]
    fn a_provider_that_is_down_is_not_expected() {
        let (mut stats, t) = stats(&["a", "b", "c"]);
        stats.on_event(Event {
            source: 2,
            kind: Kind::Down("gone".into()),
        });
        send(&mut stats, 0, t, 1);
        send(&mut stats, 1, t + ms(3), 1);
        assert_eq!(stats.count, 1);
        assert_eq!(
            (stats.sources[2].expected, stats.sources[2].reconnects),
            (0, 1)
        );
    }
}
