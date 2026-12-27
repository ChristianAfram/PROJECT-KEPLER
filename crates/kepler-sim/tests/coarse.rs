//! The coarse model of a settlement against its own laws and against the full one.

use std::sync::Mutex;

use kepler_sim::coarse::Counts;
use kepler_sim::coarse::log::Told;
use kepler_sim::coarse::look::Unwatched;
use kepler_sim::commands::Mark;
use kepler_sim::customs::Tradition;
use kepler_sim::gods::{BELIEVES, Feeling, God, Shrine, WithGods, price};
use kepler_sim::ids::{EventId, PersonId, SettlementId};
use kepler_sim::ledger::{Food, Money};
use kepler_sim::narrate::describe;
use kepler_sim::people::{Person, Status};
use kepler_sim::settlements::{Cited, Life, Order, Settlement, Settlements, SiteId};
use kepler_sim::ties::{Bonds, Feud, TieKind};
use kepler_sim::works::WorkKind;
use kepler_sim::world::MonthRow;
use kepler_sim::{Command, EventKind, Homeland, Sim, World, clock};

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

// ---- against a century of the full world -----------------------------------

/// Mean residents at the month ends, and births, of a century.
type Century = [f64; 2];

fn full_century(land: Homeland, seed: u64) -> Century {
    let mut sim = Sim::found(land, seed);
    sim.advance_years(100);
    let months = &sim.world().months;
    let sum = |of: fn(&MonthRow) -> i32| months.iter().map(|m| f64::from(of(m))).sum::<f64>();
    [
        sum(|m| m.residents) / months.len() as f64,
        sum(|m| m.births),
    ]
}

fn coarse_century(land: Homeland, seed: u64, luck: u64) -> Century {
    let mut counts = counted(land, seed).with_luck(luck);
    let mut residents = 0;
    for _ in 0..1200 {
        counts.step();
        residents += counts.heads();
    }
    [residents as f64 / 1200.0, counts.census.born as f64]
}

/// A quick look for what went badly wrong, over all lands together: so few centuries
/// tell nothing about a single land. Whether the model is true enough is not decided
/// here but by gates E2 and E2b, which `kepler-cli bench --compare` runs.
#[test]
fn a_few_centuries_have_about_as_many_people_as_the_full_world() {
    const SEEDS: u64 = 3;
    /// The coarse model is cheap enough to take its own chance out of this.
    const LUCKS: u64 = 8;
    const WITHIN_PERCENT: f64 = 10.0;
    let jobs = Homeland::ALL.map(|land| (1..=SEEDS).map(move |seed| (land, seed)));
    let waiting = Mutex::new(jobs.into_iter().flatten());
    let sums = Mutex::new([[0.0; 2]; 2]);
    let next = || waiting.lock().expect("no panic").next();
    std::thread::scope(|scope| {
        // The machine is shared.
        for _ in 0..2 {
            scope.spawn(|| {
                while let Some((land, seed)) = next() {
                    let full = full_century(land, seed);
                    let lucks = (0..LUCKS).map(|luck| coarse_century(land, seed, luck));
                    let lucks: Vec<Century> = lucks.collect();
                    let mut sums = sums.lock().expect("no panic");
                    for m in 0..2 {
                        sums[0][m] += full[m];
                        sums[1][m] += lucks.iter().map(|l| l[m]).sum::<f64>() / LUCKS as f64;
                    }
                }
            });
        }
    });
    let [full, coarse] = sums.into_inner().expect("no panic");
    for (m, measure) in ["residents", "births"].into_iter().enumerate() {
        let off = (coarse[m] / full[m] - 1.0) * 100.0;
        println!("{measure}: {off:+.1} %");
        assert!(off.abs() <= WITHIN_PERCENT, "{measure}: {off:+.1} %");
    }
}

// ---- people, counts and people again ---------------------------------------

/// Who somebody is, which nobody may lose by not being looked at.
fn identity(p: &Person) -> impl PartialEq + std::fmt::Debug + use<> {
    let parents = (p.mother, p.father);
    (p.id, p.name(), p.sex, p.born, parents, p.origin)
}

