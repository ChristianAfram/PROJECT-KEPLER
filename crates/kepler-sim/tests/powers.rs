//! Gate P3: what the player can do besides drought, cold, rain and grain. Each
//! power does what it says, through the systems there are, and `why` finds it.
//! That worlds without them are as they were is `valley_unchanged.rs`; ledgers,
//! causes and lands together are in `gates.rs` and `realm.rs`.

use std::collections::BTreeMap;

use kepler_sim::clock::{DAY, HOUR, MONTH, Tick, YEAR};
use kepler_sim::commands::{HeldWeather, PENCE_PER_POUND};
use kepler_sim::events::{ArriveReason, DeathReason, FoodSource};
use kepler_sim::ledger::{Food, Money};
use kepler_sim::people::Activity;
use kepler_sim::save::{Archive, RealmArchive, TRUNK};
use kepler_sim::world::Regime;
use kepler_sim::{
    Command, Event, EventId, EventKind, Homeland, PersonId, Realm, Roads, Sim, Tradition, World,
};

const SEEDS: std::ops::RangeInclusive<u64> = 1..=10;

/// One result for each seed, lived through at the same time.
fn for_seeds<T: Send>(live: impl Fn(u64) -> T + Sync) -> Vec<T> {
    std::thread::scope(|s| {
        let live = &live;
        let runs: Vec<_> = SEEDS.map(|seed| s.spawn(move || live(seed))).collect();
        let runs = runs.into_iter().map(|r| r.join());
        runs.map(|r| r.expect("a run panicked (see above)"))
            .collect()
    })
}

fn sound(w: &World) {
    let errors = (w.food.error(), w.water.error(), w.money.error());
    assert_eq!(errors, (0, 0, 0), "seed {}: ledgers", w.seed);
    assert_eq!(w.audit(), Vec::<String>::new(), "seed {}", w.seed);
}

fn deaths_of(w: &World, wanted: &[DeathReason]) -> usize {
    let died = w
        .events
        .iter()
        .filter(|e| matches!(&e.kind, EventKind::Died { reason, .. } if wanted.contains(reason)));
    died.count()
}

fn citing(w: &World, cause: EventId) -> impl Iterator<Item = &Event> {
    w.events.iter().filter(move |e| e.causes.contains(&cause))
}

// ---- open stores -----------------------------------------------------------

/// A drought of three years from year 5 on, whose hungry time is year 6.
fn in_a_hungry_year(seed: u64) -> Sim {
    let mut sim = Sim::new(seed);
    sim.advance_years(4);
    sim.apply(Command::Drought { years: 3 });
    sim.advance_years(1);
    sim
}

#[test]
fn open_stores_save_the_poor_and_every_gram_is_accounted_for() {
    let hunger = [DeathReason::Starvation, DeathReason::Weakness];
    let runs = for_seeds(|seed| {
        let mut shut = in_a_hungry_year(seed);
        let mut open = shut.clone();
        let command = open.apply(Command::OpenStores { months: 24 });
        let (mut fed, mut given) = (0, 0);
        for _ in 0..3 * YEAR / DAY {
            open.advance(DAY);
            assert_eq!(open.world().food.error(), 0, "seed {seed}");
            let stores = open.world().powers.open_stores.iter();
            given = given.max(stores.map(|o| o.given).sum());
        }
        shut.advance_years(3);
        sound(open.world());
        for e in citing(open.world(), command) {
            fed += usize::from(e.kind == EventKind::HouseholdFed);
        }
        let deaths = |sim: &Sim| deaths_of(sim.world(), &hunger);
        (deaths(&shut), deaths(&open), fed, given)
    });
    println!("(shut, open, households fed because of it, grams given): {runs:?}");
    let shut: usize = runs.iter().map(|r| r.0).sum();
    let open: usize = runs.iter().map(|r| r.1).sum();
    assert!(shut > 20, "no hungry year: {shut} hunger deaths");
    assert!(open * 2 < shut, "{open} against {shut} hunger deaths");
    assert!(runs.iter().all(|r| r.2 > 0 && r.3 > 0), "{runs:?}");
}

