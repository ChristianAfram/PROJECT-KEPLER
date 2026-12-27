//! Gate P6: the chronicle is true, and aims are measured from the state alone.

mod common;
mod players;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::time::Instant;

use common::Gated;
use kepler_sim::chronicle::{Aim, Chronicler, Entry, EntryKind, of_realm, of_world};
use kepler_sim::clock::{DAY, MONTH, Tick, YEAR};
use kepler_sim::events::{DeathReason, LeaveReason};
use kepler_sim::gods::{God, did};
use kepler_sim::save::{RealmArchive, TRUNK};
use kepler_sim::{
    Command, Event, EventId, EventKind, Homeland, Realm, Roads, Sim, Tradition, WithGods, World,
};
use players::Player;

const YEARS: i64 = 50;

struct Run {
    seed: u64,
    realm: Realm,
    /// The chronicle as it stood halfway, and the reader that told it.
    halfway: Vec<Entry>,
    /// Read bit by bit all the way.
    chronicler: Chronicler,
}

/// Seed 11 and 12 are worlds in which the player meddles.
fn run(seed: u64) -> Run {
    let mut realm = Realm::found(seed, Tradition::Living, Roads::Open).ordered();
    let mut chronicler = Chronicler::default();
    let mut halfway = Vec::new();
    for month in 0..YEARS * 12 {
        if seed > 10 {
            let land = Homeland::ALL[(month / 12 % 4) as usize];
            let command = match month {
                30 => Some(Command::Drought { years: 3 }),
                126 => Some(Command::GiftGrain { tons: 40 }),
                130 => Some(Command::Rain { mm: 80 }),
                131 => Some(Command::Rain { mm: 80 }),
                300 => Some(Command::Cold { years: 4 }),
                200 => Some(Command::Fever { severity: 3 }),
                210 => Some(Command::Settlers { households: 4 }),
                220 => Some(Command::OpenStores { months: 12 }),
                230 => Some(Command::GiftMoney { pounds: 500 }),
                240 => Some(Command::Fair { years: 2 }),
                420 => Some(Command::Fever { severity: 1 }),
                590 => Some(Command::Drought { years: 2 }),
                _ => None,
            };
            if let Some(command) = command {
                realm.apply(land, command);
                // The viewer reads at once, at the very end of the month before.
                chronicler.read(realm.lands());
            }
        }
        realm.advance(MONTH);
        chronicler.read(realm.lands());
        if month == YEARS * 6 {
            halfway = of_realm(&realm);
        }
    }
    Run {
        seed,
        realm,
        halfway,
        chronicler,
    }
}

fn runs() -> &'static [Run] {
    static RUNS: OnceLock<Vec<Run>> = OnceLock::new();
    RUNS.get_or_init(|| {
        std::thread::scope(|s| {
            let handles: Vec<_> = (1..=14).map(|seed| s.spawn(move || run(seed))).collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("a world panicked"))
                .collect()
        })
    })
}

fn chronicles() -> impl Iterator<Item = (&'static Run, Vec<Entry>)> {
    runs().iter().map(|run| (run, of_realm(&run.realm)))
}

#[test]
fn every_entry_cites_what_happened_within_its_time() {
    for (run, entries) in chronicles() {
        cites_what_happened(run.seed, &run.realm, entries);
    }
}

fn cites_what_happened(seed: u64, realm: &Realm, entries: Vec<Entry>) {
    let now = realm.tick();
    assert!(entries.windows(2).all(|w| w[0].tick <= w[1].tick));
    for entry in entries {
        let what = format!("seed {seed}: {} {}", entry.land, entry.title);
        assert!(entry.tick <= entry.until && entry.until <= now, "{what}");
        assert!(!entry.events.is_empty(), "{what}");
        assert!(!entry.title.is_empty() && !entry.text.is_empty(), "{what}");
        let world = realm.land(entry.land);
        let mut named = BTreeSet::new();
        for id in &entry.events {
            let event = world.events.get(*id).unwrap_or_else(|| panic!("{what}"));
            assert!(
                (entry.tick..=entry.until).contains(&event.tick),
                "{what}: {id} at {} is outside {}..{}",
                event.tick,
                entry.tick,
                entry.until
            );
            named.extend(event.people.iter().copied());
        }
        for cause in &entry.causes {
            assert!(realm.event(*cause).is_some(), "{what}: {cause}");
        }
        for person in &entry.people {
            assert!(named.contains(person), "{what}: {person} is not cited");
            let name = world.person(*person).name();
            assert!(entry.text.contains(&name), "{what}: {name} is not named");
        }
    }
}

fn people(n: usize) -> String {
    if n == 1 {
        "1 person".into()
    } else {
        format!("{n} people")
    }
}

/// Deaths by hunger and people gone for want of food, counted here afresh.
fn hunger_count(world: &World, from: Tick, to: Tick) -> (usize, usize) {
    let (mut died, mut left) = (0, 0);
    for event in world.events.iter() {
        if !(from..=to).contains(&event.tick) {
            continue;
        }
        match event.kind {
            EventKind::Died {
                reason: DeathReason::Starvation | DeathReason::Weakness,
                ..
            } => died += 1,
            EventKind::Left {
                reason: LeaveReason::Hunger,
            } => left += event.people.len(),
            _ => {}
        }
    }
    (died, left)
}