fn away(world: &World) -> i64 {
    let gone = |p: &&Person| matches!(p.status, Status::Away { .. });
    world.people.iter().filter(gone).count() as i64
}

/// What is there now is what was counted, to the last head, gram and penny.
fn same_sums(world: &World, counts: &Counts, at: &str) {
    assert_eq!(world.audit(), Vec::<String>::new(), "{at}");
    assert_eq!(world.tick, counts.tick, "{at}");
    assert_eq!(world.residents.len() as i64, counts.heads(), "{at}");
    let homes = || counts.homes.iter();
    let purses: i64 = homes().map(|h| h.purse).sum();
    let abroad: i64 = counts.away.iter().map(|g| g.purse).sum();
    let pantries: i64 = homes().map(|h| h.pantry).sum();
    let w = &counts.waters;
    let on_its_way = counts.belief().map_or(0, |b| i64::from(b.rain_mm) * 1000);
    let sums = [
        (world.food.balance(Food::Granary), counts.market.store_g),
        (world.food.in_stock(), counts.market.store_g + pantries),
        (world.money.balance(Money::Treasury), counts.market.treasury),
        (
            world.money.in_stock(),
            counts.market.treasury + purses + abroad,
        ),
        (
            world.water.in_stock(),
            w.soil_um + w.ground_um + w.river_um + w.snow_um + on_its_way,
        ),
    ];
    for (full, counted) in sums {
        assert_eq!(full, counted, "{at}");
    }
    // Home by home, and counted anew it is the same settlement.
    let again = Counts::of(world);
    assert_eq!(again.by_age(), counts.by_age(), "{at}");
    let mut owned = [&again, counts].map(|c| {
        let homes = c.homes.iter();
        let each = homes.map(|h| (h.souls.len(), h.pantry, h.purse, h.income, h.short));
        each.collect::<Vec<_>>()
    });
    owned.iter_mut().for_each(|o| o.sort_unstable());
    assert_eq!(owned[0], owned[1], "{at}");
}

/// As many believe in each god out of trust and out of fear as were counted, each for a
/// reason that is told, and it holds as much favour.
fn same_beliefs(world: &World, counts: &Counts, at: &str) {
    let (Some(gods), Some(belief)) = (&world.gods, counts.belief()) else {
        assert!(world.gods.is_none() && counts.belief().is_none());
        return;
    };
    let heads = world.residents.len() as f64;
    assert!(gods.faith.keys().eq(world.residents.iter()), "{at}");
    let again = Counts::of(world);
    let again = again.belief().expect("gods");
    for god in God::ALL {
        for feeling in Feeling::ALL {
            let held = gods.faith.values().map(|b| b[god as usize].of(feeling));
            let believing = held.filter(|h| *h >= BELIEVES).count() as f64;
            for counted in [belief, again] {
                let share = counted.of(god).mood(feeling).at_least(BELIEVES);
                assert_eq!(
                    (share * heads).round(),
                    believing,
                    "{at}, {god}, {feeling:?}"
                );
            }
        }
        let held = gods.of(god).held();
        assert_eq!(held, i64::from(belief.of(god).hand), "{at}, {god}");
        assert_eq!(gods.of(god).lost.is_some(), belief.of(god).is_lost());
    }
    for faith in gods.faith.values().flatten() {
        for why in faith.reasons() {
            assert_eq!(why.land, world.homeland);
            let told = world.events.get(why.event).expect("a reason is told");
            assert!(told.tick <= world.tick);
            assert!(!describe(world, told).is_empty());
        }
    }
    let shrines = |all: &[Shrine]| -> Vec<_> {
        let each = all
            .iter()
            .map(|s| (s.god, s.built_of, s.stage, s.condition, s.done));
        each.collect()
    };
    assert_eq!(shrines(&gods.shrines), shrines(belief.shrines()), "{at}");
    for shrine in &gods.shrines {
        for event in [shrine.begun_by, shrine.event] {
            let told = world.events.get(event).expect("it is told").kind.clone();
            assert!(format!("{told:?}").starts_with("Shrine"), "{at}: {told:?}");
        }
    }
}

/// Gate E3: a hundred times full, a month, coarse, a year, full again.
#[test]
fn e3_people_become_counts_and_people_again() {
    come_and_go(WithGods::Off, 25);
}