#[test]
fn what_open_stores_gave_away_is_named_when_it_is_missed() {
    let missed = for_seeds(|seed| {
        let mut sim = in_a_hungry_year(seed);
        let commands = [0, 1].map(|_| sim.apply(Command::OpenStores { months: 24 }));
        // The second begins when the first is over.
        let w = sim.world();
        let until: Vec<Tick> = w.powers.open_stores.iter().map(|o| o.until).collect();
        assert_eq!(until, [w.tick + 24 * MONTH, w.tick + 48 * MONTH]);
        sim.apply(Command::Drought { years: 2 });
        sim.advance_years(5);
        sound(sim.world());
        let news = commands.iter().flat_map(|c| citing(sim.world(), *c));
        let trouble = news.filter(|e| {
            matches!(
                e.kind,
                EventKind::GranaryLow { .. }
                    | EventKind::GranaryEmpty
                    | EventKind::PriceRose { .. }
            )
        });
        trouble.count()
    });
    println!("troubles of the store that cite it: {missed:?}");
    assert!(missed.iter().sum::<usize>() > 0);
}

// ---- silver ----------------------------------------------------------------

#[test]
fn silver_goes_to_every_household_alike() {
    let mut sim = Sim::new(3);
    sim.advance_days(100);
    let before = sim.world().clone();
    let gift = sim.apply(Command::GiftMoney { pounds: 101 });
    let w = sim.world();
    let homes = before.resident_households().count() as i64;
    let share = 101 * PENCE_PER_POUND / homes;
    let odd = 101 * PENCE_PER_POUND - share * homes;
    assert!(share > 0 && odd > 0, "{share} and {odd}");
    for h in &w.households {
        let purse = |w: &World| w.money.balance(Money::Purse(h.id));
        let more = if h.is_resident() { share } else { 0 };
        assert_eq!(purse(w), purse(&before) + more, "{}", h.id);
    }
    let treasury = |w: &World| w.money.balance(Money::Treasury);
    assert_eq!(treasury(w), treasury(&before) + odd);
    assert_eq!(w.money.volume(Money::Gift), 101 * PENCE_PER_POUND);
    assert_eq!(w.events.len(), before.events.len() + 1);
    assert_eq!(w.commands.last().map(|c| c.event), Some(gift));
    sound(w);
}

#[test]
fn silver_feeds_the_poor_and_is_named_for_it() {
    let fed = for_seeds(|seed| {
        let mut sim = in_a_hungry_year(seed);
        sim.advance_days(180);
        let gift = sim.apply(Command::GiftMoney { pounds: 8_000 });
        sim.advance_days(90);
        sound(sim.world());
        let fed = citing(sim.world(), gift);
        fed.filter(|e| e.kind == EventKind::HouseholdFed).count()
    });
    println!("households fed by it: {fed:?}");
    assert!(fed.iter().sum::<usize>() > 0);
}

// ---- settlers --------------------------------------------------------------

#[test]
fn as_many_settlers_come_as_find_a_house() {
    let runs = for_seeds(|seed| {
        let mut sim = Sim::new(seed);
        sim.advance_years(2);
        let mut full = 0;
        let mut came_before: Vec<PersonId> = Vec::new();
        for party in 0.. {
            let asked = if party == 0 { 4 } else { 10 };
            let before = sim.world().clone();
            let command = sim.apply(Command::Settlers { households: asked });
            let w = sim.world();
            let new = &w.households[before.households.len()..];
            let expected = (asked as usize).min(before.free_plots());
            assert_eq!(new.len(), expected, "seed {seed}");
            let told = EventKind::SettlersCame {
                households: expected as i32,
                of: asked as i32,
            };
            assert!(citing(w, command).any(|e| e.kind == told), "seed {seed}");
            full += usize::from(expected < asked as usize);

            for home in new {
                assert!(home.is_resident() && home.plot.is_some());
                assert!(w.food.balance(Food::Pantry(home.id)) > 0);
                for p in &home.members {
                    let person = w.person(*p);
                    assert!(person.is_resident() && p.index() >= before.people.len());
                    let origin = w.events.get(person.origin).expect("logged");
                    let reason = ArriveReason::Sent;
                    assert_eq!(origin.kind, EventKind::Arrived { reason });
                    assert_eq!(origin.causes, [command]);
                    came_before.push(*p);
                }
            }
            let heads: i64 = new.iter().map(|h| h.members.len() as i64).sum();
            let pool = |w: &World| w.census.hinterland_pool();
            assert_eq!(pool(w), pool(&before) - heads);
            sound(w);
            if full == 2 {
                break;
            }
        }
        // Two parties sent at the same moment are not the same people.
        let names = |w: &World| -> Vec<String> {
            came_before.iter().map(|p| w.person(*p).name()).collect()
        };
        let bytes = Archive::new(sim.clone()).to_bytes();
        let mut loaded = Archive::from_bytes(&bytes).unwrap().sim(TRUNK).unwrap();
        assert_eq!(names(loaded.world()), names(sim.world()));
        for sim in [&mut sim, &mut loaded] {
            sim.advance_years(3);
        }
        assert_eq!(loaded.hash(), sim.hash(), "seed {seed}");
        sound(sim.world());
        (came_before.len(), full)
    });
    println!("(people who came, times the village was full): {runs:?}");
    assert!(runs.iter().all(|r| r.0 > 0 && r.1 > 0), "{runs:?}");
}