#[test]
fn every_number_of_a_hunger_is_the_logs() {
    let mut seen = 0;
    for (run, entries) in chronicles() {
        for entry in entries.iter().filter(|e| e.kind == EntryKind::Hunger) {
            seen += 1;
            let world = run.realm.land(entry.land);
            let (died, left) = hunger_count(world, entry.tick, entry.until);
            let text = &entry.text;
            let what = format!("seed {}: {} {text}", run.seed, entry.title);
            let said_died = match died {
                0 => "nobody died of hunger".to_string(),
                n => format!("{} died of hunger", people(n)),
            };
            let said_left = match left {
                0 => "nobody left for want of food".to_string(),
                n => format!("{} left for want of food", people(n)),
            };
            assert!(text.contains(&format!(", {said_died}")), "{what}");
            assert!(text.contains(&format!("; {said_left}.")), "{what}");
            let lasted = entry.until - entry.tick;
            let span = if lasted < 2 * MONTH {
                format!("{} day", lasted / DAY)
            } else if lasted < 2 * YEAR {
                format!("{} month", lasted / MONTH)
            } else {
                format!("{} year", lasted / YEAR)
            };
            assert!(text.contains(&format!("n {span}")), "{what}: {span}");
            assert_eq!(entry.weighty, died > 0, "{what}");
        }
    }
    assert!(seen > 100, "only {seen} hungers to check");
}

fn of_hunger(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Died {
            reason: DeathReason::Starvation | DeathReason::Weakness,
            ..
        }
    )
}

#[test]
fn nobody_who_dies_of_hunger_is_left_out() {
    let mut dead = 0;
    for (run, entries) in chronicles() {
        for world in run.realm.lands() {
            let hungers: Vec<_> = entries
                .iter()
                .filter(|e| e.kind == EntryKind::Hunger && e.land == world.homeland)
                .collect();
            for death in world.events.iter().filter(|e| of_hunger(&e.kind)) {
                dead += 1;
                let told = |e: &&&Entry| (e.tick..=e.until).contains(&death.tick);
                assert!(
                    hungers.iter().any(|e| told(&e)),
                    "seed {} {}: {} is in no story",
                    run.seed,
                    world.homeland,
                    death.id
                );
            }
        }
    }
    assert!(dead > 100, "only {dead} died of hunger");
}

fn makes_better(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::HungerEnded
            | EventKind::HouseholdFed
            | EventKind::GranaryRecovered { .. }
            | EventKind::PriceFell { .. }
            | EventKind::WorkReturned
    )
}

/// Whether `relief` lies behind `from` with nothing but betterment on the way.
fn eased_by(world: &World, from: EventId, relief: EventId) -> bool {
    let event = world.events.get(from).expect("logged");
    from == relief
        || makes_better(&event.kind) && event.causes.iter().any(|c| eased_by(world, *c, relief))
}

/// If an ended hunger says what ended it, it is right. Returns whether it does.
fn ending_is_true(world: &World, entry: &Entry) -> bool {
    const MOST: Tick = 60 * DAY;
    let Some((_, how)) = entry.text.split_once(" It ended ") else {
        return false;
    };
    if entry.going || how.starts_with("only when") {
        return false;
    }
    let what = format!(
        "{} seed {}: {} {}",
        entry.land, world.seed, entry.title, entry.text
    );
    let get = |id: EventId| world.events.get(id).expect("logged");
    let credited = get(entry.causes.last().expect("a cause").event);
    let last = *entry.events.last().expect("an end");
    assert!(
        eased_by(world, last, credited.id),
        "{what}: no cause of the end"
    );
    assert!(credited.tick >= entry.tick, "{what}: before it began");
    let cites_sowing = |e: &Event| {
        let mut causes = e.causes.iter();
        causes.any(|c| matches!(get(*c).kind, EventKind::FieldsSown { .. }))
    };
    let fits = match how {
        "with your gift of grain." => {
            matches!(credited.kind, EventKind::Command(Command::GiftGrain { .. }))
        }
        "with your gift of silver." => {
            matches!(credited.kind, EventKind::Command(Command::GiftMoney { .. }))
        }
        "thanks to the stores you opened." => {
            assert!(matches!(
                credited.kind,
                EventKind::Command(Command::OpenStores { .. })
            ));
            return true;
        }
        "when a caravan brought grain." => matches!(
            credited.kind,
            EventKind::CaravanSold { .. } | EventKind::CaravanCame { .. }
        ),
        "with the harvest." => matches!(credited.kind, EventKind::HarvestDone { .. }),
        "as the new harvest came in." => cites_sowing(credited),
        "when food came in from the wild and the herds." => {
            matches!(credited.kind, EventKind::FoodWon { .. })
        }
        "when work paid for food again." => credited.kind == EventKind::WorkReturned,
        _ => panic!("{what}: unknown words"),
    };
    assert!(fits, "{what}: {credited:?}");
    let days = (entry.until - credited.tick) / DAY;
    assert!(
        entry.until - credited.tick <= MOST,
        "{what}: {days} days before"
    );
    let blamed = world.events.iter().find(|e| {
        !makes_better(&e.kind)
            && e.id < last
            && e.causes.contains(&credited.id)
            && matches!(
                e.kind,
                EventKind::GranaryLow { .. }
                    | EventKind::GranaryEmpty
                    | EventKind::HouseholdShort { .. }
                    | EventKind::WentHungry
            )
    });
    assert!(blamed.is_none(), "{what}: brought {blamed:?} too");
    true
}

#[test]
fn a_hunger_ends_with_what_ended_it_or_says_nothing_of_it() {
    let mut told = 0;
    for (run, entries) in chronicles() {
        for entry in entries.iter().filter(|e| e.kind == EntryKind::Hunger) {
            told += usize::from(ending_is_true(run.realm.land(entry.land), entry));
        }
    }
    assert!(told > 50, "only {told} ends are explained");
}

/// Stories of hunger over by the end, `after` ticks into a drought of three years.
fn relieved(land: Homeland, seed: u64, after: Tick, command: Command) -> (Sim, Vec<Entry>) {
    let mut sim = Sim::found(land, seed).ordered();
    sim.advance(4 * YEAR);
    sim.apply(Command::Drought { years: 3 });
    sim.advance(after);
    sim.apply(command);
    sim.advance(4 * YEAR);
    let mut entries = of_world(sim.world());
    entries.retain(|e| e.kind == EntryKind::Hunger && !e.going);
    (sim, entries)
}