/// And in a world with gods, who do something every time while nobody looks.
#[test]
fn e3_what_people_believe_is_counted_and_believed_again() {
    come_and_go(WithGods::On, DEEDS.len());
}

const DEEDS: [Command; 12] = [
    Command::GiftGrain { tons: 2 },
    Command::Strike { at: Mark::Home(3) },
    Command::Rain { mm: 30 },
    Command::Fever { severity: 1 },
    Command::GiftMoney { pounds: 90 },
    Command::Cold { years: 1 },
    Command::OpenStores { months: 4 },
    Command::Strike { at: Mark::Store },
    Command::Heal {
        person: PersonId(4),
    },
    Command::Settlers { households: 1 },
    Command::Drought { years: 1 },
    Command::Inspire {
        person: PersonId(5),
        work: WorkKind::Barn,
    },
];

fn come_and_go(gods: WithGods, rounds: usize) {
    let mut used = 0;
    let (mut first_seen, mut no_parents, mut died_unseen) = (0, 0, 0);
    for land in Homeland::ALL {
        let mut sim = Sim::found_among(land, 11, Tradition::Living, gods);
        for round in 0..rounds {
            let at = format!("{land}, round {round}");
            sim.advance(clock::MONTH);
            let before = sim.world().clone();
            let mut far = Unwatched::leave(sim);
            assert_eq!(far.counts.heads(), before.residents.len() as i64);
            for month in 0..12 {
                let deed = DEEDS[(round + month / 6) % DEEDS.len()];
                far.counts.step();
                // Some of it at the very end, so that it is still going on.
                if month % 6 == 0 || month == 11 {
                    used += i64::from(far.counts.act(God::You, deed, &[]));
                }
            }
            used += i64::from(far.counts.act(God::You, DEEDS[round % DEEDS.len()], &[]));
            let counts = far.counts.clone();
            assert_eq!(counts.audit(), Vec::<String>::new());
            sim = far.look();
            let world = sim.world();
            same_sums(world, &counts, &at);
            same_beliefs(world, &counts, &at);

            let census = &counts.census;
            let births = world.census.births() - before.census.births();
            assert_eq!(births, census.born, "{at}");
            if census.away_lost == 0 {
                let gone = census.left - census.returned - census.away_died;
                assert_eq!(away(world), away(&before) + gone, "{at}");
                let deaths = world.census.deaths() - before.census.deaths();
                assert_eq!(deaths, census.died + census.away_died, "{at}");
            }

            // Whoever had been seen is still who they were, and their past only grew.
            assert!(
                world
                    .events
                    .iter()
                    .zip(before.events.iter())
                    .all(|(a, b)| a == b)
            );
            for old in &before.people {
                let new = world.person(old.id);
                assert_eq!(identity(old), identity(new), "{at}");
                let (then, now) = (before.events.history(old.id), world.events.history(old.id));
                assert!(now.starts_with(then), "{at}");
                if old.is_alive() && new.is_dead() {
                    let last = now.last().and_then(|e| world.events.get(*e));
                    let last = last.expect("a death is told");
                    assert!(matches!(last.kind, EventKind::Died { .. }) && last.approximate);
                    died_unseen += 1;
                }
            }
            // The others have a name and a beginning, and only parents who are known.
            let looked = world.events.iter().rev();
            let mut looked = looked.filter(|e| describe(world, e).contains("not recorded"));
            assert_eq!(looked.next().map(|e| e.tick), Some(world.tick), "{at}");
            for new in &world.people[before.people.len()..] {
                first_seen += 1;
                assert!(!new.given.is_empty() && !new.surname.is_empty());
                let began = world.events.get(new.origin).expect("a beginning");
                assert!(began.approximate && began.tick > before.tick, "{began:?}");
                assert!(!describe(world, began).is_empty());
                for parent in new.mother.iter().chain(&new.father) {
                    assert!(world.person(*parent).born < new.born, "{at}");
                }
                no_parents += usize::from(new.mother.is_none());
            }
            // No event explains itself by what never happened.
            let told = world.events.iter().skip(before.events.len());
            for event in told {
                assert!(event.approximate, "{event:?}");
                let causes = event.causes.iter().filter_map(|c| world.events.get(*c));
                assert!(causes.clone().all(|c| c.tick <= event.tick), "{event:?}");
                assert!(event.kind.may_be_root() || causes.count() > 0, "{event:?}");
            }
        }
        // And life goes on in full.
        sim.advance(clock::YEAR);
        assert_eq!(sim.world().audit(), Vec::<String>::new());
    }
    println!(
        "{first_seen} people were first seen when somebody looked again, {no_parents} of them \
         without a mother on record; {died_unseen} who had been seen died unseen"
    );
    match gods {
        WithGods::Off => {
            assert_eq!(used, 0);
            assert!(first_seen > 200 && died_unseen > 200);
        }
        WithGods::On => assert!(used > 24 && first_seen > 100 && died_unseen > 100, "{used}"),
    }
}