// ---- fever -----------------------------------------------------------------

/// Longest that anybody can be ill of a fever after it was sent: struck on the
/// last day, ill for four weeks, in danger for two months.
const FEVER_OVER: Tick = (30 + 28 + 61) * DAY;

/// Everything that a death or recovery says of a fever must be so.
fn check_fever(w: &World, command: EventId) -> (usize, usize) {
    let sent = w.events.get(command).expect("logged").tick;
    let mut ill: BTreeMap<EventId, PersonId> = BTreeMap::new();
    let (mut dead, mut well) = (0, 0);
    for e in w.events.iter() {
        let cited = e.causes.iter().filter(|c| ill.contains_key(c)).copied();
        let cited: Vec<EventId> = cited.collect();
        let over = |c: &EventId| {
            let cause = w.events.get(*c).expect("logged");
            cause.kind == EventKind::FellIll && !ill.contains_key(c)
        };
        match e.kind {
            EventKind::FellIll => {
                assert_eq!(e.causes, [command]);
                assert!(!ill.values().any(|p| *p == e.people[0]), "ill twice");
                ill.insert(e.id, e.people[0]);
            }
            EventKind::Recovered => {
                assert_eq!((&e.causes, cited.len()), (&cited, 1), "{}", e.id);
                assert_eq!(ill.remove(&cited[0]), Some(e.people[0]));
                well += 1;
            }
            EventKind::Died { reason, .. } => {
                assert!(!e.causes.iter().any(over), "{} cites a fever past", e.id);
                if reason == DeathReason::Fever {
                    assert_eq!(cited.len(), 1, "{}", e.id);
                    assert_eq!(ill[&cited[0]], e.people[0], "{}", e.id);
                    assert!(e.tick <= sent + FEVER_OVER, "{} is too late", e.id);
                    dead += 1;
                }
                ill.retain(|_, p| *p != e.people[0]);
            }
            _ => {}
        }
    }
    assert!(ill.is_empty(), "still ill: {ill:?}");
    assert!(w.powers.ill.is_empty() && w.powers.fevers.is_empty());
    (dead, well)
}

#[test]
fn a_worse_fever_kills_more_and_owns_every_death() {
    for land in Homeland::ALL {
        let died = [1, 2, 3].map(|severity| {
            let runs = for_seeds(|seed| {
                let mut sim = Sim::found(land, seed);
                sim.advance_years(3);
                sim.advance_days(37 * seed as i64 % 360);
                let lived = sim.world().residents.len();
                let command = sim.apply(Command::Fever { severity });
                sim.advance(FEVER_OVER);
                sound(sim.world());
                let (dead, well) = check_fever(sim.world(), command);
                assert!(well > 0, "seed {seed}: nobody recovered");
                (dead, lived)
            });
            let dead: usize = runs.iter().map(|r| r.0).sum();
            let lived: usize = runs.iter().map(|r| r.1).sum();
            dead * 1000 / lived
        });
        println!("{land}: dead of a fever of 1, 2, 3, permille: {died:?}");
        assert!((10..=30).contains(&died[0]), "{land}: {died:?}");
        assert!(died[0] < died[1] && died[1] < died[2], "{land}: {died:?}");
        assert!((100..=200).contains(&died[2]), "{land}: {died:?}");
    }
}

