# Hyperliquid data provider benchmark

Compares how fast Hyperliquid data providers deliver the same `l2book` update to the machine it runs on.

**Disclosure:** `reff` (reff.sh) is affiliated with this benchmark's author. Its three plans, `reff-base`, `reff-fast` and `reff-direct`, take part as separate providers. Each is measured by the same code and rules as every other provider, and you can run the benchmark yourself to check the results.

## Results

One run on a server in each region. Delays, block age and ping are in ms, and each column is explained in [What is measured](#what-is-measured). [Run it yourself](#run) to compare from your own server.

### USA, Atlanta

| # | provider | first | share | p50 | p90 | p99 | delivered | block age | ping | drops |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | reff-direct | 1448 | 99.9% | 0.0 | 0.0 | 0.0 | 100.0% | 153.1 | 162.4 | 0 |
| 2 | reff-fast | 1 | 0.1% | 37.3 | 81.0 | 121.8 | 100.0% | 194.0 | 225.1 | 0 |
| 3 | hypertracker | 1 | 0.1% | 81.5 | 101.1 | 129.5 | 100.0% | 233.7 | 147.0 | 0 |
| 4 | hydromancer | 0 | 0.0% | 82.0 | 98.8 | 122.8 | 100.0% | 234.1 | 154.1 | 0 |
| 5 | proliquid | 0 | 0.0% | 84.8 | 104.8 | 133.8 | 99.8% | 237.7 | 148.0 | 0 |
| 6 | reff-base | 0 | 0.0% | 104.5 | 158.1 | 232.7 | 100.0% | 262.4 | 223.8 | 0 |
| 7 | borsa | 0 | 0.0% | 110.8 | 171.3 | 264.4 | 93.2% | 264.2 | 151.2 | 0 |
| 8 | hyperdash | 0 | 0.0% | 186.8 | 212.1 | 255.7 | 99.5% | 338.9 | 103.5 | 0 |
| 9 | hyperliquid | 0 | 0.0% | 212.4 | 280.3 | 471.8 | 13.0% | 365.8 | 156.4 | 0 |
| 10 | 0xarchive | 0 | 0.0% | 343.3 | 437.0 | 574.5 | 100.0% | 498.2 | 14.7 | 0 |

### Europe, Amsterdam

| # | provider | first | share | p50 | p90 | p99 | delivered | block age | ping | drops |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | reff-direct | 1423 | 99.9% | 0.0 | 0.0 | 0.0 | 100.0% | 140.5 | 208.9 | 0 |
| 2 | reff-fast | 2 | 0.1% | 20.1 | 20.7 | 24.9 | 100.0% | 160.8 | 275.6 | 0 |
| 3 | reff-base | 0 | 0.0% | 81.5 | 82.0 | 87.7 | 100.0% | 222.1 | 274.0 | 0 |
| 4 | hypertracker | 0 | 0.0% | 84.2 | 106.2 | 193.0 | 100.0% | 224.0 | 226.0 | 0 |
| 5 | proliquid | 0 | 0.0% | 85.3 | 105.2 | 135.2 | 99.8% | 225.3 | 208.6 | 0 |
| 6 | hydromancer | 0 | 0.0% | 87.9 | 104.6 | 129.2 | 100.0% | 228.0 | 249.2 | 0 |
| 7 | hyperdash | 0 | 0.0% | 105.0 | 131.3 | 175.2 | 99.5% | 244.7 | 12.2 | 0 |
| 8 | borsa | 0 | 0.0% | 116.5 | 177.5 | 267.8 | 93.1% | 257.4 | 226.7 | 0 |
| 9 | hyperliquid | 0 | 0.0% | 190.2 | 283.9 | 474.4 | 13.3% | 332.8 | 365.7 | 0 |
| 10 | 0xarchive | 0 | 0.0% | 346.4 | 442.6 | 591.9 | 100.0% | 488.4 | 128.5 | 0 |

### Japan, Tokyo

| # | provider | first | share | p50 | p90 | p99 | delivered | block age | ping | drops |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | reff-direct | 994 | 99.6% | 0.0 | 0.0 | 0.0 | 100.0% | 97.9 | 0.6 | 0 |
| 2 | reff-fast | 0 | 0.0% | 33.3 | 34.3 | 44.2 | 100.0% | 131.5 | 68.9 | 0 |
| 3 | hypertracker | 0 | 0.0% | 79.4 | 101.4 | 134.9 | 100.0% | 177.9 | 0.4 | 0 |
| 4 | hydromancer | 4 | 0.4% | 80.8 | 100.5 | 130.7 | 100.0% | 179.3 | 2.8 | 0 |
| 5 | proliquid | 0 | 0.0% | 89.6 | 112.3 | 147.5 | 99.1% | 187.5 | 0.4 | 0 |
| 6 | reff-base | 0 | 0.0% | 93.9 | 94.7 | 105.0 | 100.0% | 191.9 | 68.3 | 0 |
| 7 | borsa | 0 | 0.0% | 117.4 | 183.0 | 285.4 | 88.3% | 216.4 | 0.7 | 0 |
| 8 | hyperliquid | 0 | 0.0% | 242.6 | 375.6 | 621.6 | 12.9% | 343.6 | 3.4 | 0 |
| 9 | hyperdash | 0 | 0.0% | 332.3 | 364.8 | 402.4 | 99.0% | 430.8 | 245.8 | 0 |
| 10 | 0xarchive | 0 | 0.0% | 486.4 | 576.0 | 776.2 | 100.0% | 586.8 | 175.2 | 0 |

## Run

Needs Rust and a C compiler.

```sh
cp .env.example .env   # add your keys; providers without one are left out
cargo run --release                   # BTC
cargo run --release -- ETH            # another market
cargo run --release -- BTC -p borsa,hyperliquid
cargo run --release -- BTC -d 600 --markdown > result.md
```

Or with Docker, on Intel/AMD or ARM Linux, with only the `.env` file on the server:

```sh
docker run --rm -it --network host --env-file .env ghcr.io/iam4x/hl-bench          # BTC, live view
docker run --rm --network host --env-file .env ghcr.io/iam4x/hl-bench BTC -d 600 --markdown > result.md
```

Docker keeps quotes in `.env` as part of the value, so write keys without them.

The table refreshes while it runs. Ctrl-C, or the end of `--duration`, prints the recap. `--help` lists every option.

Hyperdash allows one subscription per key and market, and may cap connections per key, so runs in several regions at once need a key each. Otherwise, the later ones wait for it.

## What is measured

- **Same update:** the same block time with the same prices and sizes, for the best 20 levels per side (see `--depth`). Diff streams are rebuilt into a book first.
- **p50, p90, p99:** how far behind the first provider an update arrived, in ms.
- **first, share:** how often the provider was the first.
- **delivered:** updates that arrived within 2 seconds of the first (`--timeout-ms`). Delays only cover delivered updates, so read both together.
- **block age:** median time from the block's timestamp to arrival. It depends on this machine's clock, so keep it synchronized: on Linux, `timedatectl` should say `System clock synchronized: yes`. The other delays do not depend on it.
- **ping:** the last WebSocket ping. Behind a proxy or CDN, it may only reach the edge.
- **drops:** lost connections. Updates sent while a provider reconnects do not count against it.

An update counts once at least half of the connected providers sent it. This leaves out states that a provider corrects within the same block. Each reff plan counts as one provider here, so in a run with few others, the reff plans can be enough on their own to confirm an update.

Every provider has its own connection and network thread, which only reads messages and stamps them with a monotonic clock. Decoding, matching and drawing run on other threads. The time is taken after TLS decryption, once the whole message is in. Compression is not requested from any provider.

## Channels

| Provider | Channel | Sends |
| --- | --- | --- |
| reff-base, reff-fast, reff-direct (one per plan, each with its own key) | `l2_book` | diffs |
| proliquid | `l2Book` | whole books |
| hypertracker | `l2book` | whole books |
| hydromancer | `l2Book` | whole books |
| hyperdash | `l2book` | whole books |
| 0xarchive | `orderbook_full`, as its `orderbook` sends a book only every 20 seconds or so | diffs |
| borsa | `l2Book` | diffs |
| hyperliquid | `l2`, as its `l2Book` is slower | diffs |