/// Long after: hardly anybody is left whom the founders' register names.
#[test]
fn a_settlement_nobody_ever_saw_opens_after_two_centuries() {
    for land in Homeland::ALL {
        let mut far = Unwatched::founded(land, 12);
        far.counts.step_years(200);
        (0..5).for_each(|_| far.counts.step());
        let counts = far.counts.clone();
        let mut sim = far.look();
        let world = sim.world();
        same_sums(world, &counts, &format!("{land}"));
        let named: i64 = world.people.iter().filter(|p| p.is_dead()).count() as i64;
        assert!(named > 100, "the founders are buried: {named}");
        assert!(world.events.iter().all(|e| !describe(world, e).is_empty()));
        sim.advance(clock::YEAR);
        assert_eq!(sim.world().audit(), Vec::<String>::new());
    }
}

/// Names hang on the number, not on when somebody asks.
#[test]
fn a_name_does_not_depend_on_when_somebody_looks() {
    let mut far = Unwatched::founded(Homeland::Woods, 13);
    far.counts.step_years(20);
    let early = far.clone().look();
    far.counts.step();
    let late = far.look();
    let founders = Sim::found(Homeland::Woods, 13).world().people.len();
    let names = |sim: &Sim| -> Vec<_> {
        let new = sim.world().people[founders..].iter();
        new.map(|p| (p.born, p.sex, p.name())).collect()
    };
    let (early, late) = (names(&early), names(&late));
    let known = early.iter().filter(|p| late.contains(p)).count();
    // One or the other died or left in that month.
    assert!(
        known + 5 > early.len() && known > 50,
        "{known} of {}",
        early.len()
    );
}

/// Weather that somebody ordered goes on when nobody looks, and ends when it should.
#[test]
fn ordered_weather_outlasts_the_look() {
    let mut watched = Sim::found(Homeland::Valley, 14);
    watched.apply(Command::Drought { years: 2 });
    watched.advance(clock::YEAR);
    let mut far = Unwatched::leave(watched.clone());
    for month in 0..36 {
        watched.advance(clock::MONTH);
        far.counts.step();
        // It ends in the last hour of a day, which the counts leave to the next one.
        if watched.world().tick != 2 * clock::YEAR {
            let regime = watched.world().weather.regime;
            assert_eq!(regime, far.counts.sky.regime, "month {month}");
        }
    }
    let mut back = far.look();
    back.advance(5 * clock::YEAR);
    watched.advance(5 * clock::YEAR);
    let regime = |sim: &Sim| sim.world().weather.regime;
    assert_eq!(regime(&back), regime(&watched));
}

// ---- looking is a command --------------------------------------------------

/// The lands take turns.
fn founded(seed: u64, how_many: u32) -> Settlements {
    let lands = Homeland::ALL.iter().cycle();
    let sites = (0..how_many).map(|n| SiteId(100 + n)).zip(lands.copied());
    Settlements::found(seed, &sites.collect::<Vec<_>>())
}

