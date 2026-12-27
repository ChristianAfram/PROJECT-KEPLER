//! Gates W1, W2, W3 and W5: villages build because of what they live through and
//! grow because of what they built, without losing their hardships. The wording
//! and the numbers are those of `docs/GATES.md`. What each kind of work is worth
//! (W4) is measured in `systems::works`.

mod common;

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

use kepler_sim::clock::YEAR;
use kepler_sim::events::DeathReason;
use kepler_sim::works::{Stage, Works};
use kepler_sim::{Event, EventId, EventKind, Homeland, Sim, Tradition, WorkKind, World};

use common::Gated;

const SEEDS: std::ops::RangeInclusive<u64> = 1..=10;
const YEARS: i64 = 100;
/// Runs at a time; the machine is shared.
const THREADS: usize = 2;
/// Mean residents of the last ten years against the first ten, percent.
const GROWN_PERCENT: i64 = 160;
const SEEDS_THAT_GROW: usize = 8;
const RUNS_WITH_HUNGER: usize = 20;
const RUNS_WITH_RUIN: usize = 12;
const RUNS_WITH_MENDING: usize = 12;
const FORMS_OF_A_CENTURY: usize = 5;

struct Century {
    land: Homeland,
    seed: u64,
    sim: Sim,
}

impl Century {
    fn at(&self) -> String {
        format!("{} seed {}", self.land, self.seed)
    }

    fn world(&self) -> &World {
        self.sim.world()
    }

    fn count(&self, what: fn(&EventKind) -> bool) -> usize {
        let events = self.world().events.iter();
        events.filter(|e| what(&e.kind)).count()
    }

    /// Mean residents at the month ends of ten years.
    fn mean(&self, first_year: i64) -> i64 {
        let years = (first_year - 1) * YEAR + 1..=(first_year + 9) * YEAR;
        let months = self.world().months.iter();
        let months = months.filter(|m| years.contains(&m.tick));
        let residents: Vec<i64> = months.map(|m| i64::from(m.residents)).collect();
        assert_eq!(residents.len(), 120);
        residents.iter().sum::<i64>() / 120
    }

    /// Works in the order in which they were finished.
    fn finished(&self) -> Vec<(WorkKind, u32)> {
        let events = self.world().events.iter();
        let finished = events.filter_map(|e| match e.kind {
            EventKind::WorkFinished { work, nth, .. } => Some((work, nth)),
            _ => None,
        });
        finished.collect()
    }
}

fn centuries() -> &'static [Century] {
    static RUNS: OnceLock<Vec<Century>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let of_land = |land: Homeland| SEEDS.map(move |seed| (land, seed));
        let mut to_do: Vec<_> = Homeland::ALL.into_iter().flat_map(of_land).collect();
        to_do.reverse();
        let to_do = Mutex::new(to_do);
        let next = || to_do.lock().expect("no run failed").pop();
        let live = || {
            let mut lived = Vec::new();
            while let Some((land, seed)) = next() {
                let mut sim = Sim::found(land, seed).gated();
                sim.advance_years(YEARS);
                lived.push(Century { land, seed, sim });
            }
            lived
        };
        let mut runs: Vec<Century> = std::thread::scope(|s| {
            let threads: Vec<_> = (0..THREADS).map(|_| s.spawn(live)).collect();
            let runs = threads.into_iter();
            runs.flat_map(|t| t.join().expect("lived")).collect()
        });
        runs.sort_by_key(|c| (c.land, c.seed));
        runs
    })
}

fn of(land: Homeland) -> impl Iterator<Item = &'static Century> {
    centuries().iter().filter(move |c| c.land == land)
}

fn is_hunger_death(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Died {
            reason: DeathReason::Starvation | DeathReason::Weakness,
            ..
        }
    )
}

