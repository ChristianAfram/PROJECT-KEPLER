//! Milestone 5: gates B1 and the hash part of B7, and what all of faith rests on.
//! The wording and the numbers are those of `docs/GATES.md`.

use kepler_sim::clock::{DAY, YEAR};
use kepler_sim::gods::{BELIEVES, FIRST_FAVOUR, God, did, price};
use kepler_sim::ledger::Food;
use kepler_sim::save::{Archive, RealmArchive, TRUNK};
use kepler_sim::{Command, EventKind, Homeland, Realm, Roads, Sim, Tradition, WithGods, World};

fn sim(land: Homeland, seed: u64) -> Sim {
    Sim::found_among(land, seed, Tradition::Living, WithGods::On)
}

fn realm(seed: u64) -> Realm {
    Realm::found_among(seed, Tradition::Living, Roads::Open, WithGods::On)
}

fn held(world: &World, god: God) -> i64 {
    world.gods.as_ref().expect("gods").of(god).held()
}

/// What the log says a god must have, and how much of it went out.
fn logged(world: &World, god: God) -> (i64, i64) {
    let moved = world.events.iter().filter_map(|e| e.kind.favour());
    let moved = moved.filter(|(of, _)| *of == god).map(|(_, n)| n);
    let (into, out): (Vec<i64>, Vec<i64>) = moved.partition(|n| *n > 0);
    let (into, out) = (into.iter().sum::<i64>(), -out.iter().sum::<i64>());
    (into - out, out)
}

/// Everything but what remembers that it was asked: nothing of this may change by
/// a power that is refused.
fn untouched(world: &World) -> impl PartialEq + use<> {
    (
        (world.food.clone(), world.water.clone(), world.money.clone()),
        (world.people.clone(), world.households.clone()),
        (
            world.powers.clone(),
            world.works.clone(),
            world.gods.clone(),
        ),
        (world.weather.clone(), world.economy.clone()),
    )
}

/// More than any land's gods can pay for, and small things in between.
const ASKED: [Command; 6] = [
    Command::Rain { mm: 20 },
    Command::GiftGrain { tons: 5 },
    Command::Drought { years: 40 },
    Command::GiftMoney { pounds: 101 },
    Command::Settlers { households: 1 },
    Command::Fever { severity: 3 },
];

#[test]
fn b1_favour_is_what_logged_acts_brought_less_what_powers_cost() {
    std::thread::scope(|s| {
        for lands in Homeland::ALL.chunks(2) {
            s.spawn(move || lands.iter().for_each(|land| b1_in(*land)));
        }
    });
}

fn b1_in(land: Homeland) {
    let mut sim = sim(land, 1);
    let (mut paid, mut refused) = (0, 0);
    for day in 0..10 * 360 {
        if day % 97 == 5 {
            let command = ASKED[day as usize / 97 % ASKED.len()];
            let before = held(sim.world(), God::You);
            sim.apply(command);
            if price(&command) <= before {
                paid += price(&command);
            } else {
                refused += 1;
            }
        }
        sim.advance(DAY);
        for god in God::ALL {
            let (left, out) = logged(sim.world(), god);
            assert_eq!(held(sim.world(), god), left, "{land}, day {day}, {god}");
            assert!(left >= 0, "{land}, day {day}: {god} is in debt");
            if god == God::You {
                assert_eq!(out, paid, "{land}, day {day}");
            }
        }
    }
    assert!(paid > 0 && refused > 0, "{land}: {paid}, {refused}");
    let world = sim.world();
    let kept = |k: &EventKind| matches!(k, EventKind::PowerRefused { god: God::You, .. });
    let kept = world.events.iter().filter(|e| kept(&e.kind)).count();
    assert_eq!(kept, refused);
    assert_eq!(world.audit(), Vec::<String>::new());
}

