# Hyperliquid data provider benchmark

Compares how fast Hyperliquid data providers deliver the same `l2book` update to the machine it runs on.

**Disclosure:** `reff` (reff.sh) is affiliated with this benchmark's author. Its three plans, `reff-base`, `reff-fast` and `reff-direct`, take part as separate providers. Each is measured by the same code and rules as every other provider, and you can run the benchmark yourself to check the results.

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