#[test]
fn w1_it_grows() {
    let mut wrong = Vec::new();
    for land in Homeland::ALL {
        let mut grown = 0;
        for run in of(land) {
            let (first, last) = (run.mean(1), run.mean(91));
            let percent = last * 100 / first;
            grown += usize::from(percent >= GROWN_PERCENT);
            let residents = || run.world().months.iter().map(|m| m.residents);
            let (least, most) = (residents().min(), residents().max());
            println!(
                "{}: {first} to {last} residents, {percent} %, {least:?} to {most:?}",
                run.at()
            );
            if residents().any(|n| !(50..=800).contains(&n)) {
                wrong.push(format!("{}: {least:?} to {most:?}", run.at()));
            }
        }
        if grown < SEEDS_THAT_GROW {
            wrong.push(format!("{land}: only {grown} seeds grew"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn w2_it_is_not_a_ladder() {
    let runs = |what: fn(&EventKind) -> bool| {
        let runs = centuries().iter().filter(|c| c.count(what) > 0);
        runs.count()
    };
    let hunger = runs(is_hunger_death);
    let ruin = runs(|k| matches!(k, EventKind::WorkRuined { .. }));
    let mended = runs(|k| matches!(k, EventKind::WorkMended { .. }));
    println!("of 40 runs: hunger kills in {hunger}, ruin in {ruin}, mending in {mended}");
    assert!(hunger >= RUNS_WITH_HUNGER, "hunger killed in {hunger} runs");
    assert!(ruin >= RUNS_WITH_RUIN, "a work fell to ruin in {ruin} runs");
    assert!(mended >= RUNS_WITH_MENDING, "one was mended in {mended}");
}

#[test]
fn w3_every_work_has_its_reasons() {
    let mut works = 0;
    for run in centuries() {
        let log = &run.world().events;
        for e in log.iter() {
            let causes: Vec<&Event> = e.causes.iter().filter_map(|c| log.get(*c)).collect();
            let what = format!("{}: {} {:?}", run.at(), e.id, e.kind);
            match e.kind {
                EventKind::IdeaCame { .. } => {
                    assert_eq!(e.people.len(), 1, "{what} is nobody's");
                    assert!(
                        !causes.is_empty()
                            && causes
                                .iter()
                                .all(|c| c.kind != EventKind::Founding
                                    && e.tick - c.tick <= 13 * YEAR),
                        "{what} cites nothing lived through"
                    );
                }
                EventKind::WorkBegun { work, .. } => {
                    assert!(
                        causes
                            .iter()
                            .any(|c| c.kind == EventKind::IdeaCame { work }),
                        "{what}"
                    );
                    let chain = log.chain_to_origin(e.id);
                    let chain = chain.unwrap_or_else(|| panic!("{what} has no origin"));
                    let last = log.get(chain[chain.len() - 1]).expect("logged");
                    assert!(
                        last.kind.is_outside_force() || last.kind == EventKind::Founding,
                        "{what} ends in {:?}",
                        last.kind
                    );
                    works += 1;
                }
                EventKind::WorkFinished { work, nth, days } => {
                    let begun = |c: &&Event| {
                        matches!(c.kind, EventKind::WorkBegun { work: w, nth: n, .. }
                            if (w, n) == (work, nth))
                    };
                    assert!(causes.iter().any(begun), "{what}");
                    assert!((1..=5 * 360).contains(&days), "{what}");
                }
                EventKind::WorkRuined { .. } | EventKind::WorkWorn { .. } => {
                    let harm = |c: &&Event| {
                        matches!(
                            c.kind,
                            EventKind::GranaryLow { .. }
                                | EventKind::GranaryEmpty
                                | EventKind::Died { .. }
                                | EventKind::Left { .. }
                                | EventKind::LightningStruck { .. }
                        )
                    };
                    assert!(causes.iter().any(harm), "{what} cites {causes:?}");
                }
                EventKind::WorkMended { work, nth } => {
                    let worn = EventKind::WorkWorn { work, nth };
                    assert_eq!(causes.last().map(|c| &c.kind), Some(&worn), "{what}");
                }
                _ => {}
            }
        }
        check_story(run);
    }
    println!(
        "{works} works were begun in {} centuries",
        centuries().len()
    );
}

/// Every work goes through its stages in order, and the log says the same as the
/// state.
fn check_story(run: &Century) {
    let w = run.world();
    let log = &w.events;
    let kind = |e: EventId| log.get(e).map(|e| &e.kind);
    for work in &w.works.built {
        let last = log.iter().rev().find(|e| match e.kind {
            EventKind::WorkBegun { work: k, nth, .. }
            | EventKind::WorkFinished { work: k, nth, .. }
            | EventKind::WorkWorn { work: k, nth }
            | EventKind::WorkMended { work: k, nth }
            | EventKind::WorkRuined { work: k, nth } => (k, nth) == (work.kind, work.nth),
            _ => false,
        });
        assert_eq!(last.map(|e| e.id), Some(work.event), "{}", run.at());
        let stage = match kind(work.event) {
            Some(EventKind::WorkBegun { .. }) => Stage::Building,
            Some(EventKind::WorkRuined { .. }) => Stage::Ruined,
            _ => Stage::Standing,
        };
        assert_eq!(work.stage, stage, "{} {work:?}", run.at());
    }
}

#[test]
fn w5_no_two_lands_build_alike() {
    for run in centuries() {
        let order: Vec<_> = run.finished().iter().map(|(k, _)| k.name()).collect();
        println!("{}: {}", run.at(), order.join(", "));
    }
    for seed in SEEDS {
        let of_seed = centuries().iter().filter(|c| c.seed == seed);
        let orders: BTreeSet<_> = of_seed.map(Century::finished).collect();
        assert_eq!(orders.len(), Homeland::ALL.len(), "seed {seed}");
    }
    for land in Homeland::ALL {
        let orders: BTreeSet<_> = of(land).map(Century::finished).collect();
        assert!(
            orders.len() >= FORMS_OF_A_CENTURY,
            "{land}: only {} ways to build",
            orders.len()
        );
    }
}

/// Law 3 with works in the world: what they cost is paid, nobody is made up.
#[test]
fn w6_the_books_hold_after_a_century_of_building() {
    for run in centuries() {
        assert_eq!(run.world().audit(), Vec::<String>::new(), "{}", run.at());
        assert!(!run.finished().is_empty(), "{} built nothing", run.at());
    }
}

#[test]
fn w6_fixed_ways_build_nothing() {
    for land in Homeland::ALL {
        let mut sim = Sim::found_with(land, 2, Tradition::Fixed).gated();
        sim.advance_years(30);
        assert_eq!(sim.world().works, Works::default(), "{land}");
    }
}