#[test]
fn an_order_is_thanked_for_the_end_of_a_hunger_only_if_it_brought_it() {
    let stores = Command::OpenStores { months: 6 };
    // The stores were shut again long before it ended, which most often is with the
    // harvest. Where somebody without work went hungry long after it, nothing is said.
    let (mut lived_through, mut harvests) = (0, 0);
    for seed in 1..=10 {
        let (sim, entries) = relieved(Homeland::Valley, seed, 480 * DAY, stores);
        let Some(long) = entries.iter().max_by_key(|e| e.until - e.tick) else {
            continue;
        };
        lived_through += 1;
        let told = ending_is_true(sim.world(), long);
        assert!(!long.text.contains("stores you opened"), "{}", long.text);
        harvests += usize::from(told && long.text.ends_with("the new harvest came in."));
    }
    println!("{harvests} of {lived_through} ended with the harvest");
    assert!(lived_through >= 9, "a hunger in {lived_through} of 10 only");
    assert!(harvests > 5, "{harvests}");

    let orders = [
        (Command::OpenStores { months: 24 }, "stores you opened"),
        (Command::GiftGrain { tons: 60 }, "gift of grain"),
    ];
    for (command, words) in orders {
        let thanked: usize = std::thread::scope(|s| {
            let runs = Homeland::ALL.map(|land| {
                s.spawn(move || {
                    let mut thanked = 0;
                    for seed in 1..=10 {
                        let (sim, entries) = relieved(land, seed, 480 * DAY, command);
                        for entry in entries {
                            let told = ending_is_true(sim.world(), &entry);
                            thanked += usize::from(told && entry.text.contains(words));
                        }
                    }
                    thanked
                })
            });
            let runs = runs.into_iter().map(|r| r.join());
            runs.map(|r| r.expect("a run panicked")).sum()
        });
        println!("{command}: thanked {thanked} times");
        assert!(thanked > 0, "{command} is never thanked");
    }
}

#[test]
fn a_story_of_several_fevers_cites_all_who_sent_them() {
    let mut sim = Sim::new(1);
    sim.advance(400 * DAY);
    let mut orders = Vec::new();
    for severity in [1, 3, 2] {
        orders.push(sim.apply(Command::Fever { severity }));
        sim.advance(12 * DAY + 5);
    }
    sim.advance(200 * DAY);
    let world = sim.world();
    let entries = of_world(world);
    let mut fevers = entries.iter().filter(|e| e.kind == EntryKind::Fever);
    let fever = fevers.next().expect("a fever");
    assert!(fevers.next().is_none(), "one story");
    let cited: Vec<EventId> = fever.causes.iter().map(|c| c.event).collect();
    assert_eq!(cited, orders);
}

#[test]
fn every_number_of_a_fever_is_the_logs() {
    let (mut seen, mut deadly) = (0, 0);
    for (run, entries) in chronicles() {
        for land in Homeland::ALL {
            let world = run.realm.land(land);
            let fevers: Vec<_> = entries
                .iter()
                .filter(|e| e.kind == EntryKind::Fever && e.land == land)
                .collect();
            // Nobody who fell ill or died of it is left out.
            let count = |from: Tick, to: Tick, is: &dyn Fn(&EventKind) -> bool| {
                let within = world
                    .events
                    .iter()
                    .filter(|e| (from..=to).contains(&e.tick));
                within.filter(|e| is(&e.kind)).count()
            };
            let fell_ill = |k: &EventKind| *k == EventKind::FellIll;
            let of_fever = |k: &EventKind| {
                matches!(
                    k,
                    EventKind::Died {
                        reason: DeathReason::Fever,
                        ..
                    }
                )
            };
            let mut told = 0;
            for entry in fevers {
                let ill = count(entry.tick, entry.until, &fell_ill);
                let died = count(entry.tick, entry.until, &of_fever);
                told += ill;
                seen += 1;
                deadly += usize::from(died > 0);
                let text = &entry.text;
                let what = format!("seed {}: {} {text}", run.seed, entry.title);
                assert!(
                    text.contains(&format!(", {} fell ill", people(ill))),
                    "{what}"
                );
                let said = match died {
                    0 => "nobody died of it".to_string(),
                    n => format!("{} died of it", people(n)),
                };
                assert!(text.contains(&format!("; {said}")), "{what}");
                assert_eq!(entry.weighty, died > 0, "{what}");
            }
            assert_eq!(told, count(0, run.realm.tick(), &fell_ill), "{land}");
        }
    }
    assert!(seen >= 4 && deadly > 0, "{seen} fevers, {deadly} deadly");
}

#[test]
fn settlers_are_told_with_the_order_that_sent_them() {
    let run = &runs()[10];
    let entries = of_realm(&run.realm);
    let entry = entries
        .iter()
        .find(|e| e.title.starts_with("The settlers"))
        .expect("the order");
    let world = run.realm.land(entry.land);
    let order = entry.events[0];
    let mut people = 0;
    let mut found = None;
    for event in world.events.iter().filter(|e| e.causes.contains(&order)) {
        match event.kind {
            EventKind::Arrived { .. } => people += event.people.len(),
            EventKind::SettlersCame { households, of } => found = Some((households, of)),
            _ => {}
        }
    }
    let (households, of) = found.expect("an answer to the order");
    let said = format!("{households} of {of} households found a place, {people} people in all.");
    assert!(entry.text.contains(&said), "{}", entry.text);
}