#[test]
fn b1_a_power_without_favour_is_refused_logged_and_does_nothing() {
    let dear = [
        Command::Drought { years: 2 },
        Command::Rain { mm: 1_000 },
        Command::GiftGrain { tons: 10_000 },
        Command::Cold { years: 2 },
        Command::Fair { years: 2 },
        Command::OpenStores { months: 24 },
        Command::GiftMoney { pounds: 100_000 },
        Command::Settlers { households: 10 },
        Command::Fever { severity: 3 },
    ];
    let mut sim = sim(Homeland::Valley, 1);
    sim.advance(20 * DAY);
    let before = untouched(sim.world());
    for (n, command) in dear.into_iter().enumerate() {
        let events = sim.world().events.len();
        let event = sim.apply(command);
        let w = sim.world();
        assert!(untouched(w) == before, "{command} did something");
        assert_eq!(w.events.len(), events + 1, "{command}");
        let refused = EventKind::PowerRefused {
            god: God::You,
            command,
            price: price(&command),
            held: FIRST_FAVOUR,
        };
        assert_eq!(w.events.get(event).expect("logged").kind, refused);
        assert_eq!((w.commands.len(), w.commands[n].command), (n + 1, command));
    }
    // What is affordable happens, is paid for once, and is known as a god's deed.
    let event = sim.apply(Command::GiftGrain { tons: 5 });
    let w = sim.world();
    assert_eq!(w.food.volume(Food::Gift), 5_000_000);
    assert_eq!(held(w, God::You), FIRST_FAVOUR - 40);
    assert_eq!(held(w, God::Rival), FIRST_FAVOUR);
    assert!(did(&w.events, event, God::You) && !did(&w.events, event, God::Rival));
    let cost = w.events.iter().next_back().expect("an event");
    let paid = EventKind::PowerPaid {
        god: God::You,
        favour: 40,
    };
    assert_eq!((&cost.kind, &cost.causes[..]), (&paid, &[event][..]));
}

/// Hashes after 20 years by the commit before there were gods, 2a9e1e3: the lands
/// alone in the order of `Homeland::ALL`, then all four joined by roads.
const BEFORE_GODS: [(u64, [&str; 5]); 2] = [
    (
        1,
        [
            "2d3d7d2dfc7652c2",
            "60d8310b6223dcc0",
            "698bbfd46ad070f0",
            "8bf8e0d90b3bed85",
            "9da83c0d718439e3",
        ],
    ),
    (
        7,
        [
            "2a859d9d73a0611f",
            "21a307d005569dd5",
            "607729efd4ea6ff3",
            "df341e632e9c27e7",
            "fabca824ea48bdbc",
        ],
    ),
];

#[test]
fn b7_a_world_without_gods_has_the_hash_it_had() {
    let lived = |seed: u64| {
        let mut hashes = Homeland::ALL.map(|land| {
            let mut sim = Sim::found(land, seed);
            sim.advance_years(20);
            sim.hash().to_string()
        });
        let mut realm = Realm::found(seed, Tradition::Living, Roads::Open);
        realm.advance_years(20);
        let mut all = std::mem::take(&mut hashes).to_vec();
        all.push(realm.hash().to_string());
        all
    };
    std::thread::scope(|s| {
        let runs = BEFORE_GODS.map(|(seed, was)| (seed, was, s.spawn(move || lived(seed))));
        for (seed, was, run) in runs {
            assert_eq!(run.join().expect("lived"), was, "seed {seed}");
        }
    });
}

#[test]
fn gods_survive_saving_and_the_past_can_be_lived_again() {
    let mut sim = sim(Homeland::Woods, 5);
    sim.advance_years(2);
    sim.apply(Command::Rain { mm: 30 });
    sim.apply(Command::Drought { years: 9 });
    let split = sim.clone();
    sim.advance_years(2);
    let mut archive = Archive::new(sim.clone());
    archive
        .branch(TRUNK, "past", Some(2 * YEAR))
        .expect("branched");
    let mut archive = Archive::from_bytes(&archive.to_bytes()).expect("readable");
    let mut loaded = archive.sim(TRUNK).expect("trunk");
    assert_eq!(loaded, sim);
    assert_eq!(archive.sim("past").expect("past"), split);
    for sim in [&mut loaded, &mut sim] {
        sim.apply(Command::Heal {
            person: sim.world().residents[0],
        });
        sim.advance_years(1);
    }
    assert_eq!(loaded.hash(), sim.hash());
    // A world without gods is another world.
    let without = Sim::found(Homeland::Woods, 5);
    assert!(archive.put(TRUNK, without).is_err());
}