#[test]
fn the_old_the_small_and_the_hungry_die_first() {
    // (ill, dead) of those between five and sixty, of the others, and the dead
    // for whom hunger made the difference.
    let runs = for_seeds(|seed| {
        let mut sim = in_a_hungry_year(seed);
        sim.advance_days(150);
        sim.apply(Command::Fever { severity: 3 });
        sim.advance(FEVER_OVER);
        let w = sim.world();
        let mut count = [0usize; 5];
        for e in w.events.iter() {
            let dead = match e.kind {
                EventKind::FellIll => 0,
                EventKind::Died {
                    reason: DeathReason::Fever,
                    ..
                } => 1,
                _ => continue,
            };
            let age = w.person(e.people[0]).age(e.tick);
            let frail = usize::from(!(5..60).contains(&age));
            count[2 * frail + dead] += 1;
            count[4] += usize::from(dead == 1 && e.causes.len() > 1);
        }
        count
    });
    let sum = |n: usize| runs.iter().map(|r| r[n]).sum::<usize>();
    let (strong, frail) = ((sum(1), sum(0)), (sum(3), sum(2)));
    println!(
        "(dead, ill) from 5 to 59 {strong:?}, others {frail:?}; {} weakened by hunger",
        sum(4)
    );
    assert!(frail.0 * strong.1 > 3 * strong.0 * frail.1);
    assert!(sum(4) > 0, "hunger killed nobody who was ill");
}

#[test]
fn the_ill_stay_at_home_and_lose_health() {
    let mut sim = Sim::new(2);
    sim.advance_years(1);
    sim.advance_days(150);
    let mut well = sim.clone();
    sim.apply(Command::Fever { severity: 3 });
    let mut worked = [0, 0];
    for _ in 0..45 * DAY / HOUR {
        for (n, sim) in [&mut well, &mut sim].into_iter().enumerate() {
            sim.advance(HOUR);
            let w = sim.world();
            let people = w.residents.iter().map(|p| w.person(*p));
            worked[n] += people.filter(|p| p.activity == Activity::Working).count();
            for ill in &w.powers.ill {
                let told = w.events.get(ill.event).expect("logged").tick;
                if w.tick > told {
                    assert_ne!(w.person(ill.person).activity, Activity::Working);
                }
            }
        }
    }
    println!("hours worked without and with the fever: {worked:?}");
    assert!(worked[1] * 10 < worked[0] * 8, "{worked:?}");
    let health = |sim: &Sim| {
        let w = sim.world();
        let sum: i32 = w.residents.iter().map(|p| w.person(*p).health).sum();
        sum / w.residents.len() as i32
    };
    assert!(health(&sim) + 50 < health(&well));
    let weak = sim.world().events.iter().filter(|e| {
        let of_fever = |c: &EventId| {
            let cause = sim.world().events.get(*c).expect("logged");
            cause.kind == EventKind::FellIll
        };
        e.kind == EventKind::Weakened && e.causes.iter().any(of_fever)
    });
    assert!(weak.count() > 0);
}

// ---- fair weather ----------------------------------------------------------

fn grown(w: &World) -> i64 {
    let wild = FoodSource::ALL.map(|s| w.food.volume(s.account()));
    w.food.volume(Food::Harvest) + wild.iter().sum::<i64>()
}

#[test]
fn fair_weather_fills_the_stores_of_every_land() {
    for land in Homeland::ALL {
        let runs = for_seeds(|seed| {
            let mut alone = Sim::found(land, seed);
            alone.advance_years(2);
            let mut fair = alone.clone();
            let command = fair.apply(Command::Fair { years: 6 });
            for sim in [&mut alone, &mut fair] {
                sim.advance_years(6);
                sound(sim.world());
            }
            let turned = citing(fair.world(), command);
            let mut turned = turned.filter(|e| matches!(e.kind, EventKind::WeatherTurned { .. }));
            assert!(turned.next().is_some());
            (grown(alone.world()), grown(fair.world()))
        });
        let alone: i64 = runs.iter().map(|r| r.0).sum();
        let fair: i64 = runs.iter().map(|r| r.1).sum();
        println!(
            "{land}: {} t, with fair weather {} t",
            alone / 1_000_000,
            fair / 1_000_000
        );
        assert!(fair > alone, "{land}: {fair} against {alone}");
    }
}

