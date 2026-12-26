//! The rival in worlds left to themselves. What it does when faith is set by hand
//! is tested in `systems::rival`, which alone can set it.

mod common;

use common::Gated;
use kepler_sim::clock::{DAY, YEAR};
use kepler_sim::gods::{God, price};
use kepler_sim::ledger::Favour;
use kepler_sim::{Command, EventKind, Homeland, Realm, Roads, Sim, Tradition, WithGods, World};

/// What the rival did: when and what.
fn deeds(world: &World) -> Vec<(i64, Command)> {
    let events = world.events.iter();
    events
        .filter_map(|e| match e.kind {
            EventKind::RivalDeed(command) => Some((e.tick, command)),
            _ => None,
        })
        .collect()
}

fn fair(world: &World, at: &str) {
    let mut last: Option<i64> = None;
    let mut paid = 0;
    for event in world.events.iter() {
        match event.kind {
            EventKind::RivalDeed(command) => {
                assert!(last.is_none_or(|t| event.tick - t >= 20 * DAY), "{at}");
                last = Some(event.tick);
                paid += price(&command);
                assert!(!event.causes.is_empty(), "{at}: {command}");
                let walked = world.events.chain_to_origin(event.id);
                assert!(walked.is_some(), "{at}: no why for {command}");
            }
            EventKind::GodForgotten { god: God::Rival } => last = Some(i64::MAX / 2),
            _ => {}
        }
    }
    let gods = world.gods.as_ref().expect("gods");
    let took = gods.of(God::Rival).favour.volume(Favour::Powers);
    assert_eq!(paid, took, "{at}: not at the table's price");
    assert_eq!(world.audit(), Vec::<String>::new(), "{at}");
}

#[test]
fn it_acts_in_at_least_18_of_20_worlds_of_20_years_and_no_two_alike() {
    let lived = |seed: u64| {
        let land = Homeland::ALL[seed as usize % 4];
        let mut sim = Sim::found_among(land, seed, Tradition::Living, WithGods::On).ordered();
        sim.advance(20 * YEAR);
        fair(sim.world(), &format!("{land} seed {seed}"));
        deeds(sim.world())
    };
    let halves = [1..=10, 11..=20];
    let all: Vec<Vec<(i64, Command)>> = std::thread::scope(|s| {
        let halves = halves.map(|seeds| s.spawn(move || seeds.map(lived).collect::<Vec<_>>()));
        halves.map(|h| h.join().expect("a run failed")).concat()
    });
    let acted = all.iter().filter(|d| !d.is_empty()).count();
    assert!(acted >= 18, "acted in {acted} of 20");
    // The same land, two seeds.
    assert_ne!(all[0], all[4]);
}

#[test]
fn the_same_seed_gives_the_same_rival_on_one_thread_and_four() {
    let lived = |threads: usize| {
        let mut realm =
            Realm::found_among(7, Tradition::Living, Roads::Open, WithGods::On).ordered();
        realm.advance_on(threads, 8 * YEAR);
        let deeds: Vec<_> = realm.lands().iter().map(deeds).collect();
        for land in realm.lands() {
            fair(land, &land.homeland.to_string());
        }
        (realm.hash(), deeds)
    };
    let (one, four) = (lived(1), lived(4));
    assert!(one.1.iter().any(|d| !d.is_empty()));
    assert!(one == four);
}
