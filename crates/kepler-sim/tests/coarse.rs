//! The coarse model of a settlement against its own laws and against the full one.

use kepler_sim::coarse::Counts;
use kepler_sim::coarse::log::Told;
use kepler_sim::ledger::{Food, Money};
use kepler_sim::{Homeland, Sim, clock};

const YEARS: i64 = 60;

fn counted(land: Homeland, seed: u64) -> Counts {
    Counts::of(Sim::found(land, seed).world())
}

#[test]
fn food_money_water_and_people_balance_every_month() {
    for land in Homeland::ALL {
        for seed in [1, 2] {
            let mut counts = counted(land, seed);
            assert_eq!(counts.audit(), Vec::<String>::new());
            for _ in 0..12 * YEARS {
                counts.step();
                assert_eq!(counts.audit(), Vec::<String>::new(), "{land} {seed}");
            }
            assert_eq!(counts.tick, YEARS * clock::YEAR);
        }
    }
}

#[test]
fn everything_told_has_a_cause_and_the_log_stays_thin() {
    for land in Homeland::ALL {
        let mut counts = counted(land, 3);
        counts.step_years(4 * YEARS);
        let entries = counts.log.entries();
        for (n, entry) in entries.iter().enumerate() {
            let root = matches!(entry.told, Told::Land | Told::Weather { .. });
            assert!(root || entry.causes().count() > 0, "{entry:?}");
            for cause in entry.causes() {
                assert!(cause.index() < n);
                let cause = &entries[cause.index()];
                assert!(cause.day <= entry.day, "{cause:?} caused {entry:?}");
            }
        }
        let a_year = entries.len() as i64 / (4 * YEARS);
        assert!(a_year <= 20, "{land}: {a_year} entries a year");
        let died = |e: &&kepler_sim::coarse::log::Entry| matches!(e.told, Told::Starved { .. });
        let told: i64 = entries
            .iter()
            .filter(died)
            .map(|e| match e.told {
                Told::Starved { heads } => i64::from(heads),
                _ => 0,
            })
            .sum();
        assert_eq!(told, counts.census.starved);
    }
}

/// A settlement can be taken over at any age, not only when it is founded.
#[test]
fn a_lived_in_world_is_counted_as_it_stands() {
    for land in Homeland::ALL {
        let mut sim = Sim::found(land, 4);
        sim.advance(17 * clock::YEAR + 5 * clock::MONTH);
        let world = sim.world();
        let mut counts = Counts::of(world);
        assert_eq!(counts.heads(), world.residents.len() as i64);
        assert_eq!(counts.homes.len(), world.resident_households().count());
        let of_age: u32 = counts.by_age().iter().flatten().sum();
        assert_eq!(i64::from(of_age), counts.heads());
        counts.step_years(5);
        assert_eq!(counts.audit(), Vec::<String>::new());
    }
}

/// Weather comes from the seed alone, so both models have the same.
#[test]
fn the_weather_is_that_of_the_full_world() {
    for land in Homeland::ALL {
        let mut sim = Sim::found(land, 5);
        let mut counts = Counts::of(sim.world());
        for month in 0..12 * 12 {
            sim.advance(clock::MONTH);
            counts.step();
            let weather = &sim.world().weather;
            assert_eq!(weather.regime, counts.sky.regime, "{land} month {month}");
            let off = weather.temperature_c - f64::from(counts.sky.now_mc) / 1000.0;
            assert!(off.abs() < 0.01, "{land} month {month}: off by {off} C");
        }
    }
}

/// Before luck sets them apart, what is earned, bought and eaten is the same.
#[test]
fn the_first_quarter_costs_and_earns_what_it_does_in_the_full_world() {
    for land in Homeland::ALL {
        let mut sim = Sim::found(land, 6);
        let mut counts = Counts::of(sim.world());
        sim.advance(3 * clock::MONTH);
        (0..3).for_each(|_| counts.step());
        let world = sim.world();
        let homes = || world.resident_households().map(|h| h.id);
        let full_purses: i64 = homes().map(|h| world.money.balance(Money::Purse(h))).sum();
        let purses: i64 = counts.homes.iter().map(|h| h.purse).sum();
        let pairs = [
            ("purses", full_purses, purses),
            (
                "treasury",
                world.money.balance(Money::Treasury),
                counts.market.treasury,
            ),
            (
                "store",
                world.food.balance(Food::Granary),
                counts.market.store_g,
            ),
        ];
        for (what, full, coarse) in pairs {
            let off = (coarse - full).abs() * 100 / full;
            println!("{land} {what}: full {full}, coarse {coarse}");
            assert!(off <= 5, "{land} {what}: full {full}, coarse {coarse}");
        }
    }
}
