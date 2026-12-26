//! `bench --compare`: the coarse model against the full one, gates E2 and E2b; and with
//! `--keep`, homes that stand for several against as many homes each for itself.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use kepler_sim::clock::MONTH;
use kepler_sim::coarse::Counts;
use kepler_sim::world::MonthRow;
use kepler_sim::{Homeland, Sim};

use crate::Report;

/// Percent.
const MEAN_WITHIN: f64 = 10.0;
const SPREAD_WITHIN: f64 = 25.0;

const MEASURES: [&str; 3] = ["residents", "births", "hunger deaths"];

/// Mean residents at the month ends, births and hunger deaths of one run.
type Life = [f64; 3];

/// So many seeds of every land from the first on, each lived twice. Every pair is told on the error
/// stream as it is done, for a long run.
fn lives(
    from: u32,
    seeds: u32,
    threads: u32,
    names: [&str; 2],
    both: impl Fn(Homeland, u64) -> [Life; 2] + Sync,
) -> Vec<[Life; 2]> {
    let lands = Homeland::ALL;
    let jobs = seeds as usize * lands.len();
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<[Life; 2]>> = Mutex::new(vec![[[0.0; 3]; 2]; jobs]);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let job = next.fetch_add(1, Ordering::Relaxed);
                    if job >= jobs {
                        break;
                    }
                    let land = lands[job % lands.len()];
                    let seed = (job / lands.len()) as u64 + u64::from(from);
                    let [one, other] = both(land, seed);
                    let [a, b] = names;
                    eprintln!("{land} {seed}: {a} {one:.1?}, {b} {other:.1?}");
                    done.lock().unwrap_or_else(PoisonError::into_inner)[job] = [one, other];
                }
            });
        }
    });
    done.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// The coarse model against the full one.
pub fn bench(seeds: u32, years: i64, threads: u32) -> Report {
    let names = ["full", "coarse"];
    let done = lives(1, seeds, threads, names, |land, seed| {
        [full(land, seed, years), coarse(land, seed, years)]
    });
    let title = format!("coarse model against the full one: seeds 1 to {seeds}, {years} years\n");
    table(&done, title, names)
}

/// A settlement as large as so many villages that keeps so many homes, against the same
/// one with every home for itself. Per village.
pub fn weighed(from: u32, seeds: u32, years: i64, large: i64, keep: u32, threads: u32) -> Report {
    let names = ["single", "weighed"];
    let done = lives(from, seeds, threads, names, |land, seed| {
        let founded = || Counts::of(Sim::found(land, seed).world()).as_large_as(large);
        let all = [founded().one_by_one(), founded().keeping(keep as usize)];
        all.map(|counts| count(counts, years).map(|n| n / large as f64))
    });
    let title = format!(
        "{keep} homes that stand for others against each for itself, {large} villages in \
         one: seeds {from} to {}, {years} years, per village\n",
        from + seeds - 1
    );
    table(&done, title, names)
}

fn table(done: &[[Life; 2]], title: String, [one, other]: [&str; 2]) -> Report {
    let lands = Homeland::ALL;
    let mut text = title
        + &format!("mean and spread over the seeds; in brackets how far the {other} one is off\n");
    let mut passed = true;
    for (n, land) in lands.into_iter().enumerate() {
        let land = land.to_string();
        for (m, measure) in MEASURES.into_iter().enumerate() {
            let of = |model: usize| {
                let runs = done.iter().skip(n).step_by(lands.len());
                mean_and_spread(&runs.map(|both| both[model][m]).collect::<Vec<_>>())
            };
            let ([mean, spread], [coarse_mean, coarse_spread]) = (of(0), of(1));
            let by = off(coarse_mean, mean);
            let spread_by = off(coarse_spread, spread);
            let met = by.abs() <= MEAN_WITHIN && spread_by.abs() <= SPREAD_WITHIN;
            passed &= met;
            text += &format!(
                "{land:6} {measure:13} {one} {mean:6.1} +- {spread:5.1}  \
                 {other} {coarse_mean:6.1} +- {coarse_spread:5.1}  \
                 ({by:+5.1} %, {spread_by:+5.1} %)  {}\n",
                verdict(met)
            );
        }
    }
    text += &format!(
        "{}: every mean within {MEAN_WITHIN} % and every spread within {SPREAD_WITHIN} %\n",
        verdict(passed)
    );
    Report { text, passed }
}

fn verdict(met: bool) -> &'static str {
    if met { "met" } else { "NOT MET" }
}

fn full(land: Homeland, seed: u64, years: i64) -> Life {
    let mut sim = Sim::found(land, seed);
    sim.advance_years(years);
    let months = &sim.world().months;
    let sum = |of: fn(&MonthRow) -> i32| months.iter().map(|m| f64::from(of(m))).sum::<f64>();
    let residents = sum(|m| m.residents) / months.len() as f64;
    [residents, sum(|m| m.births), sum(|m| m.starved)]
}

fn coarse(land: Homeland, seed: u64, years: i64) -> Life {
    count(Counts::of(Sim::found(land, seed).world()), years)
}

fn count(mut counts: Counts, years: i64) -> Life {
    let end = years * kepler_sim::clock::YEAR;
    let mut residents = 0;
    while counts.tick < end {
        counts.step();
        residents += counts.heads();
    }
    let residents = residents as f64 / (end / MONTH) as f64;
    let census = &counts.census;
    [residents, census.born as f64, census.starved as f64]
}

/// Percent by which `a` is more than `b`. Two nothings are the same.
fn off(a: f64, b: f64) -> f64 {
    if a == b { 0.0 } else { (a / b - 1.0) * 100.0 }
}

fn mean_and_spread(runs: &[f64]) -> [f64; 2] {
    let n = runs.len() as f64;
    let mean = runs.iter().sum::<f64>() / n;
    let squares = runs.iter().map(|r| (r - mean).powi(2)).sum::<f64>();
    [mean, (squares / (n - 1.0)).sqrt()]
}