/// The other numbers, against the events and rows they were taken from.
#[test]
fn counts_of_years_harvests_and_villages_are_true() {
    let mut seen = BTreeMap::new();
    for (run, entries) in chronicles() {
        for entry in entries {
            let world = run.realm.land(entry.land);
            let first = world.events.get(entry.events[0]).expect("cited");
            let row = world.months.iter().find(|r| r.tick == entry.until);
            let year = |is: &dyn Fn(&EventKind) -> Option<usize>| -> usize {
                let of_year = |e: &&kepler_sim::Event| {
                    // Who died away from the village is not in its count.
                    !e.approximate && e.tick > entry.until - YEAR && e.tick <= entry.until
                };
                let events = world.events.iter().filter(of_year);
                events.filter_map(|e| is(&e.kind).map(|_| 1)).sum()
            };
            let number: i64 = match entry.kind {
                EntryKind::Births => year(&|k| (*k == EventKind::Born).then_some(1)) as i64,
                EntryKind::Deaths => {
                    year(&|k| matches!(k, EventKind::Died { .. }).then_some(1)) as i64
                }
                EntryKind::Grown | EntryKind::Shrunk => i64::from(row.expect("a month").residents),
                EntryKind::Decade => i64::from(row.expect("a month").residents),
                EntryKind::GreatHarvest | EntryKind::ThinHarvest => {
                    let EventKind::HarvestDone { grams, .. } = first.kind else {
                        panic!("{} cites no harvest", entry.title);
                    };
                    let said = format!("{:.1} t", grams as f64 / 1e6);
                    assert!(entry.text.contains(&said), "{}", entry.text);
                    let beaten = world
                        .events
                        .iter()
                        .take_while(|e| e.id < first.id)
                        .filter_map(|e| match e.kind {
                            EventKind::HarvestDone { grams: g, .. } => Some(g),
                            _ => None,
                        });
                    for earlier in beaten {
                        match entry.kind {
                            EntryKind::GreatHarvest => assert!(grams > earlier),
                            _ => assert!(grams < earlier),
                        }
                    }
                    *seen.entry(entry.kind).or_insert(0) += 1;
                    continue;
                }
                _ => continue,
            };
            *seen.entry(entry.kind).or_insert(0) += 1;
            let words: Vec<&str> = entry.text.split(' ').collect();
            assert!(
                words.contains(&number.to_string().as_str()),
                "seed {}: {} should say {number}: {}",
                run.seed,
                entry.title,
                entry.text
            );
        }
    }
    for kind in [
        EntryKind::Births,
        EntryKind::Deaths,
        EntryKind::Grown,
        EntryKind::Decade,
        EntryKind::GreatHarvest,
        EntryKind::ThinHarvest,
    ] {
        assert!(seen.contains_key(&kind), "no {kind:?} to check");
    }
}

#[test]
fn the_oldest_to_die_is_older_than_the_dead_before() {
    let mut seen = 0;
    for (run, entries) in chronicles() {
        for entry in entries.iter().filter(|e| e.kind == EntryKind::Oldest) {
            seen += 1;
            let world = run.realm.land(entry.land);
            let ages = |e: &Event| match e.kind {
                EventKind::Died { age, .. } => Some(age),
                _ => None,
            };
            let death = world.events.get(entry.events[0]).expect("cited");
            let age = ages(death).expect("a death");
            let before = world.events.iter().take_while(|e| e.id < death.id);
            assert!(before.filter_map(ages).all(|a| a < age), "{}", entry.text);
            // Somebody older may well be alive, so no more than this is said.
            let said = format!("died at {age}, older than anybody who had died in ");
            assert!(entry.text.contains(&said), "{}", entry.text);
        }
    }
    assert!(seen > 20, "only {seen}");
}

#[test]
fn a_dying_land_is_told_truly_too() {
    let mut kinds = BTreeSet::new();
    let mut deserted = false;
    for (land, seed) in [
        (Homeland::Snow, 1),
        (Homeland::Snow, 3),
        (Homeland::Woods, 4),
    ] {
        let mut sim = Sim::found(land, seed).ordered();
        for half_year in 0..120 {
            if half_year < 80 {
                sim.apply(Command::Fever { severity: 3 });
                sim.apply(Command::Cold { years: 1 });
            }
            sim.advance(YEAR / 2);
            deserted |= sim.world().residents.is_empty();
        }
        let world = sim.world();
        for entry in of_world(world) {
            let what = format!("{land} {seed}: {}: {}", entry.title, entry.text);
            kinds.insert(entry.kind);
            for id in &entry.events {
                let at = world.events.get(*id).expect("cited").tick;
                assert!((entry.tick..=entry.until).contains(&at), "{what}");
            }
            if entry.kind == EntryKind::Decade {
                assert!(entry.until - entry.tick < 10 * YEAR, "{what}");
            }
            let words: Vec<&str> = entry.text.split([' ', ',', ';', '.', ':']).collect();
            for pair in words.windows(2) {
                let many = ["people", "households", "children"].contains(&pair[1]);
                let one = ["person", "household", "child"].contains(&pair[1]);
                assert!(!(many && ["0", "1"].contains(&pair[0])), "{what}");
                let number = pair[0].parse::<u32>();
                assert!(!(one && number.is_ok_and(|n| n != 1)), "{what}");
            }
        }
    }
    assert!(deserted, "no land lost everybody");
    assert!(kinds.contains(&EntryKind::Decade) && kinds.contains(&EntryKind::Shrunk));
}

#[test]
fn between_one_and_eight_entries_a_land_and_year_and_no_title_twice() {
    for (run, entries) in chronicles() {
        let rate = entries.len() as f64 / (4 * YEARS) as f64;
        println!("seed {}: {rate:.2} entries a land and year", run.seed);
        assert!((1.0..=8.0).contains(&rate), "seed {}: {rate}", run.seed);
        let mut titles = BTreeSet::new();
        for entry in &entries {
            assert!(
                titles.insert((entry.land, entry.title.clone())),
                "seed {}: twice {}",
                run.seed,
                entry.title
            );
        }
    }
}

#[test]
fn the_same_world_gives_the_same_chronicle_and_the_past_stays_told() {
    for (run, entries) in chronicles() {
        let hash = run.realm.hash();
        assert_eq!(entries, of_realm(&run.realm));
        assert_eq!(hash, run.realm.hash(), "reading changes nothing");
        // Read bit by bit or at once.
        let lands = run.realm.lands();
        let bit_by_bit = run.chronicler.entries(lands, Some(&run.realm));
        assert_eq!(entries, bit_by_bit, "seed {}", run.seed);
        for old in run.halfway.iter().filter(|e| !e.going) {
            assert!(entries.contains(old), "seed {}: {old:?}", run.seed);
        }
    }
}

