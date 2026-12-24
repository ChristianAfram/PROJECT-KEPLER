//! Gate P6: the chronicle is true, and aims are measured from the state alone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::time::Instant;

use kepler_sim::chronicle::{Aim, Chronicler, Entry, EntryKind, of_realm, of_world};
use kepler_sim::clock::{DAY, MONTH, Tick, YEAR};
use kepler_sim::events::{DeathReason, LeaveReason};
use kepler_sim::save::{RealmArchive, TRUNK};
use kepler_sim::{
    Command, Event, EventId, EventKind, Homeland, Realm, Roads, Sim, Tradition, World,
};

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
    let mut realm = Realm::found(seed, Tradition::Living, Roads::Open);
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
            let handles: Vec<_> = (1..=12).map(|seed| s.spawn(move || run(seed))).collect();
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
        let now = run.realm.tick();
        assert!(entries.windows(2).all(|w| w[0].tick <= w[1].tick));
        for entry in entries {
            let what = format!("seed {}: {} {}", run.seed, entry.land, entry.title);
            assert!(entry.tick <= entry.until && entry.until <= now, "{what}");
            assert!(!entry.events.is_empty(), "{what}");
            assert!(!entry.title.is_empty() && !entry.text.is_empty(), "{what}");
            let world = run.realm.land(entry.land);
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
                assert!(run.realm.event(*cause).is_some(), "{what}: {cause}");
            }
            for person in &entry.people {
                assert!(named.contains(person), "{what}: {person} is not cited");
                let name = world.person(*person).name();
                assert!(entry.text.contains(&name), "{what}: {name} is not named");
            }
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
    let mut late = 0;
    for (run, entries) in chronicles() {
        for world in run.realm.lands() {
            let hungers: Vec<_> = entries
                .iter()
                .filter(|e| e.kind == EntryKind::Hunger && e.land == world.homeland)
                .collect();
            for death in world.events.iter().filter(|e| of_hunger(&e.kind)) {
                let told = |e: &&&Entry| (e.tick..=e.until).contains(&death.tick);
                assert!(
                    hungers.iter().any(|e| told(&e)),
                    "seed {} {}: {} is in no story",
                    run.seed,
                    world.homeland,
                    death.id
                );
            }
            late += hungers
                .iter()
                .filter(|e| e.text.contains("food came too late"))
                .count();
        }
    }
    assert!(late > 0, "nobody died after all had been fed");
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
        "with the player's gift of grain." => {
            matches!(credited.kind, EventKind::Command(Command::GiftGrain { .. }))
        }
        "with the player's gift of silver." => {
            matches!(credited.kind, EventKind::Command(Command::GiftMoney { .. }))
        }
        "thanks to the stores the player opened." => {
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
    let mut sim = Sim::found(land, seed);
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
    let (sim, entries) = relieved(Homeland::Valley, 1, 480 * DAY, stores);
    let long = entries.iter().max_by_key(|e| e.until - e.tick);
    let long = long.expect("a hunger of years");
    assert!(ending_is_true(sim.world(), long), "{}", long.text);
    assert!(
        long.text.ends_with("the new harvest came in."),
        "{}",
        long.text
    );

    let orders = [
        (
            Command::OpenStores { months: 24 },
            "stores the player opened",
        ),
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
    let mut realm = Realm::found(7, Tradition::Living, Roads::Open);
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
    let mut sim = Sim::found(Homeland::Desert, 3);
    sim.advance(20 * YEAR);
    let entries = of_world(sim.world());
    assert!(entries.len() > 10);
    assert_eq!(entries[0].kind, EntryKind::Founding);
}

// ---- aims ------------------------------------------------------------------

#[test]
fn hunger_and_commands_break_the_quiet_aims() {
    let mut realm = Realm::found(4, Tradition::Living, Roads::Open);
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
    let mut old = Realm::found(2, Tradition::Living, Roads::Open);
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
    let roads_closed = Realm::found(1, Tradition::Living, Roads::Closed);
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