/// Eight settlements for six years, with somebody who looks here and there.
fn looked_at(threads: usize) -> Settlements {
    let [first, third, last] = [0, 2, 7].map(SettlementId);
    let script = [
        (5, Order::Look(third)),
        (5, Order::Look(last)),
        (9, Order::Give(third, Command::Drought { years: 1 })),
        (14, Order::LookAway(third)),
        (20, Order::Look(first)),
        (31, Order::Look(third)),
        (31, Order::Give(third, Command::GiftGrain { tons: 20 })),
        (40, Order::LookAway(first)),
        (52, Order::LookAway(last)),
        (60, Order::Look(last)),
    ];
    let mut settlements = founded(21, 8);
    let mut month = 0;
    for (at, order) in script {
        if at > month {
            settlements.advance_months(at - month, threads);
        }
        month = at;
        assert!(settlements.apply(order), "{order:?}");
    }
    settlements.advance_months(72 - month, threads);
    settlements
}

/// Gate E4: the same seed and commands, with looking among them, give the same hash
/// twice, and with any number of threads.
#[test]
fn e4_looking_is_a_command_and_the_same_for_every_run_and_thread() {
    let seen = looked_at(1);
    assert_eq!(seen.hash(), looked_at(1).hash(), "twice");
    for threads in [2, 3, 4, 11] {
        assert_eq!(seen.hash(), looked_at(threads).hash(), "{threads} threads");
    }
    assert_eq!(seen.tick(), 6 * clock::YEAR);
    let full = |s: &&Settlement| matches!(s.life, Life::Full(_));
    assert_eq!(seen.all().iter().filter(full).count(), 2);
    for settlement in seen.all() {
        assert_eq!(settlement.life.audit(), Vec::<String>::new());
    }

    // The log of commands alone makes the same world.
    assert_eq!(seen.orders().len(), 10);
    let again = founded(21, 8).replay(seen.orders(), seen.tick(), 4);
    assert_eq!(seen.hash(), again.hash(), "replayed");

    // Whoever is not looked at lives as if nobody had looked anywhere.
    let mut unseen = founded(21, 8);
    unseen.advance_months(72, 2);
    let same = |n: &usize| seen.all()[*n].hash() == unseen.all()[*n].hash();
    let same: Vec<usize> = (0..8).filter(same).collect();
    assert_eq!(same, [1, 3, 4, 5, 6]);
}

#[test]
fn a_settlement_keeps_its_id_its_place_and_its_founding() {
    for (n, settlement) in looked_at(2).all().iter().enumerate() {
        assert_eq!(settlement.id, SettlementId(n as u32));
        assert_eq!(settlement.site, SiteId(100 + n as u32));
        assert_eq!(settlement.mother, None);
        match &settlement.life {
            Life::Full(sim) => {
                let event = sim.world().events.get(settlement.founding);
                assert!(matches!(event, Some(e) if e.kind == EventKind::Founding));
            }
            Life::Coarse(far) => {
                let entry = far.counts.log.get(settlement.founding);
                assert!(matches!(entry, Some(e) if e.told == Told::Land));
            }
        }
    }
    // Neither the place nor the luck of one is that of another.
    let twins = founded(21, 8);
    let hashes = |n: usize| (twins.all()[n].hash(), twins.all()[n].life.hash());
    assert_ne!(hashes(0).1, hashes(4).1);
    let elsewhere = Settlements::found(21, &[(SiteId(7), Homeland::Valley)]);
    let [there] = elsewhere.all() else {
        panic!("one was founded");
    };
    assert_eq!(there.life.hash(), hashes(0).1);
    assert_ne!(there.hash(), hashes(0).0);
}

#[test]
fn an_order_without_effect_is_not_logged() {
    let mut settlements = founded(22, 1);
    let id = SettlementId(0);
    assert!(!settlements.apply(Order::Give(id, Command::Rain { mm: 20 })));
    assert!(!settlements.apply(Order::LookAway(id)));
    assert!(!settlements.apply(Order::Look(SettlementId(1))));
    assert!(settlements.apply(Order::Look(id)));
    assert!(!settlements.apply(Order::Look(id)));
    assert_eq!(settlements.orders().len(), 1);
    // To look for a moment changes nothing: it is the world that was founded.
    assert!(settlements.apply(Order::LookAway(id)));
    assert!(settlements.apply(Order::Look(id)));
    let Some(Life::Full(sim)) = settlements.get(id).map(|s| &s.life) else {
        panic!("somebody looks");
    };
    assert_eq!(sim.hash(), Sim::found(Homeland::Valley, 22).hash());
}

