//! `bench --settlements`: many far settlements at once, against gate E1.

use std::time::Instant;

use kepler_sim::coarse::{Counts, Hearths, hash_all};
use kepler_sim::{Homeland, Sim};

use crate::{Report, cpu_model};

/// Gate E1: a thousand settlements for a thousand years in ten minutes and 2 GB.
const LIMIT_S: f64 = 600.0;
const SETTLEMENT_YEARS: f64 = 1_000_000.0;
const LIMIT_KB: u64 = 2_000_000;

pub fn bench(settlements: u32, years: i64, seed: u64, threads: u32) -> Report {
    let started = Instant::now();
    let numbers: Vec<u64> = (0..u64::from(settlements)).collect();
    let each = numbers.len().div_ceil(threads as usize);
    let all: Vec<Counts> = std::thread::scope(|scope| {
        let parts: Vec<_> = numbers
            .chunks(each)
            .map(|part| scope.spawn(move || live(part, years, seed)))
            .collect();
        let done = parts.into_iter().flat_map(|part| match part.join() {
            Ok(settlements) => settlements,
            Err(panic) => std::panic::resume_unwind(panic),
        });
        done.collect()
    });
    let wall = started.elapsed().as_secs_f64();
    let (peak_kb, cpu) = (peak_kb(), cpu_seconds());

    let work = f64::from(settlements) * years as f64;
    let limit = LIMIT_S * work / SETTLEMENT_YEARS;
    let wrong: Vec<String> = all.iter().flat_map(Counts::audit).collect();
    let residents: i64 = all.iter().map(Counts::heads).sum();
    let told: usize = all.iter().map(|c| c.log.entries().len()).sum();
    let passed = wall <= limit && wrong.is_empty() && peak_kb.is_none_or(|kb| kb <= LIMIT_KB);
    let text = format!(
        "settlements: {settlements}, coarse model\n\
         years: {years}\n\
         threads: {threads}\n\
         wall time: {wall:.2} s\n\
         CPU time: {}\n\
         peak memory: {}\n\
         residents at the end: {residents}\n\
         history: {told} entries, {:.1} per settlement and year\n\
         audit: {}\n\
         CPU: {}\n\
         state hash: {}\n\
         {}: limit {limit:.1} s (600 s for 1000 settlements and 1000 years) and {} MB\n",
        cpu.map_or("unknown".into(), |s| {
            let each = s * 1000.0 / work;
            format!("{s:.2} s, {each:.2} ms per settlement and year")
        }),
        peak_kb.map_or("unknown".into(), |kb| format!("{} MB", kb / 1000)),
        told as f64 / work,
        if wrong.is_empty() {
            "clean".into()
        } else {
            wrong.join("; ")
        },
        cpu_model().unwrap_or_else(|| "unknown".into()),
        hash_all(&all),
        if passed { "PASS" } else { "FAIL" },
        LIMIT_KB / 1000,
    );
    Report { text, passed }
}

/// These settlements side by side, a year at a time, as they would live on a planet.
fn live(numbers: &[u64], years: i64, seed: u64) -> Vec<Counts> {
    let lands = Homeland::ALL.len() as u64;
    let found = |n: &u64| {
        let land = Homeland::ALL[(n % lands) as usize];
        Counts::of(Sim::found(land, seed + n / lands).world())
    };
    let mut settlements: Vec<Counts> = numbers.iter().map(found).collect();
    let mut room = Hearths::default();
    for _ in 0..years {
        for counts in &mut settlements {
            counts.step_months(12, &mut room);
        }
    }
    settlements
}

/// The most memory this process ever held, where the system tells.
fn peak_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// What the threads of this process worked, however busy the machine is with others.
fn cpu_seconds() -> Option<f64> {
    const TICKS_PER_SECOND: f64 = 100.0;
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // The name, in brackets, may hold anything; user and system time are the 12th and
    // 13th numbers after it.
    let (_, after) = stat.rsplit_once(')')?;
    let ticks = after.split_whitespace().skip(11).take(2);
    let sum: Option<f64> = ticks.map(|t| t.parse::<f64>().ok()).sum();
    Some(sum? / TICKS_PER_SECOND)
}
