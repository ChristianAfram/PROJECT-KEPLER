//! Gate L2: peoples who began alike live differently after a century, each for
//! reasons of its own. The wording and the numbers are those of `docs/GATES.md`.
//! That every form has a real effect is measured in `systems::customs`.

mod common;

use std::collections::BTreeSet;
use std::sync::OnceLock;

use kepler_sim::clock::{Tick, YEAR};
use kepler_sim::customs::{CustomKind, FOUNDERS, Form};
use kepler_sim::{EventId, EventKind, Homeland, Sim, Tradition, World};

use common::Gated;

const SEEDS: std::ops::RangeInclusive<u64> = 1..=10;
const YEARS: i64 = 100;
const LEAST_HOLD_YEARS: i64 = 5;
const MEAN_HOLD_YEARS: i64 = 10;
const LONGEST_MEMORY_YEARS: i64 = 15;

struct Century {
    land: Homeland,
    seed: u64,
    sim: Sim,
}

fn centuries() -> &'static [Century] {
    static RUNS: OnceLock<Vec<Century>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let live = |land: Homeland| {
            SEEDS.map(move |seed| {
                let mut sim = Sim::found(land, seed).gated();
                sim.advance_years(YEARS);
                Century { land, seed, sim }
            })
        };
        std::thread::scope(|s| {
            let lands: Vec<_> = Homeland::ALL
                .into_iter()
                .map(|land| s.spawn(move || live(land).collect::<Vec<_>>()))
                .collect();
            let runs = lands.into_iter();
            runs.flat_map(|l| l.join().expect("lived")).collect()
        })
    })
}

/// All changes of one custom, in order.
fn changes(w: &World, of: CustomKind) -> Vec<(Tick, EventId, Form, Form)> {
    let change = |e: &kepler_sim::Event| match e.kind {
        EventKind::CustomChanged { kind, from, to, .. } if kind == of => {
            Some((e.tick, e.id, from, to))
        }
        _ => None,
    };
    w.events.iter().filter_map(change).collect()
}

#[test]
fn l2_every_people_starts_alike() {
    for land in Homeland::ALL {
        let sim = Sim::found(land, 1).gated();
        assert_eq!(sim.world().customs.tradition, Tradition::Living);
        assert_eq!(sim.world().customs.forms(), FOUNDERS, "{land}");
    }
}

#[test]
fn l2_no_two_lands_end_alike() {
    for run in centuries() {
        let forms = run.sim.world().customs.forms();
        println!("{:7} seed {:2}: {forms:?}", run.land.to_string(), run.seed);
    }
    for seed in SEEDS {
        let of_seed = centuries().iter().filter(|c| c.seed == seed);
        let sets: BTreeSet<_> = of_seed.map(|c| c.sim.world().customs.forms()).collect();
        assert_eq!(
            sets.len(),
            Homeland::ALL.len(),
            "seed {seed}: two lands alike"
        );
    }
    for land in Homeland::ALL {
        let of_land = centuries().iter().filter(|c| c.land == land);
        let sets: BTreeSet<_> = of_land.map(|c| c.sim.world().customs.forms()).collect();
        println!("{land}: {} ends for {} seeds", sets.len(), SEEDS.count());
        assert!(sets.len() >= 2, "{land}: every seed ends the same");
    }
}

#[test]
fn l2_every_custom_has_its_reasons() {
    for run in centuries() {
        let (w, at) = (run.sim.world(), format!("{} seed {}", run.land, run.seed));
        for kind in CustomKind::ALL {
            let custom = w.customs.get(kind);
            let chain = w.events.chain_to_origin(custom.event);
            let chain = chain.unwrap_or_else(|| panic!("{at}: {kind:?} has no origin"));
            let last = w.events.get(chain[chain.len() - 1]).expect("logged");
            assert!(
                last.kind.is_outside_force() || last.kind == EventKind::Founding,
                "{at}: {kind:?} ends in {:?}",
                last.kind
            );
            let mut set = 0;
            for (tick, id, ..) in changes(w, kind) {
                let causes = &w.events.get(id).expect("logged").causes;
                let since = set.max(tick - LONGEST_MEMORY_YEARS * YEAR);
                let recent = |c: &EventId| w.events.get(*c).is_some_and(|e| e.tick > since);
                assert!(
                    causes.iter().any(recent),
                    "{at}: {id:?} cites nothing lived through"
                );
                set = tick;
            }
        }
    }
}

#[test]
fn l2_customs_hold_for_years() {
    for land in Homeland::ALL {
        let (mut held, mut turned_back) = (0, 0);
        for run in centuries().iter().filter(|c| c.land == land) {
            for kind in CustomKind::ALL {
                let all = changes(run.sim.world(), kind);
                let (mut set, mut before) = (0, None);
                for &(tick, id, from, to) in &all {
                    let years = (tick - set) / YEAR;
                    assert!(
                        years >= LEAST_HOLD_YEARS,
                        "{land}: {id:?} after {years} years"
                    );
                    turned_back += i32::from(before == Some(to));
                    (set, before) = (tick, Some(from));
                }
                held += all.len() as i64 + 1;
            }
        }
        let lived = SEEDS.count() as i64 * YEARS * CustomKind::ALL.len() as i64;
        println!(
            "{land}: held {} years on average, turned back {turned_back} times",
            lived / held
        );
        assert!(lived / held >= MEAN_HOLD_YEARS);
        assert!(
            turned_back > 0,
            "{land}: nobody ever returned to an old way"
        );
    }
}
