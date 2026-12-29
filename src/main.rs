mod book;
mod conn;
mod providers;
mod stats;
mod ui;

use std::collections::HashMap;
use std::io::IsTerminal;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum};

use providers::Id;
use stats::{Source, Stats};

/// Compares how fast Hyperliquid data providers deliver the same l2book update.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Market name as Hyperliquid spells it, such as BTC, kPEPE or xyz:GOLD
    #[arg(default_value = "BTC")]
    market: String,

    /// Only these providers, separated by commas
    #[arg(short, long, value_enum, value_delimiter = ',')]
    providers: Vec<Id>,

    /// Levels per side that must match
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u8).range(1..=20))]
    depth: u8,

    /// Stop after this many seconds instead of on Ctrl-C
    #[arg(short, long)]
    duration: Option<u64>,

    /// An update later than this behind the first is missed
    #[arg(long, default_value_t = 2_000, value_parser = clap::value_parser!(u64).range(1..=60_000))]
    timeout_ms: u64,

    /// Print the recap as Markdown
    #[arg(long)]
    markdown: bool,
}

/// The environment, over what .env sets. Its names may start with a digit (0X_ARCHIVE_API_KEY),
/// which shells and most .env readers refuse.
fn environment() -> HashMap<String, String> {
    let file = std::fs::read_to_string(".env").unwrap_or_default();
    let mut env: HashMap<String, String> = file
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.strip_prefix("export ").unwrap_or(line).split_once('='))
        .map(|(name, value)| {
            let value = value.trim();
            let quoted = ['"', '\'']
                .iter()
                .find_map(|&q| value.strip_prefix(q).and_then(|v| v.strip_suffix(q)));
            (name.trim().to_string(), quoted.unwrap_or(value).to_string())
        })
        .collect();
    env.extend(
        std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))),
    );
    env
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let env = environment();
    let depth = usize::from(cli.depth);

    let mut ids: Vec<Id> = Vec::new();
    for &id in if cli.providers.is_empty() {
        Id::value_variants()
    } else {
        &cli.providers
    } {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }

    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("set once");
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    ctrlc::set_handler(move || stopped.store(true, Ordering::Relaxed)).expect("set once");

    let (events, inbox) = channel();
    let mut sources = Vec::new();
    let began = Instant::now();
    for (i, id) in ids.into_iter().enumerate() {
        let target = id.target(&env, &cli.market);
        let out = target.as_ref().err().cloned();
        sources.push(Source::new(id.name(), id.channel(), out));
        if let Ok(target) = target {
            conn::spawn(i, id, target, cli.market.clone(), depth, events.clone());
        }
    }
    drop(events);

    let mut stats = Stats::new(sources, Duration::from_millis(cli.timeout_ms), began);
    let run = ui::Run {
        market: cli.market,
        depth,
        timeout_ms: cli.timeout_ms,
    };

    let screen = std::io::stdout()
        .is_terminal()
        .then(ui::Screen::open)
        .and_then(Result::ok);
    let every = Duration::from_millis(if screen.is_some() { 250 } else { 10_000 });
    let mut next_draw = began
        + if screen.is_some() {
            Duration::ZERO
        } else {
            every
        };
    let mut problem = None;

    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        if cli
            .duration
            .is_some_and(|s| now.duration_since(began) >= Duration::from_secs(s))
        {
            break;
        }
        if stats.sources.iter().filter(|s| s.out.is_none()).count() < 2 {
            problem = Some("Fewer than two providers are left, so there is nothing to compare.");
            break;
        }
        stats.tick(now);
        if now >= next_draw {
            let drawn = if screen.is_some() {
                ui::draw(&run, &stats, now)
            } else {
                ui::print(&run, &stats, now)
            };
            if drawn.is_err() {
                break; // nobody is reading anymore
            }
            next_draw = now + every;
        }
        match inbox.recv_timeout(Duration::from_millis(50)) {
            Ok(event) => {
                stats.on_event(event);
                // Catch up, but come back to draw and to notice Ctrl-C.
                for event in inbox.try_iter().take(10_000) {
                    stats.on_event(event);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(50)),
        }
    }

    let now = Instant::now();
    stats.tick(now);
    drop(screen);
    let _ = ui::recap(&run, &stats, now, cli.markdown);
    if let Some(problem) = problem {
        eprintln!("{problem}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
