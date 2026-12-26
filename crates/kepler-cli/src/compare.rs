//! `bench --compare`: the coarse model against the full one, gates E2 and E2b.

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

/// Seeds 1 to `seeds` of every land, each lived by both models. Every pair is told on
/// the error stream as it is done, for a long run.
pub fn bench(seeds: u32, years: i64, threads: u32) -> Report {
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
                    let seed = (job / lands.len()) as u64 + 1;
                    let both = [full(land, seed, years), coarse(land, seed, years)];
                    eprintln!(
                        "{land} {seed}: full {:.1?}, coarse {:.1?}",
                        both[0], both[1]
                    );
                    done.lock().unwrap_or_else(PoisonError::into_inner)[job] = both;
                }
            });
        }
    });
    let done = done.into_inner().unwrap_or_else(PoisonError::into_inner);

    let mut text = format!(
        "coarse model against the full one: seeds 1 to {seeds}, {years} years\n\
         mean and spread over the seeds; in brackets how far the coarse one is off\n"
    );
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
                "{land:6} {measure:13} full {mean:6.1} +- {spread:5.1}  \
                 coarse {coarse_mean:6.1} +- {coarse_spread:5.1}  \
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
    let mut counts = Counts::of(Sim::found(land, seed).world());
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