#[test]
fn an_order_given_as_a_month_ends_is_read_alike_bit_by_bit_and_at_once() {
    let read_on =
        |seed: u64, months: usize, order: &dyn Fn(usize) -> Option<(Homeland, Command)>| {
            let mut realm = Realm::found(seed, Tradition::Living, Roads::Open).ordered();
            let mut chronicler = Chronicler::default();
            for month in 1..=months {
                realm.advance(MONTH);
                chronicler.read(realm.lands());
                if let Some((land, command)) = order(month) {
                    realm.apply(land, command);
                    chronicler.read(realm.lands());
                }
                let stepwise = chronicler.entries(realm.lands(), Some(&realm));
                assert_eq!(stepwise, of_realm(&realm), "seed {seed} month {month}");
            }
        };
    // Those of the valley grow to 250 in this month, before the settlers come.
    let settlers = Command::Settlers { households: 3 };
    read_on(1, 30, &|month| {
        (month == 29).then_some((Homeland::Valley, settlers))
    });
    for seed in 1..=3 {
        read_on(seed, 120, &|month| {
            let command = match month % 8 {
                0..4 => settlers,
                _ => Command::Fever { severity: 1 },
            };
            Some((Homeland::ALL[month % 4], command))
        });
    }
}

#[test]
fn a_reader_that_goes_back_forgets_the_future() {
    let slice = std::slice::from_ref::<World>;
    for land in Homeland::ALL {
        let mut sim = Sim::found(land, 1).ordered();
        sim.advance(20 * DAY);
        sim.apply(Command::Rain { mm: 5 });
        for day in 21..1130 {
            let before = sim.clone();
            sim.advance(DAY);
            let mut chronicler = Chronicler::default();
            chronicler.read(slice(sim.world()));
            chronicler.read(slice(before.world()));
            let told = chronicler.entries(slice(before.world()), None);
            assert_eq!(
                told,
                of_world(before.world()),
                "{land}, back from day {day}"
            );
        }
    }

    // Back over the end of a month in which nothing was logged, and on otherwise.
    let mut sim = Sim::new(1);
    sim.advance(659 * DAY);
    let mut past = sim.clone();
    sim.advance(DAY);
    assert_eq!(sim.world().events.len(), past.world().events.len());
    let mut chronicler = Chronicler::default();
    for world in [sim.world(), past.world()] {
        chronicler.read(slice(world));
    }
    past.apply(Command::Fever { severity: 3 });
    past.apply(Command::Settlers { households: 10 });
    past.advance(2 * YEAR);
    chronicler.read(slice(past.world()));
    let told = chronicler.entries(slice(past.world()), None);
    assert_eq!(told, of_world(past.world()));

    // The same time with another order in it, though it may have left the same traces.
    for seed in 1..=10 {
        let [less, more] = [1, 2].map(|mm| {
            let mut sim = Sim::new(seed);
            sim.apply(Command::Rain { mm });
            sim.advance(1200 * DAY);
            sim
        });
        let mut chronicler = Chronicler::default();
        chronicler.read(slice(less.world()));
        chronicler.read(slice(more.world()));
        let told = chronicler.entries(slice(more.world()), None);
        assert_eq!(told, of_world(more.world()), "seed {seed}");
    }
}

/// Read again at every step, as the viewer does, it costs next to nothing.
#[test]
fn reading_on_is_cheap() {
    let mut realm = Realm::found(7, Tradition::Living, Roads::Open).ordered();
    realm.advance_on(4, 50 * YEAR);
    let mut chronicler = Chronicler::default();
    chronicler.read(realm.lands());
    let mut spent = std::time::Duration::ZERO;
    for _ in 0..240 {
        realm.advance(DAY / 24);
        let start = Instant::now();
        chronicler.read(realm.lands());
        spent += start.elapsed();
    }
    println!("240 steps read in {spent:?}");
    assert!(spent.as_millis() < 50, "{spent:?}");
}

#[test]
fn a_saved_world_tells_the_same_and_a_reader_notices_another() {
    let run = &runs()[10];
    let mut archive = RealmArchive::new(run.realm.clone());
    archive.put(TRUNK, run.realm.clone()).expect("kept");
    let loaded = RealmArchive::from_bytes(&archive.to_bytes())
        .and_then(|a| a.sim(TRUNK))
        .expect("loads");
    assert_eq!(of_realm(&loaded), of_realm(&run.realm));

    // The same reader given another world starts again.
    let other = &runs()[0].realm;
    let mut chronicler = run.chronicler.clone();
    chronicler.read(other.lands());
    assert_eq!(
        chronicler.entries(other.lands(), Some(other)),
        of_realm(other)
    );
}

#[test]
fn an_order_is_told_with_what_came_of_it() {
    let run = &runs()[10];
    let entries = of_realm(&run.realm);
    let orders: Vec<_> = entries
        .iter()
        .filter(|e| e.kind == EntryKind::Command)
        .collect();
    assert_eq!(orders.len(), 12);
    assert!(
        orders
            .iter()
            .any(|e| !e.going && e.text.contains("played a part in"))
    );
    let last = orders.last().expect("the last");
    assert!(last.going && last.until == run.realm.tick());
    assert!(last.text.contains("So far"), "{}", last.text);
}

#[test]
fn a_century_of_four_lands_is_read_quickly() {
    let mut realm = Realm::found(7, Tradition::Living, Roads::Open).ordered();
    realm.advance_on(4, 100 * YEAR);
    let start = Instant::now();
    let entries = of_realm(&realm);
    let took = start.elapsed();
    println!("{} entries of 100 years in {took:?}", entries.len());
    assert!(took.as_millis() < 150, "{took:?}");
}