/// What an event says, whoever tells it. Of a counted one only the day is the same
/// for certain, for a full world tells it in its own words.
fn day_of(settlements: &Settlements, cited: Cited) -> i64 {
    let tale = settlements.told(cited).expect("cited for good");
    tale.tick().div_euclid(clock::DAY)
}

/// A number given to an event leads to it through any looking and looking away.
#[test]
fn what_is_cited_from_elsewhere_is_found_however_often_somebody_looks() {
    let mut all = founded(23, 2);
    let id = SettlementId(1);
    all.advance_months(12 * 12, 2);
    let counted = |all: &Settlements| match &all.get(id).expect("founded").life {
        Life::Coarse(far) => far.counts.log.entries().len() as u32,
        Life::Full(_) => panic!("nobody looks"),
    };
    let entries = counted(&all);
    let mut known: Vec<(Cited, i64)> = Vec::new();
    for n in 0..entries {
        let Some(cited) = all.cite(id, EventId(n)) else {
            assert_eq!(n, 1, "only the beginning of the counting explains nothing");
            continue;
        };
        assert_eq!(all.cite(id, EventId(n)), Some(cited), "it keeps its number");
        known.push((cited, day_of(&all, cited)));
    }
    assert_eq!(all.cite(id, EventId(entries)), None);
    assert_eq!(all.cite(SettlementId(2), EventId(0)), None);
    for round in 0..3 {
        assert!(all.apply(Order::Look(id)));
        all.advance_months(3, 2);
        let Life::Full(sim) = &all.get(id).expect("founded").life else {
            panic!("somebody looks");
        };
        let newest = EventId(sim.world().events.len() as u32 - 1);
        let cited = all.cite(id, newest).expect("it happened");
        known.push((cited, day_of(&all, cited)));
        for back in [false, true] {
            if back {
                assert!(all.apply(Order::LookAway(id)));
                all.advance_months(17, 2);
            }
            for (cited, day) in &known {
                assert_eq!(day_of(&all, *cited), *day, "{cited}, {round}");
                let why = all.why(*cited);
                assert_eq!(why.first().map(|s| s.depth), Some(0));
                assert!(why.iter().all(|s| s.home == id));
            }
        }
    }
    let (first, _) = known[0];
    assert_eq!(first.to_string().parse(), Ok(first));
}

// ---- the gods know all of them ---------------------------------------------

fn founded_with_gods(seed: u64, how_many: u32) -> Settlements {
    let lands = Homeland::ALL.iter().cycle();
    let sites = (0..how_many).map(SiteId).zip(lands.copied());
    Settlements::found_among(seed, &sites.collect::<Vec<_>>(), WithGods::On)
}

/// Six villages for eight years. The player looks here and there, and uses powers where
/// nobody looks as well.
fn meddled_with(threads: usize) -> Settlements {
    let grain = Command::GiftGrain { tons: 30 };
    let at = Mark::Home(2);
    let script = [
        (4, Order::Give(SettlementId(1), grain)),
        (9, Order::Look(SettlementId(2))),
        (
            9,
            Order::Give(SettlementId(2), Command::GiftMoney { pounds: 200 }),
        ),
        (13, Order::Give(SettlementId(3), Command::Strike { at })),
        (13, Order::Look(SettlementId(3))),
        (22, Order::LookAway(SettlementId(3))),
        (22, Order::Give(SettlementId(3), Command::Rain { mm: 30 })),
        (22, Order::Look(SettlementId(3))),
        (30, Order::LookAway(SettlementId(2))),
        (
            41,
            Order::Give(SettlementId(0), Command::Drought { years: 1 }),
        ),
        (47, Order::Look(SettlementId(0))),
    ];
    let mut all = founded_with_gods(31, 6);
    for (month, order) in script {
        let passed = all.tick() / clock::MONTH;
        for _ in passed..month {
            all.advance_months(1, threads);
            assert_eq!(all.audit(), Vec::<String>::new(), "before month {month}");
        }
        assert!(all.apply(order), "{order:?}");
        assert_eq!(all.audit(), Vec::<String>::new(), "after {order:?}");
    }
    all.advance_months(49, threads);
    assert_eq!(all.audit(), Vec::<String>::new());
    all
}

