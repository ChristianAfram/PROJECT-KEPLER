//! `bench --settlements`: many far settlements at once, against gate E1, and `bench
//! --world`: villages that found each other on a planet, against gate W3.

use std::time::Instant;

use kepler_sim::Homeland;
use kepler_sim::coarse::{Counts, hash_all};
use kepler_sim::continent::Continent;
use kepler_sim::gods::WithGods;
use kepler_sim::planet::Planet;
use kepler_sim::settlements::{Life, Settlement, Settlements, SiteId};

use crate::{Report, cpu_model};

/// Gates E1 and W3: a thousand settlements for a thousand years in ten minutes and 2 GB.
const LIMIT_S: f64 = 600.0;
const SETTLEMENT_YEARS: f64 = 1_000_000.0;
const LIMIT_KB: u64 = 2_000_000;

pub fn bench(settlements: u32, years: i64, seed: u64, threads: u32, gods: WithGods) -> Report {
    let started = Instant::now();
    let lands = Homeland::ALL.iter().cycle();
    let sites = (0..settlements).map(SiteId).zip(lands.copied());
    let mut world = Settlements::found_by(seed, &sites.collect::<Vec<_>>(), gods, threads as usize);
    // All of them stay within a year of each other.
    for _ in 0..years {
        world.advance_months(12, threads as usize);
    }
    let wall = started.elapsed().as_secs_f64();
    let (peak_kb, cpu) = (peak_kb(), cpu_seconds());

    let work = f64::from(settlements) * years as f64;
    let limit = LIMIT_S * work / SETTLEMENT_YEARS;
    let all: Vec<&Counts> = world.all().iter().filter_map(counts).collect();
    let wrong = world.audit();
    let residents: i64 = all.iter().map(|c| c.heads()).sum();
    let told: usize = all.iter().map(|c| c.log.entries().len()).sum();
    let passed = wall <= limit && wrong.is_empty() && peak_kb.is_none_or(|kb| kb <= LIMIT_KB);
    let text = format!(
        "settlements: {settlements}, coarse model, gods {gods}\n\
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
        hash_all(all),
        if passed { "PASS" } else { "FAIL" },
        LIMIT_KB / 1000,
    );
    Report { text, passed }
}

fn counts(settlement: &Settlement) -> Option<&Counts> {
    match &settlement.life {
        Life::Coarse(far) => Some(&far.counts),
        Life::Full(_) => None,
    }
}

/// The land fills only with time, so the limit is that for the years which were lived.
pub fn world(years: i64, seed: u64, threads: u32, gods: WithGods) -> Result<Report, String> {
    let threads = threads as usize;
    let planet = Planet::new(seed);
    let mut land =
        Continent::among(planet, gods).ok_or("no continent has room for four villages")?;
    let (started, cpu_before) = (Instant::now(), cpu_seconds());
    let (mut lived, mut between) = (0, 0.0);
    for _ in 0..years {
        lived += land.living().count();
        let january = cpu_seconds();
        land.advance_months(11, threads);
        let december = cpu_seconds();
        land.advance_months(1, threads);
        // What the last month takes longer than others is the turn of the year.
        if let (Some(from), Some(to), Some(end)) = (january, december, cpu_seconds()) {
            between += (end - to) - (to - from) / 11.0;
        }
    }
    let wall = started.elapsed().as_secs_f64();
    let (peak_kb, cpu) = (peak_kb(), cpu_seconds());
    let cpu = cpu.zip(cpu_before).map(|(all, before)| all - before);

    let (living, all) = (land.living().count(), land.villages().len());
    let mut heads: Vec<i64> = land.living().map(|v| v.life.residents()).collect();
    heads.sort_unstable();
    let histories = land.villages().iter().filter_map(counts);
    let told: usize = histories.map(|c| c.log.entries().len()).sum();
    let wrong = land.audit();
    let limit = LIMIT_S * lived as f64 / SETTLEMENT_YEARS;
    let (kept, same) = keep(&land, threads)?;
    let passed =
        wall <= limit && same && wrong.is_empty() && peak_kb.is_none_or(|kb| kb <= LIMIT_KB);
    let text = format!(
        "planet: seed {seed}, gods {gods}\n\
         years: {years}\n\
         threads: {threads}\n\
         settlements: {living} at the end, {all} founded in all, {lived} years lived in them\n\
         residents at the end: {}, {} in the middle settlement, {} in the largest\n\
         wall time: {wall:.2} s\n\
         CPU time: {}\n\
         founding and weddings: {between:.2} s of it\n\
         peak memory: {}\n\
         history: {told} entries\n\
         {kept}\n\
         audit: {}\n\
         CPU: {}\n\
         state hash: {}\n\
         {}: limit {limit:.1} s (600 s for 1000 settlements and 1000 years) and {} MB\n",
        heads.iter().sum::<i64>(),
        heads.get(heads.len() / 2).unwrap_or(&0),
        heads.last().unwrap_or(&0),
        cpu.map_or("unknown".into(), |s| {
            let each = s * 1000.0 / lived.max(1) as f64;
            format!("{s:.2} s, {each:.2} ms per settlement and year")
        }),
        peak_kb.map_or("unknown".into(), |kb| format!("{} MB", kb / 1000)),
        if wrong.is_empty() {
            "clean".into()
        } else {
            wrong.join("; ")
        },
        cpu_model().unwrap_or_else(|| "unknown".into()),
        land.hash(),
        if passed { "PASS" } else { "FAIL" },
        LIMIT_KB / 1000,
    );
    Ok(Report { text, passed })
}

/// Into a file and back, what that takes, and whether it is the same world.
fn keep(land: &Continent, threads: usize) -> Result<(String, bool), String> {
    let error = |e| format!("the world cannot be kept: {e}");
    let path = std::env::temp_dir().join(format!("kepler-bench-{}.many", std::process::id()));
    let started = Instant::now();
    let size = land.write(&path, threads).map_err(error)?;
    let written = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let again = Continent::read(&path, threads);
    let read = started.elapsed().as_secs_f64();
    let _ = std::fs::remove_file(&path);
    let same = again.map_err(error)?.hash() == land.hash();
    let text = format!(
        "file: {:.1} MB, written and checked in {written:.2} s, read in {read:.2} s with its \
         planet, {}, peak memory with all that {}",
        size as f64 / 1e6,
        if same { "the same" } else { "NOT THE SAME" },
        self::peak_kb().map_or("unknown".into(), |kb| format!("{} MB", kb / 1000)),
    );
    Ok((text, same))
}

/// The most memory this process ever held, where the system tells.
fn peak_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// What the threads of this process worked, however busy the machine is with others.
pub fn cpu_seconds() -> Option<f64> {
    const TICKS_PER_SECOND: f64 = 100.0;
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // The name, in brackets, may hold anything; user and system time are the 12th and
    // 13th numbers after it.
    let (_, after) = stat.rsplit_once(')')?;
    let ticks = after.split_whitespace().skip(11).take(2);
    let sum: Option<f64> = ticks.map(|t| t.parse::<f64>().ok()).sum();
    Some(sum? / TICKS_PER_SECOND)
}