/// For judging the prose: `-- --nocapture sample`.
#[test]
fn a_sample_of_the_prose() {
    let entries = of_realm(&runs()[6].realm);
    let every = entries.len() / 25;
    for entry in entries.iter().step_by(every).take(25) {
        let date = kepler_sim::clock::Date::at(entry.tick);
        println!(
            "[{}, year {}] {}\n    {}",
            entry.land, date.year, entry.title, entry.text
        );
    }
}

#[test]
fn a_land_by_itself_has_a_chronicle_too() {
    let mut sim = Sim::found(Homeland::Desert, 3).ordered();
    sim.advance(20 * YEAR);
    let entries = of_world(sim.world());
    assert!(entries.len() > 10);
    assert_eq!(entries[0].kind, EntryKind::Founding);
}

// ---- aims ------------------------------------------------------------------

#[test]
fn hunger_and_commands_break_the_quiet_aims() {
    let mut realm = Realm::found(4, Tradition::Living, Roads::Open).ordered();
    realm.advance_on(4, YEAR);
    let at = realm.tick();
    realm.apply(Homeland::Valley, Command::GiftGrain { tons: 1 });
    realm.advance_on(4, 49 * YEAR);
    let alone = Aim::LeftAlone.progress(&realm, 0);
    assert_eq!(alone.reached, None, "a command after one year");
    assert!(alone.part < 1.0);
    realm.advance_on(4, YEAR + DAY);
    let alone = Aim::LeftAlone.progress(&realm, 0);
    assert_eq!(alone.reached, Some(at + 50 * YEAR));
    // Chosen after the command, it counts from the choosing.
    let later = Aim::LeftAlone.progress(&realm, at + 1);
    assert_eq!(later.reached, Some(at + 1 + 50 * YEAR));

    // Hunger: reached only across ten years free of it.
    let deaths: Vec<Tick> = realm
        .lands()
        .iter()
        .flat_map(|w| w.events.iter())
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::Died {
                    reason: DeathReason::Starvation | DeathReason::Weakness,
                    ..
                }
            )
        })
        .map(|e| e.tick)
        .collect();
    let last = *deaths.iter().max().expect("somebody starved");
    let now = realm.tick();
    let after = Aim::NoHunger.progress(&realm, last);
    assert_eq!(
        after.reached,
        (now >= last + 10 * YEAR).then_some(last + 10 * YEAR)
    );
    let just_before = Aim::NoHunger.progress(&realm, last - 1);
    assert!(
        just_before.reached.is_none_or(|r| r >= last + 10 * YEAR),
        "a death after choosing starts the count again"
    );
    assert_eq!(Aim::NoHunger.progress(&realm, now).reached, None);
}

#[test]
fn every_aim_is_reached_in_some_world_and_not_at_once() {
    let mut reached = BTreeSet::new();
    for run in runs() {
        for aim in Aim::ALL {
            let done = aim.progress(&run.realm, 0);
            assert!((0.0..=1.0).contains(&done.part), "{aim:?}");
            assert!(!done.words.is_empty());
            if let Some(at) = done.reached {
                assert!(at <= run.realm.tick(), "{aim:?}");
                reached.insert(aim.name());
            }
            // Chosen now, nothing is reached yet.
            let fresh = aim.progress(&run.realm, run.realm.tick() + 1);
            assert_eq!(fresh.reached, None, "{aim:?}");
        }
    }
    println!("reached in 50 years: {reached:?}");
    // The village of a hundred years needs a longer run.
    let mut old = Realm::found(2, Tradition::Living, Roads::Open).ordered();
    old.advance_on(4, 99 * YEAR);
    assert_eq!(Aim::OldVillage.progress(&old, 0).reached, None);
    old.advance_on(4, YEAR);
    let done = Aim::OldVillage.progress(&old, 0);
    assert_eq!(done.reached, Some(100 * YEAR));
    assert_eq!(done.part, 1.0);
    reached.insert(Aim::OldVillage.name());
    for aim in Aim::ALL {
        let done = aim.progress(&old, 0);
        if done.reached.is_some() {
            reached.insert(aim.name());
        }
    }
    let never: Vec<_> = Aim::ALL
        .iter()
        .filter(|a| !reached.contains(a.name()))
        .collect();
    assert!(never.is_empty(), "never reached: {never:?}");
}

#[test]
fn a_crowd_is_counted_where_it_is() {
    let run = &runs()[0];
    let crowded = Aim::Crowded.progress(&run.realm, 0);
    let first = run
        .realm
        .lands()
        .iter()
        .flat_map(|w| w.months.iter())
        .filter(|m| m.residents >= 300)
        .map(|m| m.tick)
        .min();
    assert_eq!(crowded.reached, first);
    let roads_closed = Realm::found(1, Tradition::Living, Roads::Closed).ordered();
    assert_eq!(Aim::Wanderers.progress(&roads_closed, 0).reached, None);
    assert_eq!(Aim::NewWays.progress(&roads_closed, 0).part, 0.0);
    assert_eq!(Aim::Crowded.progress(&roads_closed, 0).reached, None);
}

#[test]
fn only_families_new_to_a_land_count_as_families_that_moved() {
    let (mut alone, mut home) = (0, 0);
    for run in runs() {
        let mut moved: Vec<Tick> = Vec::new();
        for world in run.realm.lands() {
            let settled = |e: &&Event| matches!(e.kind, EventKind::Settled { .. });
            for event in world.events.iter().filter(settled) {
                let lived_here = |p| {
                    let earlier = world.events.iter().take_while(|e| e.id < event.id);
                    earlier.filter(|e| e.people.contains(p)).count() > 0
                };
                if event.people.len() < 2 {
                    alone += 1;
                } else if event.people.iter().any(lived_here) {
                    home += 1;
                } else {
                    moved.push(event.tick);
                }
            }
        }
        moved.sort_unstable();
        let aim = Aim::Wanderers.progress(&run.realm, 0);
        assert_eq!(aim.reached, moved.get(9).copied(), "seed {}", run.seed);
        // Within an evening or two of play.
        let year = aim.reached.expect("reached in 50 years") / YEAR + 1;
        println!("seed {}: ten families by year {year}", run.seed);
        assert!(year <= 25, "seed {}: only in year {year}", run.seed);
        // Chosen late, only those who come from then on are counted.
        let since = moved[moved.len() - 5];
        let rest = moved.iter().filter(|t| **t >= since).count().min(10);
        let aim = Aim::Wanderers.progress(&run.realm, since);
        assert!(
            aim.words.starts_with(&format!("{rest} of 10")),
            "{}",
            aim.words
        );
    }
    assert!(alone > 0 && home > 0, "{alone} alone, {home} came home");
}

