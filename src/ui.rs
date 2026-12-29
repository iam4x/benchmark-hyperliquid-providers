//! The live view and the recap.

use std::io::{self, Write};
use std::time::Instant;

use crossterm::style::{Attribute, Color, Stylize};
use crossterm::{cursor, execute, queue, style, terminal};

use crate::book::price;
use crate::stats::{Source, Stats};

pub struct Run {
    pub market: String,
    pub depth: usize,
    pub timeout_ms: u64,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Plain,
    Bold,
    Dim,
    Best,
}

/// The terminal's second screen; leaving it brings back what was there before.
pub struct Screen;

impl Screen {
    pub fn open() -> io::Result<Self> {
        execute!(io::stdout(), terminal::EnterAlternateScreen, cursor::Hide)?;
        Ok(Self)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), cursor::Show, terminal::LeaveAlternateScreen);
    }
}

const COLUMNS: [&str; 12] = [
    "#",
    "provider",
    "first",
    "share",
    "last",
    "p50",
    "p90",
    "p99",
    "delivered",
    "block age",
    "ping",
    "drops",
];

fn ms(value: Option<f64>) -> String {
    value.map_or("-".into(), |v| format!("{v:.1}"))
}

fn cells(rank: usize, s: &Source, live: bool) -> Vec<String> {
    let last = match s.last_ms {
        Some(0.0) => "FIRST".into(),
        None if s.expected > 0 => "missed".into(),
        value => ms(value),
    };
    let mut cells = vec![
        rank.to_string(),
        s.name.to_string(),
        s.first.to_string(),
        format!("{:.1}%", s.first_share()),
        ms(s.behind_ms(0.5)),
        ms(s.behind_ms(0.9)),
        ms(s.behind_ms(0.99)),
        format!("{:.1}%", s.delivered_share()),
        ms(s.age_ms(0.5)),
        ms(s.ping.map(|p| p.as_secs_f64() * 1e3)),
        s.reconnects.to_string(),
    ];
    if live {
        cells.insert(4, last);
    }
    cells
}

fn table(stats: &Stats, live: bool) -> Vec<Vec<String>> {
    let header = COLUMNS
        .iter()
        .filter(|c| live || **c != "last")
        .map(|c| c.to_string())
        .collect();
    let rows = stats
        .ranking()
        .into_iter()
        .enumerate()
        .map(|(i, s)| cells(i + 1, s, live));
    std::iter::once(header).chain(rows).collect()
}

fn aligned(rows: &[Vec<String>]) -> Vec<String> {
    let width = |i: usize| rows.iter().map(|row| row[i].len()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..rows[0].len()).map(width).collect();
    rows.iter()
        .map(|row| {
            let cells = row
                .iter()
                .zip(&widths)
                .enumerate()
                .map(|(i, (cell, &width))| {
                    if i < 2 {
                        format!("{cell:<width$}")
                    } else {
                        format!("{cell:>width$}")
                    }
                });
            cells.collect::<Vec<_>>().join("  ")
        })
        .collect()
}