#[test]
fn one_thread_or_four_and_the_faithful_travel_with_their_faith() {
    let mut one = realm(3);
    one.apply(Homeland::Desert, Command::Drought { years: 1 });
    let mut four = one.clone();
    let mut arrived = 0;
    for _ in 0..15 * 12 {
        one.advance_days(30);
        four.advance_on(4, 30 * DAY);
        assert_eq!(one.audit(), Vec::<String>::new());
        // Somebody on the road goes by what they held at home.
        for traveller in one.road().people() {
            let held = one.beliefs_on_road(traveller.who).expect("beliefs");
            assert!(held.iter().all(|f| one.event(f.trust_why).is_some()));
        }
    }
    for world in one.lands() {
        let gods = world.gods.as_ref().expect("gods");
        let foreign = gods.faith.values().flatten();
        arrived += foreign
            .filter(|f| f.trust_why.land != world.homeland)
            .count();
    }
    assert!(arrived > 0, "nobody brought their faith over the road");
    assert_eq!(one.hash(), four.hash());
    let bytes = RealmArchive::new(one.clone()).to_bytes();
    let read = RealmArchive::from_bytes(&bytes).expect("readable");
    let mut read = read.sim(TRUNK).expect("trunk");
    assert_eq!(read.hash(), one.hash());
    read.advance_on(4, YEAR);
    one.advance_years(1);
    assert_eq!(read.hash(), one.hash());
}

#[test]
fn some_founders_believe_and_children_are_told_by_their_parents() {
    for land in Homeland::ALL {
        let mut sim = sim(land, 2);
        let heads = sim.world().residents.len();
        for god in God::ALL {
            let believers = sim.world().gods.as_ref().expect("gods").believers(god);
            assert!((heads / 3..heads * 2 / 3).contains(&believers), "{land}");
        }
        sim.advance_years(3);
        let world = sim.world();
        let gods = world.gods.as_ref().expect("gods");
        assert!(gods.faith.keys().eq(&world.residents));
        let born = world.events.iter().filter(|e| e.kind == EventKind::Born);
        let mut raised = 0;
        for event in born {
            let child = event.people[0];
            let Some(faith) = gods.faith(child, God::You) else {
                continue; // no longer here
            };
            assert_eq!(faith.trust_why.event, event.id);
            raised += i32::from(faith.trust > 0);
        }
        assert!(raised > 0, "{land}: no child was told of a god");
    }
}

/// Nothing renews any faith here, but children inherit some and pass on less, so in
/// the end nobody believes. The year after that decides it, once for good.
#[test]
fn a_god_is_forgotten_a_year_after_its_last_believer() {
    let mut sim = sim(Homeland::Snow, 4);
    for _ in 0..120 {
        sim.advance_years(1);
        let gods = sim.world().gods.as_ref().expect("gods");
        if God::ALL.iter().all(|g| gods.of(*g).lost.is_some()) {
            break;
        }
    }
    let world = sim.world();
    let gods = world.gods.as_ref().expect("gods");
    for god in God::ALL {
        let standing = gods.of(god);
        let lost = world
            .events
            .get(standing.lost.expect("lost"))
            .expect("logged");
        assert_eq!(lost.kind, EventKind::GodForgotten { god });
        assert_eq!(lost.tick - standing.last_believed, YEAR);
        assert!(lost.causes[0] < lost.id);
        let forgotten = |k: &EventKind| *k == EventKind::GodForgotten { god };
        assert_eq!(
            world.events.iter().filter(|e| forgotten(&e.kind)).count(),
            1
        );
        assert_eq!(gods.believers(god), 0);
    }
    const { assert!(BELIEVES > 200, "strangers have only heard of gods") }
}
