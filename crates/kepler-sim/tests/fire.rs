//! Gate F1: a struck house burns, its people live, a fire takes food only
//! through `Food::Burnt`, and storms set fires without the player, rarely.
//! Gate F2 for the three powers is in `powers.rs`; what a stroke does to works
//! is tested with the fire system.

mod common;

use kepler_sim::clock::{DAY, YEAR};
use kepler_sim::commands::Mark;
use kepler_sim::gods::{God, did};
use kepler_sim::ids::HouseholdId;
use kepler_sim::ledger::Food;
use kepler_sim::world::Regime;
use kepler_sim::{Command, EventId, EventKind, Homeland, Sim, Tradition, World};

use common::Gated;

/// Every account of food but `Burnt` and the pantries and store it takes from.
const OTHER_FOOD: [Food; 15] = [
    Food::Founding,
    Food::Harvest,
    Food::Gift,
    Food::CarriedIn,
    Food::Eaten,
    Food::Spoiled,
    Food::Sown,
    Food::Exported,
    Food::CarriedOut,
    Food::Hunted,
    Food::Gathered,
    Food::Fished,
    Food::Slaughtered,
    Food::Dates,
    Food::Bought,
];

fn sound(w: &World) {
    assert_eq!(w.audit(), Vec::<String>::new(), "seed {}", w.seed);
}

/// A village in the first months of a drought.
fn parched(seed: u64) -> Sim {
    let mut sim = Sim::new(seed).ordered();
    sim.apply(Command::Drought { years: 2 });
    sim.advance_days(150);
    sim
}

/// Strike house after house until one burns. The command, the house and the
/// world just before.
fn set_alight(sim: &mut Sim) -> (EventId, HouseholdId, World) {
    let homes: Vec<(HouseholdId, u32)> = sim
        .world()
        .resident_households()
        .filter_map(|h| Some((h.id, h.plot?)))
        .collect();
    for (home, plot) in homes {
        let before = sim.world().clone();
        let command = sim.apply(Command::Strike {
            at: Mark::Home(plot),
        });
        if sim.world().works.is_burnt(plot) {
            return (command, home, before);
        }
    }
    panic!("no house of a parched village would burn");
}

#[test]
fn a_struck_house_burns_and_takes_only_what_was_in_it() {
    for seed in 1..=5 {
        let mut sim = parched(seed);
        let (command, home, before) = set_alight(&mut sim);
        let w = sim.world();
        let plot = w.household(home).plot.expect("they keep their plot");
        let first = w.works.burnt[0];
        assert_eq!(first.plot, plot);
        assert!(first.left > 0);

        let fire = w.events.get(first.event).unwrap();
        assert_eq!(fire.kind, EventKind::HouseBurned);
        assert_eq!(fire.household, Some(home));
        let stroke = w.events.get(fire.causes[0]).unwrap();
        assert!(matches!(stroke.kind, EventKind::LightningStruck { .. }));
        assert_eq!(stroke.causes, [command]);
        assert_eq!(before.weather.regime, Regime::Drought);
        assert_eq!(fire.causes[1], before.weather.regime_event);

        let mut lost = 0;
        for burnt in &w.works.burnt {
            let struck = before.resident_households();
            let house = struck.map(|h| h.id).find(|h| {
                let now = w.household(*h);
                now.plot == Some(burnt.plot)
            });
            let house = house.expect("a lived-in house");
            lost += before.food.balance(Food::Pantry(house));
            assert_eq!(w.food.balance(Food::Pantry(house)), 0);
            for p in &w.household(house).members {
                let (was, is) = (before.person(*p).health, w.person(*p).health);
                assert!(w.person(*p).is_resident());
                assert!(is <= was && is >= was.min(500), "{p}: {was} to {is}");
                assert!(is < was || was <= 500, "{p} unhurt");
            }
        }
        assert!(lost > 0);
        assert_eq!(
            w.food.volume(Food::Burnt) - before.food.volume(Food::Burnt),
            lost
        );
        for account in OTHER_FOOD {
            assert_eq!(
                w.food.volume(account),
                before.food.volume(account),
                "{account:?}"
            );
        }
        sound(w);

        // Those of the other houses are untouched.
        let burnt: Vec<u32> = w.works.burnt.iter().map(|b| b.plot).collect();
        for h in before.resident_households() {
            if !burnt.iter().any(|p| h.plot == Some(*p)) {
                assert_eq!(w.household(h.id), h);
                let pantry = Food::Pantry(h.id);
                assert_eq!(w.food.balance(pantry), before.food.balance(pantry));
                for p in &h.members {
                    assert_eq!(w.person(*p), before.person(*p));
                }
            }
        }
    }
}

