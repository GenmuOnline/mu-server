use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::super::suite::print_latency;

#[derive(Clone, Copy)]
struct Turn {
    ordinal: u64,
    finished: u128,
    elapsed: u64,
    gap: u64,
    queued: usize,
    pending: usize,
    proposals: u64,
    without_xp: u64,
    discarded: u64,
}

impl Turn {
    fn parse(line: &str) -> Self {
        Self {
            ordinal: field(line, "turn="),
            finished: field(line, "finished_unix_us="),
            elapsed: field(line, "elapsed_us="),
            gap: field(line, "gap_us="),
            queued: field(line, "queued="),
            pending: field(line, "pending="),
            proposals: field(line, "proposals="),
            without_xp: field(line, "without_experience="),
            discarded: field(line, "discarded="),
        }
    }
}

fn field<T: std::str::FromStr>(line: &str, prefix: &str) -> T {
    line.split_whitespace()
        .find_map(|word| word.strip_prefix(prefix)?.parse().ok())
        .unwrap_or_else(|| panic!("missing combat metric {prefix} in {line}"))
}

fn unix_us(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH).unwrap().as_micros()
}

pub(super) fn summarize(events: &str, start: SystemTime, end: SystemTime, report: bool) -> u64 {
    let all = events
        .lines()
        .filter(|line| line.contains("combat load turn"))
        .map(Turn::parse);
    let start = unix_us(start);
    let end = unix_us(end);
    let mut baseline = None;
    let mut samples = Vec::new();
    for turn in all {
        if turn.finished < start {
            baseline = Some(turn);
        } else if turn.finished < end {
            samples.push(turn);
        }
    }
    let first = baseline.expect("combat metrics must include completed world turns before the window");
    let last = samples
        .last()
        .expect("combat metrics must include completed world turns in the window");
    let missing = last.ordinal - first.ordinal - u64::try_from(samples.len()).unwrap();
    assert_eq!(missing, 0, "the combat window lost turn log samples");
    if report {
        print(first, &samples);
    }
    last.proposals - first.proposals
}

fn print(first: Turn, samples: &[Turn]) {
    let mut durations = samples
        .iter()
        .map(|turn| Duration::from_micros(turn.elapsed))
        .collect::<Vec<_>>();
    let mut gaps = samples
        .iter()
        .map(|turn| Duration::from_micros(turn.gap))
        .collect::<Vec<_>>();
    print_latency("world turn duration", &mut durations);
    print_latency("gap between world turn completions", &mut gaps);
    let queued = samples.iter().map(|turn| turn.queued).max().unwrap();
    let pending = samples.iter().map(|turn| turn.pending).max().unwrap();
    let last = samples.last().unwrap();
    println!(
        "turn_samples={} max_sampled_xp_queue={queued} max_sampled_xp_pending={pending} \
         proposals={} without_xp={} discarded_replies={}",
        samples.len(),
        last.proposals - first.proposals,
        last.without_xp - first.without_xp,
        last.discarded - first.discarded,
    );
}