// ---- gods ------------------------------------------------------------------

/// Four lands with gods for a century, with one of the scripted players in all of
/// them, and the same seed without gods.
struct Faithful {
    seed: u64,
    realm: Realm,
    /// Read every month.
    chronicler: Chronicler,
    without: Vec<Entry>,
}

fn faithful() -> &'static [Faithful] {
    static RUNS: OnceLock<Vec<Faithful>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let players = [(1, Player::Kind), (2, Player::Cruel), (3, Player::Absent)];
        std::thread::scope(|s| {
            let handles = players.map(|(seed, player)| s.spawn(move || century(seed, player)));
            handles
                .into_iter()
                .map(|h| h.join().expect("a world panicked"))
                .collect()
        })
    })
}

fn century(seed: u64, player: Player) -> Faithful {
    let found = |gods| Realm::found_among(seed, Tradition::Living, Roads::Open, gods).ordered();
    let mut realm = found(WithGods::On);
    let mut chronicler = Chronicler::default();
    for day in 0..100 * 360 {
        for land in Homeland::ALL {
            if let Some(command) = player.acts(realm.land(land)) {
                realm.apply(land, command);
            }
        }
        realm.advance(DAY);
        if day % 30 == 29 {
            chronicler.read(realm.lands());
        }
    }
    let mut without = found(WithGods::Off);
    without.advance(realm.tick());
    Faithful {
        seed,
        realm,
        chronicler,
        without: of_realm(&without),
    }
}

#[test]
fn a_year_holds_little_of_faith_and_no_empty_words() {
    let of_faith = [
        EntryKind::Faith,
        EntryKind::Shrine,
        EntryKind::Feast,
        EntryKind::Answer,
        EntryKind::Mistake,
        EntryKind::Forgotten,
        EntryKind::Command,
    ];
    for run in faithful() {
        let mut years = BTreeMap::new();
        for entry in of_realm(&run.realm) {
            assert!(!entry.text.contains("being begun"), "{}", entry.text);
            assert!(!entry.text.contains("the player"), "{}", entry.text);
            if of_faith.contains(&entry.kind) {
                let n = years.entry((entry.land, entry.tick / YEAR)).or_insert(0);
                *n += 1;
                assert!(*n <= 4, "seed {}: {} {}", run.seed, entry.land, entry.title);
            }
        }
    }
}

/// The god whose doing an event is, by the log.
fn god_of(world: &World, event: EventId) -> Option<God> {
    God::ALL
        .into_iter()
        .find(|god| did(&world.events, event, *god))
}

#[test]
fn with_gods_every_entry_still_cites_what_happened() {
    for run in faithful() {
        let entries = of_realm(&run.realm);
        assert_eq!(
            entries,
            run.chronicler.entries(run.realm.lands(), Some(&run.realm))
        );
        let mut titles = BTreeSet::new();
        for entry in &entries {
            assert!(
                titles.insert((entry.land, entry.title.clone())),
                "{}",
                entry.title
            );
        }
        cites_what_happened(run.seed, &run.realm, entries);
    }
}

/// However many turns of a shrine one entry tells, none is lost, and the last word is
/// how the shrine is.
#[test]
fn what_is_told_of_a_shrine_is_all_and_ends_with_how_it_is() {
    let mut turns = 0;
    for run in faithful() {
        let entries = of_realm(&run.realm);
        for world in run.realm.lands() {
            let of_land = entries.iter().filter(|e| e.land == world.homeland);
            let told: Vec<_> = of_land.filter(|e| e.kind == EntryKind::Shrine).collect();
            for event in world.events.iter() {
                let falls = match event.kind {
                    EventKind::ShrineRuined { .. } => true,
                    EventKind::ShrineFinished { .. } => false,
                    _ => continue,
                };
                turns += 1;
                let telling: Vec<_> = told
                    .iter()
                    .filter(|e| e.events.contains(&event.id))
                    .collect();
                let what = format!("seed {} {}: {}", run.seed, world.homeland, event.id);
                assert_eq!(telling.len(), 1, "{what}");
                if telling[0].until == event.tick {
                    assert_eq!(telling[0].text.ends_with("fell."), falls, "{what}");
                }
            }
        }
    }
    assert!(turns > 0);
}

#[test]
fn what_a_god_did_is_never_told_as_natural_or_as_the_others() {
    let mut rivals = 0;
    for run in faithful() {
        for entry in of_realm(&run.realm) {
            let world = run.realm.land(entry.land);
            let what = format!("seed {}: {} {}", run.seed, entry.title, entry.text);
            let told = format!("{} {}", entry.title, entry.text).to_lowercase();
            for id in &entry.events {
                let event = world.events.get(*id).expect("cited");
                if matches!(event.kind, EventKind::RivalDeed(_)) {
                    rivals += 1;
                    assert!(told.contains("rival"), "{what}");
                }
            }
            let weather = matches!(entry.kind, EntryKind::Drought | EntryKind::Cold);
            let cause = match entry.kind {
                EntryKind::Fire => entry.causes.first().map(|c| c.event),
                _ if weather => entry.events.first().copied(),
                _ => None,
            };
            match cause.and_then(|c| god_of(world, c)) {
                Some(God::Rival) => assert!(told.contains("rival"), "{what}"),
                Some(God::You) => assert!(told.contains("you"), "{what}"),
                None => {}
            }
        }
    }
    assert!(rivals > 10, "{rivals}");
}