#[test]
fn a_burnt_house_is_lived_through_and_given_to_nobody_else() {
    for seed in 1..=5 {
        let mut sim = parched(seed);
        let (_, home, _) = set_alight(&mut sim);
        let fire = sim.world().works.burnt[0];
        for _ in 0..YEAR / DAY {
            sim.advance(DAY);
            let w = sim.world();
            sound(w);
            if w.works.is_burnt(fire.plot) {
                let holder = w.resident_households().find(|h| h.plot == Some(fire.plot));
                assert!(holder.is_none_or(|h| h.id == home), "seed {seed}");
                assert_ne!(w.free_plot(), Some(fire.plot));
            }
        }
        // Burnt until work has been done on it, and then it is told.
        let w = sim.world();
        let rebuilt = |e: &kepler_sim::Event| {
            e.kind == EventKind::HouseRebuilt && e.causes.contains(&fire.event)
        };
        assert!(!w.works.is_burnt(fire.plot), "seed {seed}");
        assert!(w.events.iter().any(rebuilt), "seed {seed}");
    }
}

/// The player can strike there too, and people build houses whatever their ways.
#[test]
fn a_burnt_house_stands_again_where_the_ways_are_fixed() {
    for land in Homeland::ALL {
        let mut sim = Sim::found_with(land, 2, Tradition::Fixed).ordered();
        sim.advance_days(150);
        set_alight(&mut sim);
        sim.advance_years(1);
        let w = sim.world();
        assert!(w.works.burnt.is_empty(), "{land}");
        assert!(w.works.built.is_empty() && w.works.idea.is_none(), "{land}");
        let mut events = w.events.iter();
        assert!(events.any(|e| e.kind == EventKind::HouseRebuilt), "{land}");
        sound(w);
    }
}

#[test]
fn a_struck_store_loses_part_of_itself_through_the_burnt_account() {
    for seed in 1..=10 {
        let mut sim = Sim::new(seed).ordered();
        sim.advance_years(1);
        let before = sim.world().clone();
        let command = sim.apply(Command::Strike { at: Mark::Store });
        let w = sim.world();
        let held = before.food.balance(Food::Granary);
        let lost = held - w.food.balance(Food::Granary);
        assert!(
            (held * 5 / 100..=held * 25 / 100).contains(&lost) && lost > 0,
            "{lost} of {held}"
        );
        assert_eq!(w.food.volume(Food::Burnt), lost);
        let told = w.events.iter().next_back().unwrap();
        assert_eq!(told.kind, EventKind::StoreBurned { grams: lost });
        let stroke = w.events.get(told.causes[0]).unwrap();
        assert_eq!(stroke.causes, [command]);
        assert_eq!(w.households, before.households);
        assert_eq!(w.people, before.people);
        sound(w);
    }
}

#[test]
fn storms_set_houses_alight_without_the_player_and_rarely() {
    const YEARS: i64 = 50;
    let lived: Vec<(usize, usize)> = std::thread::scope(|s| {
        let runs: Vec<_> = (1..=6)
            .map(|seed| {
                s.spawn(move || {
                    let mut sim = Sim::new(seed).gated();
                    sim.advance_years(YEARS);
                    let w = sim.world();
                    sound(w);
                    let mut houses = 0;
                    for e in w.events.iter() {
                        let cause = |n: usize| w.events.get(e.causes[n]).unwrap();
                        match e.kind {
                            EventKind::LightningStruck { .. } => assert!(
                                matches!(
                                    cause(0).kind,
                                    EventKind::HeavyRain { .. } | EventKind::RivalDeed(_)
                                ),
                                "seed {seed}"
                            ),
                            // Only storms are counted, not the rival where there is one.
                            EventKind::HouseBurned if !did(&w.events, e.id, God::Rival) => {
                                houses += 1
                            }
                            _ => {}
                        }
                    }
                    let strokes = w
                        .events
                        .iter()
                        .filter(|e| matches!(e.kind, EventKind::LightningStruck { .. }));
                    (strokes.count(), houses)
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let houses: usize = lived.iter().map(|r| r.1).sum();
    let years = lived.len() as i64 * YEARS;
    println!("(strokes, houses burned) in {YEARS} years: {lived:?}");
    let apart = years / houses.max(1) as i64;
    assert!(
        (8..=40).contains(&apart),
        "one house in {apart} years, {houses} in {years}"
    );
}

#[test]
fn where_the_ways_are_fixed_no_storm_sets_fire() {
    let mut sim = Sim::found_with(kepler_sim::Homeland::Valley, 1, Tradition::Fixed).gated();
    sim.advance_years(50);
    let struck = |e: &kepler_sim::Event| matches!(e.kind, EventKind::LightningStruck { .. });
    assert!(!sim.world().events.iter().any(struck));
}