fn clock(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn counted_seconds(stats: &Stats, now: Instant) -> u64 {
    stats
        .counting_since
        .map_or(0, |since| now.saturating_duration_since(since).as_secs())
}

fn what(run: &Run) -> String {
    format!("{} l2book, {} levels", run.market, run.depth)
}

fn left_out(stats: &Stats) -> Vec<String> {
    let reason = |s: &Source| match &s.out {
        Some(reason) => Some(format!("{} left out: {reason}", s.name)),
        None if s.expected == 0 => Some(format!(
            "{} left out: {}",
            s.name,
            s.down.as_deref().unwrap_or("nothing to compare")
        )),
        None => None,
    };
    stats.sources.iter().filter_map(reason).collect()
}

fn live_lines(run: &Run, stats: &Stats, now: Instant) -> Vec<(Look, String)> {
    let bid = stats
        .bid
        .map_or(String::new(), |bid| format!("  best bid {}", price(bid)));
    let time = clock(counted_seconds(stats, now));
    let mut lines = vec![
        (
            Look::Bold,
            format!("{}{bid}  {} updates in {time}", what(run), stats.count),
        ),
        (Look::Plain, String::new()),
    ];

    let rows = table(stats, true);
    if rows.len() == 1 {
        lines.push((Look::Plain, "waiting for updates to compare".into()));
    } else {
        for (i, line) in aligned(&rows).into_iter().enumerate() {
            lines.push((
                if i == 0 {
                    Look::Dim
                } else if i == 1 {
                    Look::Best
                } else {
                    Look::Plain
                },
                line,
            ));
        }
        lines.push((Look::Plain, String::new()));
        lines.push((
            Look::Dim,
            "times in ms; last, p50, p90, p99: behind the first provider".into(),
        ));
    }

    let waiting: Vec<&str> = stats
        .sources
        .iter()
        .filter(|s| s.out.is_none() && !s.is_live())
        .map(|s| s.name)
        .collect();
    if !waiting.is_empty() {
        lines.push((
            Look::Plain,
            format!("not sending yet: {}", waiting.join(", ")),
        ));
    }
    let out = stats
        .sources
        .iter()
        .filter_map(|s| Some((s.name, s.out.as_ref()?)));
    lines.extend(out.map(|(name, why)| (Look::Dim, format!("{name} left out: {why}"))));
    if !stats.log.is_empty() {
        lines.push((Look::Plain, String::new()));
        lines.extend(stats.log.iter().map(|line| (Look::Dim, line.clone())));
    }
    lines.push((Look::Plain, String::new()));
    lines.push((Look::Dim, "Ctrl-C to stop and see the recap".into()));
    lines
}

/// Draws over the previous view without clearing first, which would flicker.
pub fn draw(run: &Run, stats: &Stats, now: Instant) -> io::Result<()> {
    let (width, height) = terminal::size().unwrap_or((120, 40));
    let mut out = io::BufWriter::new(io::stdout().lock());
    queue!(out, terminal::BeginSynchronizedUpdate, cursor::MoveTo(0, 0))?;
    let lines = live_lines(run, stats, now);
    for (i, (look, line)) in lines.iter().take(height as usize).enumerate() {
        let line: String = line.chars().take(width as usize).collect();
        let styled = match look {
            Look::Plain => line.stylize(),
            Look::Bold => line.attribute(Attribute::Bold),
            Look::Dim => line.attribute(Attribute::Dim),
            Look::Best => line.with(Color::Green),
        };
        queue!(
            out,
            cursor::MoveTo(0, i as u16),
            terminal::Clear(terminal::ClearType::CurrentLine),
            style::PrintStyledContent(styled)
        )?;
    }
    queue!(
        out,
        cursor::MoveToNextLine(1),
        terminal::Clear(terminal::ClearType::FromCursorDown),
        terminal::EndSynchronizedUpdate
    )?;
    out.flush()
}

/// The view as plain text, for output that is not a terminal. It goes to stderr, so that a file
/// made with `>` holds the recap only.
pub fn print(run: &Run, stats: &Stats, now: Instant) -> io::Result<()> {
    let mut out = io::stderr().lock();
    for (_, line) in live_lines(run, stats, now) {
        writeln!(out, "{line}")?;
    }
    writeln!(out)
}

pub fn recap(run: &Run, stats: &Stats, now: Instant, markdown: bool) -> io::Result<()> {
    let mut out = io::stdout().lock();
    let rows = table(stats, false);
    let title = format!(
        "{}: {} updates in {}",
        what(run),
        stats.count,
        clock(counted_seconds(stats, now))
    );

    if markdown {
        writeln!(out, "### {title}\n")?;
        if rows.len() > 1 {
            for (i, row) in rows.iter().enumerate() {
                writeln!(out, "| {} |", row.join(" | "))?;
                if i == 0 {
                    let marks = (0..row.len()).map(|i| if i < 2 { "---" } else { "---:" });
                    writeln!(out, "| {} |", marks.collect::<Vec<_>>().join(" | "))?;
                }
            }
            writeln!(out)?;
        }
    } else {
        writeln!(out, "{title}\n")?;
        if rows.len() > 1 {
            for line in aligned(&rows) {
                writeln!(out, "{line}")?;
            }
            writeln!(out)?;
        }
    }

    let bullet = if markdown { "- " } else { "" };
    if rows.len() == 1 {
        writeln!(
            out,
            "{bullet}No update was seen by enough providers to compare."
        )?;
    } else {
        let channels: Vec<String> = stats
            .ranking()
            .iter()
            .map(|s| format!("{} {}", s.name, s.channel))
            .collect();
        for line in [
            "Times in ms. first/share: times it was the first. p50, p90, p99: behind the first."
                .into(),
            format!(
                "delivered: updates that arrived within {} ms of the first.",
                run.timeout_ms
            ),
            "block age: median from the block's time to here; needs a synchronized clock.".into(),
            format!(
                "Not counted: {} states that fewer than half of the providers sent.",
                stats.unconfirmed
            ),
            format!("Channels: {}.", channels.join(", ")),
        ] {
            writeln!(out, "{bullet}{line}")?;
        }
    }
    for line in left_out(stats) {
        writeln!(out, "{bullet}{line}")?;
    }
    Ok(())
}