/// Gates E4 and B1: what a god holds is what people gave it anywhere, less what it paid,
/// to the last one, whoever looks at whom.
#[test]
fn e4_a_god_has_one_ledger_over_all_villages() {
    let seen = meddled_with(1);
    assert_eq!(seen.hash(), meddled_with(3).hash(), "threads");
    let again = founded_with_gods(31, 6).replay(seen.orders(), seen.tick(), 2);
    assert_eq!(seen.hash(), again.hash(), "replayed");
    let hands = |god| seen.all().iter().filter_map(move |s| s.hand(god));
    for god in God::ALL {
        let first = hands(god).next();
        assert!(hands(god).all(|h| Some(h) == first), "shared out evenly");
    }
}

#[test]
fn all_favour_can_be_spent_in_one_village_and_no_more_than_that() {
    let mut all = founded_with_gods(32, 5);
    let own = |all: &Settlements| all.all()[3].hand(God::You).expect("not lost");
    let dear = Command::GiftGrain { tons: 100 };
    let (before, costs) = (all.favour(God::You), price(&dear));
    assert!(own(&all) < costs && costs <= before);
    assert!(all.apply(Order::Give(SettlementId(3), dear)));
    let thanks = all.favour(God::You) - (before - costs);
    assert!((0..costs).contains(&thanks), "{thanks} for {costs}");
    assert_eq!(all.audit(), Vec::<String>::new());
    // Now and then it is all gone.
    let mut deeds = 1;
    while all.apply(Order::Give(SettlementId(2), dear)) {
        deeds += 1;
    }
    assert!(all.favour(God::You) < costs && deeds < 10);
    assert_eq!(
        all.orders().len(),
        deeds,
        "what nobody could pay is not logged"
    );
    assert_eq!(all.audit(), Vec::<String>::new());
}

/// The player does nothing. As long as one village believes, no other forgets.
#[test]
fn a_god_is_forgotten_everywhere_at_once() {
    let mut all = founded_with_gods(33, 4);
    assert!(all.apply(Order::Look(SettlementId(1))));
    let lost = |all: &Settlements| {
        let lost = all.all().iter().filter(|s| s.hand(God::You).is_none());
        lost.count()
    };
    while lost(&all) == 0 {
        assert!(all.tick() < 60 * clock::YEAR, "somebody always believes");
        all.advance_months(1, 2);
    }
    assert_eq!(lost(&all), 4);
    assert!(all.tick() > 2 * clock::YEAR);
    assert!(!all.apply(Order::Give(SettlementId(0), Command::Rain { mm: 1 })));
    let told = all.all().iter().filter(|s| match &s.life {
        Life::Full(sim) => {
            let is_it =
                |e: &kepler_sim::Event| matches!(e.kind, EventKind::GodForgotten { god: God::You });
            sim.world().events.iter().any(is_it)
        }
        Life::Coarse(far) => {
            let told = far.counts.log.entries().iter().map(|e| e.told);
            told.into_iter()
                .any(|t| t == Told::Forgotten { god: God::You })
        }
    });
    assert_eq!(told.count(), 4);
    assert_eq!(all.audit(), Vec::<String>::new());
}