/// Ten years under one regime, for each land and each regime that may be fair.
#[test]
fn no_regime_is_kinder_to_a_land_than_the_fair_one() {
    for land in Homeland::ALL {
        let food = |regime: Regime| -> i64 {
            let runs = for_seeds(|seed| {
                let mut world = Sim::found(land, seed).world().clone();
                let until = 10 * YEAR;
                world.weather.held_until = Some(until);
                world.weather.held.push(HeldWeather {
                    regime,
                    until,
                    event: EventId(0),
                });
                let mut archive = Archive::new(Sim::found(land, seed));
                archive.branches.get_mut(TRUNK).unwrap().world = world;
                let mut sim = archive.sim(TRUNK).unwrap();
                sim.advance(until);
                grown(sim.world())
            });
            runs.iter().sum()
        };
        let fair = land.profile().climate.fair;
        let kindest = food(fair);
        for other in [Regime::Dry, Regime::Normal, Regime::Wet] {
            let given = food(other);
            // Seeds differ by more than a hundredth.
            assert!(
                kindest * 101 >= given * 100,
                "{land}: {fair:?} {kindest} g, {other:?} {given} g"
            );
        }
    }
}

// ---- determinism -----------------------------------------------------------

/// Each power, and a day in the middle of what it does.
const MIDDLES: [(Command, i64); 5] = [
    (Command::Fair { years: 2 }, 400),
    (Command::OpenStores { months: 12 }, 100),
    (Command::GiftMoney { pounds: 700 }, 20),
    (Command::Settlers { households: 6 }, 3),
    (Command::Fever { severity: 3 }, 17),
];

#[test]
fn a_save_in_the_middle_of_every_power_changes_nothing() {
    for land in Homeland::ALL {
        for (command, middle) in MIDDLES {
            let run = |saved: bool| {
                let mut sim = Sim::found(land, 7);
                sim.advance_days(1_500);
                sim.apply(Command::Drought { years: 2 });
                sim.advance_days(400);
                sim.apply(command);
                // Not at the end of a day.
                sim.advance(middle * DAY + 7 * HOUR + 11);
                if saved {
                    let bytes = Archive::new(sim.clone()).to_bytes();
                    let loaded = Archive::from_bytes(&bytes).unwrap().sim(TRUNK).unwrap();
                    assert_eq!(loaded, sim, "{land} {command}");
                    sim = loaded;
                }
                sim.advance_years(2);
                sim.hash()
            };
            assert_eq!(run(false), run(true), "{land} {command}");
        }
    }
}

#[test]
fn a_realm_with_every_power_is_the_same_through_a_save_and_a_branch() {
    let run = |saved: bool| {
        let mut realm = Realm::found(2, Tradition::Living, Roads::Open);
        realm.advance_days(500);
        for ((command, _), land) in MIDDLES.into_iter().zip(Homeland::ALL.into_iter().cycle()) {
            realm.apply(land, command);
            realm.advance_days(5);
        }
        let middle = realm.tick();
        if saved {
            let bytes = RealmArchive::new(realm.clone()).to_bytes();
            let mut archive = RealmArchive::from_bytes(&bytes).unwrap();
            // Going back to a day gives the hash that day had.
            let mut later = realm.clone();
            later.advance_days(60);
            archive.put(TRUNK, later).unwrap();
            archive.branch(TRUNK, "again", Some(middle)).unwrap();
            let again = archive.sim("again").unwrap();
            assert_eq!(again.hash(), realm.hash());
            realm = again;
        }
        realm.advance_days(400);
        assert_eq!(realm.audit(), Vec::<String>::new());
        realm.hash()
    };
    assert_eq!(run(false), run(true));
}
