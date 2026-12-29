//! Order book state, normalized so that every provider's version of it compares equal.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::Value;

/// Prices and sizes as integers: "48665", "48665.0" and 48665.0 must be the same level.
/// Rounding also absorbs float noise such as a size of 0.15105999999999963.
const PX_SCALE: f64 = 1e8;
const SZ_SCALE: f64 = 1e6;

pub type Level = (u64, u64);

fn fixed(value: &Value, scale: f64) -> Option<u64> {
    let number = match value {
        Value::String(text) => text.parse::<f64>().ok()?,
        other => other.as_f64()?,
    };
    (number.is_finite() && number >= 0.0).then(|| (number * scale).round() as u64)
}

/// A level as `{"px", "sz"}`, `{"p", "s"}` or `[px, sz, ..]`.
pub fn level(value: &Value) -> Option<Level> {
    let (px, sz) = match value {
        Value::Array(parts) => (parts.first()?, parts.get(1)?),
        _ => (
            value.get("px").or_else(|| value.get("p"))?,
            value.get("sz").or_else(|| value.get("s"))?,
        ),
    };
    Some((fixed(px, PX_SCALE)?, fixed(sz, SZ_SCALE)?))
}

pub fn price(px: u64) -> f64 {
    px as f64 / PX_SCALE
}

#[derive(Default)]
pub struct Book {
    bids: BTreeMap<u64, u64>,
    asks: BTreeMap<u64, u64>,
}

impl Book {
    pub fn clear(&mut self) {
        self.bids.clear();
        self.asks.clear();
    }

    fn side(&mut self, bid: bool) -> &mut BTreeMap<u64, u64> {
        if bid { &mut self.bids } else { &mut self.asks }
    }

    /// Sets a level. A size of zero removes it.
    pub fn set(&mut self, bid: bool, (px, sz): Level) {
        if sz == 0 {
            self.side(bid).remove(&px);
        } else {
            self.side(bid).insert(px, sz);
        }
    }

    pub fn set_all(&mut self, bid: bool, levels: &Value) {
        for entry in levels.as_array().into_iter().flatten().filter_map(level) {
            self.set(bid, entry);
        }
    }

    /// Removes levels by their position, best price first.
    pub fn remove_at(&mut self, bid: bool, positions: &Value) {
        let prices: Vec<u64> = if bid {
            self.bids.keys().rev().copied().collect()
        } else {
            self.asks.keys().copied().collect()
        };
        for position in positions.as_array().into_iter().flatten() {
            if let Some(px) = position.as_u64().and_then(|i| prices.get(i as usize)) {
                self.side(bid).remove(px);
            }
        }
    }

    pub fn best_bid(&self) -> Option<u64> {
        self.bids.keys().next_back().copied()
    }

    /// Identifies the best `depth` levels of both sides.
    pub fn fingerprint(&self, depth: usize) -> u64 {
        let mut hasher = DefaultHasher::new();
        for entry in self.bids.iter().rev().take(depth) {
            entry.hash(&mut hasher);
        }
        u64::MAX.hash(&mut hasher); // keeps a bid from hashing like an ask
        for entry in self.asks.iter().take(depth) {
            entry.hash(&mut hasher);
        }
        hasher.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn formats_compare_equal() {
        let expected = level(&json!({"px": "48666", "sz": "0.15106", "n": 2}));
        assert!(expected.is_some());
        assert_eq!(expected, level(&json!(["48666.0", "0.15106", 2])));
        assert_eq!(
            expected,
            level(&json!({"px": 48666.0, "sz": 0.1510599999999963}))
        );
        assert_eq!(expected, level(&json!({"p": "48666.0", "s": "0.15106"})));
    }

    #[test]
    fn fingerprint_follows_depth() {
        let mut book = Book::default();
        book.set_all(true, &json!([["10", "1"], ["9", "1"]]));
        book.set_all(false, &json!([["11", "1"]]));
        let (top, two) = (book.fingerprint(1), book.fingerprint(2));
        book.set_all(true, &json!([["9", "2"]]));
        assert_eq!(top, book.fingerprint(1));
        assert_ne!(two, book.fingerprint(2));
        book.remove_at(true, &json!([0]));
        assert_eq!(book.best_bid(), level(&json!(["9", "1"])).map(|l| l.0));
    }
}