/// Ties rest while nobody looks. Afterwards they have faded as they would have,
/// feuds are still carried with the reason they had, and whoever worked side by side
/// in the meantime knows each other for something both lived through.
#[test]
fn e3_ties_and_feuds_outlast_the_time_in_which_nobody_looks() {
    let (mut carried, mut ended, mut new_friends) = (0, 0, 0);
    let (mut loves, mut grudges) = (0, 0);
    for land in Homeland::ALL {
        let mut sim = Sim::found(land, 5).with_ties(Bonds::On);
        sim.advance_years(15);
        for years in [2, 25, 90] {
            let before = sim.world().clone();
            let mut far = Unwatched::leave(sim);
            far.counts.step_years(years);
            sim = far.look();
            let world = sim.world();
            let at = format!("{land}, {years} years");
            let old = before.ties.as_ref().expect("bound");
            let ties = world.ties.as_ref().expect("still bound");
            let tick = |e: EventId| world.events.get(e).expect("a reason resolves").tick;
            for person in before.people.iter().map(|p| p.id) {
                assert_eq!(old.nature(person), ties.nature(person), "{at}");
            }

            // No feud is lost, and none came of nothing.
            assert!(old.feuds.len() <= ties.feuds.len(), "{at}");
            for new in &ties.feuds[old.feuds.len()..] {
                let began = world.events.get(new.began).expect("told");
                let grudge = began.causes.iter().filter_map(|c| world.events.get(*c));
                let mut grudge = grudge.filter(|e| e.kind == EventKind::FellOut);
                assert!(began.approximate && grudge.next().is_some(), "{at}");
            }
            for (then, now) in old.feuds.iter().zip(&ties.feuds) {
                let what = |f: &Feud| (f.first, f.since, f.began);
                assert_eq!(what(then), what(now), "{at}");
                let began = world.events.get(now.began).expect("told");
                assert!(matches!(began.kind, EventKind::FeudBegan { .. }), "{at}");
                if now.is_open() {
                    assert!(now.heads.iter().all(|h| world.person(*h).is_resident()));
                    let [one, other] = now.heads.map(|h| world.person(h).household);
                    assert_ne!(one, other, "{at}");
                    assert!(world.events.get(now.latest).is_some());
                    carried += 1;
                } else if then.is_open() {
                    let end = now.ended.and_then(|e| world.events.get(e));
                    let end = end.expect("told");
                    assert!(end.approximate && end.causes.contains(&now.latest), "{at}");
                    ended += 1;
                }
            }

            assert!(!ties.all().is_empty(), "{at}");
            for tie in ties.all() {
                let people = [tie.from, tie.to].map(|p| world.person(p));
                assert!(people.iter().all(|p| !p.is_dead()), "{at}: {tie:?}");
                assert!(tick(tie.why).max(tick(tie.met)) <= world.tick);
                // They did not meet before both were here.
                let known = old.get(tie.from, tie.to).is_some();
                let here = people.iter().map(|p| tick(p.origin)).max();
                assert!(known || Some(tick(tie.met)) >= here, "{at}: {tie:?}");
                if tie.kind == TieKind::Friend && !known {
                    let why = world.events.get(tie.why).expect("told");
                    assert!(why.approximate && why.kind == EventKind::Befriended);
                    assert!(!describe(world, why).is_empty());
                    new_friends += 1;
                }
                let told = world.events.get(tie.why).expect("told");
                match (tie.kind, &told.kind) {
                    (TieKind::Love, EventKind::FellInLove { .. }) if told.approximate => {
                        let ages = people.map(|p| p.age(told.tick));
                        assert!(ages.iter().all(|a| (18..=45).contains(a)), "{at}: {ages:?}");
                        loves += 1;
                    }
                    (TieKind::Grudge, EventKind::FellOut) if told.approximate => {
                        // Over something that both were here for.
                        let over = tick(told.causes[0]);
                        assert!(known || here.is_some_and(|h| h <= over), "{at}: {tie:?}");
                        assert!(!describe(world, told).is_empty());
                        grudges += 1;
                    }
                    _ => {}
                }
            }
            sim.advance(clock::YEAR);
            assert_eq!(sim.world().audit(), Vec::<String>::new());
        }
    }
    println!("feuds carried on {carried}, ended unseen {ended}; {new_friends} new friendships");
    println!("{loves} loves and {grudges} grudges from the time between");
    assert!(carried > 0 && ended > 0 && new_friends > 20);
    assert!(loves > 20 && grudges > 5);

    // Also where nobody ever looked, and only where people have ties at all.
    let founded = || Unwatched::founded(Homeland::Woods, 5);
    let mut far = founded().with_ties(Bonds::On);
    assert_ne!(far.hash(), founded().hash());
    far.counts.step_years(30);
    assert!(
        far.look()
            .world()
            .ties
            .as_ref()
            .is_some_and(|t| t.all().len() > 100)
    );
    assert!(founded().look().world().ties.is_none());
}