#[test]
fn the_wrong_god_is_thanked_or_blamed_truly_and_seldom() {
    let mut mistakes = 0;
    for run in faithful() {
        for land in Homeland::ALL {
            let world = run.realm.land(land);
            let of_land = of_realm(&run.realm);
            let told: Vec<&Entry> = of_land
                .iter()
                .filter(|e| e.land == land && e.kind == EntryKind::Mistake)
                .collect();
            // At most one in ten years.
            let mut years: Vec<Tick> = told.iter().map(|e| e.until).collect();
            years.sort_unstable();
            assert!(
                years.windows(2).all(|w| w[1] - w[0] >= 10 * YEAR),
                "{land}: {years:?}"
            );
            for entry in told {
                mistakes += 1;
                let actual = god_of(world, entry.events[0]).expect("a god's deed");
                let end = match actual {
                    God::You => ["it was you.", "it was you who sent it."],
                    God::Rival => ["it was the rival.", "it was the rival who sent it."],
                };
                assert!(
                    end.iter().any(|e| entry.text.ends_with(e)),
                    "{}",
                    entry.text
                );
                let thought = match actual {
                    God::You => God::Rival,
                    God::Rival => God::You,
                };
                let credited = world.events.iter().any(|e| {
                    matches!(e.kind, EventKind::Credited { what, god, right: false, .. }
                        if god == thought && god_of(world, what) == Some(actual))
                });
                assert!(credited, "{}", entry.text);
            }
        }
    }
    assert!(mistakes > 0);
}

#[test]
fn a_century_with_gods_is_not_much_longer_to_read() {
    let mut kinds = Vec::new();
    for run in faithful() {
        let with = of_realm(&run.realm);
        for land in Homeland::ALL {
            let count = |all: &[Entry]| all.iter().filter(|e| e.land == land).count();
            let (with, without) = (count(&with), count(&run.without));
            println!(
                "seed {} {land}: {with} entries with gods, {without} without",
                run.seed
            );
            assert!(
                100 * with <= 135 * without,
                "seed {} {land}: {with}/{without}",
                run.seed
            );
        }
        kinds.extend(with.iter().map(|e| e.kind));
    }
    for kind in [
        EntryKind::Faith,
        EntryKind::Shrine,
        EntryKind::Feast,
        EntryKind::Answer,
        EntryKind::Mistake,
    ] {
        assert!(kinds.contains(&kind), "{kind:?}");
    }
}

/// A number for a text that stays the same between builds (FNV-1a).
fn print_of(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Joining a return to the change it undoes loses none, and what an entry says last is
/// how it was from then on.
fn each_change_of_custom_is_told_once(realm: &Realm, entries: &[Entry]) {
    for world in realm.lands() {
        let customs = entries.iter().filter(|e| e.kind == EntryKind::Custom);
        let customs: Vec<_> = customs.filter(|e| e.land == world.homeland).collect();
        let mut held = BTreeMap::new();
        for event in world.events.iter() {
            let EventKind::CustomChanged { kind, to, .. } = event.kind else {
                continue;
            };
            held.insert(kind as usize, to);
            let cites = |e: &&&Entry| e.events.contains(&event.id);
            let telling: Vec<_> = customs.iter().filter(cites).collect();
            assert_eq!(telling.len(), 1, "{}: {}", world.homeland, event.id);
            let entry = telling[0];
            if entry.events.last() != Some(&event.id) {
                continue;
            }
            let first = world.events.get(entry.events[0]).expect("cited");
            let EventKind::CustomChanged { from, to: new, .. } = first.kind else {
                panic!("{}", entry.title);
            };
            let back = entry.text.ends_with("it went back to that.");
            let says = if back { from } else { new };
            assert_eq!(says, to, "{}: {}", world.homeland, entry.text);
        }
        for (kind, form) in held {
            assert_eq!(world.customs.held[kind].form, form);
        }
    }
}

/// Every kind of order, in a world without gods, told as it was before there were
/// any.
#[test]
fn a_world_without_gods_has_the_chronicle_it_had() {
    let mut realm = Realm::found(5, Tradition::Living, Roads::Open);
    for month in 0..60 * 12 {
        let land = Homeland::ALL[(month / 12 % 4) as usize];
        let at = kepler_sim::commands::Mark::Store;
        let command = match month % 97 {
            5 => Some(Command::Drought { years: 2 }),
            17 => Some(Command::GiftGrain { tons: 30 }),
            23 => Some(Command::Rain { mm: 90 }),
            31 => Some(Command::Cold { years: 2 }),
            43 => Some(Command::Fever { severity: 2 }),
            51 => Some(Command::Strike { at }),
            60 => Some(Command::OpenStores { months: 8 }),
            71 => Some(Command::GiftMoney { pounds: 300 }),
            80 => Some(Command::Settlers { households: 2 }),
            _ => None,
        };
        if let Some(command) = command {
            realm.apply(land, command);
        }
        realm.advance(MONTH);
    }
    let entries = of_realm(&realm);
    println!("{} entries", entries.len());
    let print = |entries: &[Entry]| {
        let old = format!("{entries:?}")
            .replace("the player's", "your")
            .replace("The player's", "Your")
            .replace("the player", "you")
            .replace("The player", "You");
        print_of(&old)
    };
    // What is told of anything but customs, by itself.
    let others = entries.iter().filter(|e| e.kind != EntryKind::Custom);
    let others: Vec<Entry> = others.cloned().collect();
    println!("{} of them not of customs", others.len());
    each_change_of_custom_is_told_once(&realm, &entries);
    assert_eq!(
        [print(&entries), print(&others)],
        [11_399_290_895_514_589_679, 15_886_904_427_614_123_168]
    );
}
