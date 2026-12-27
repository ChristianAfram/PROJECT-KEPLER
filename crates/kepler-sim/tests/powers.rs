//! Gate P3: what the player can do besides drought, cold, rain and grain. Each
//! power does what it says, through the systems there are, and `why` finds it.
//! That worlds without them are as they were is `valley_unchanged.rs`; ledgers,
//! causes and lands together are in `gates.rs` and `realm.rs`.
//! Gate F2, for strike, heal and inspire, is at the end; what a stroke does to
//! houses is in `fire.rs`, to works in the fire system's own tests.

mod common;

use std::collections::BTreeMap;

use kepler_sim::clock::{DAY, HOUR, MONTH, Tick, YEAR};
use kepler_sim::commands::{HeldWeather, Mark, PENCE_PER_POUND};
use kepler_sim::events::{ArriveReason, DeathReason, FoodSource};
use kepler_sim::ledger::{Food, Money};
use kepler_sim::people::{Activity, Occupation};
use kepler_sim::save::{Archive, RealmArchive, TRUNK};
use kepler_sim::systems::works;
use kepler_sim::works::{Wait, WorkKind};
use kepler_sim::world::Regime;
use kepler_sim::{
    Command, Event, EventId, EventKind, Homeland, PersonId, Realm, Roads, Sim, Tradition, World,
    narrate,
};

use common::Gated;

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
    let mut sim = Sim::new(seed).ordered();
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
    let mut sim = Sim::new(3).ordered();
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
        let mut sim = Sim::new(seed).ordered();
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
                let mut sim = Sim::found(land, seed).ordered();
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
    let mut sim = Sim::new(2).ordered();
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
            let mut alone = Sim::found(land, seed).ordered();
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
                let mut world = Sim::found(land, seed).ordered().world().clone();
                let until = 10 * YEAR;
                world.weather.held_until = Some(until);
                world.weather.held.push(HeldWeather {
                    regime,
                    until,
                    event: EventId(0),
                });
                let mut archive = Archive::new(Sim::found(land, seed).ordered());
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
                let mut sim = Sim::found(land, 7).ordered();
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
        let mut realm = Realm::found(2, Tradition::Living, Roads::Open).ordered();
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

// ---- gate F2: powers that are pointed at something -------------------------

/// Everybody but `spared`, every household, every ledger and every work.
fn untouched(before: &World, after: &World, spared: &[PersonId]) {
    for p in &before.people {
        if !spared.contains(&p.id) {
            assert_eq!(after.person(p.id), p, "seed {}", after.seed);
        }
    }
    assert_eq!(after.households, before.households);
    assert_eq!(after.food, before.food);
    assert_eq!(after.money, before.money);
    assert_eq!(after.weather, before.weather);
    assert_eq!(after.economy, before.economy);
}

/// Somebody hungry, weak and ill: a fever in the hungry year of a drought.
fn sick_and_starving(seed: u64) -> (Sim, PersonId) {
    let mut sim = in_a_hungry_year(seed);
    sim.apply(Command::Fever { severity: 3 });
    for _ in 0..3 * YEAR / DAY {
        sim.advance(DAY);
        let w = sim.world();
        let found = w.powers.ill.iter().map(|i| i.person).find(|p| {
            let p = w.person(*p);
            p.hungry.is_some() && p.weak.is_some()
        });
        if let Some(person) = found {
            return (sim, person);
        }
        if w.powers.ill.is_empty() {
            sim.apply(Command::Fever { severity: 3 });
        }
    }
    panic!("seed {seed}: nobody was ever hungry, weak and ill at once");
}

#[test]
fn healing_gives_one_person_all_their_health_and_closes_what_ailed_them() {
    for seed in 1..=3 {
        let (mut sim, person) = sick_and_starving(seed);
        let before = sim.world().clone();
        let command = sim.apply(Command::Heal { person });
        let w = sim.world();
        let p = w.person(person);
        assert_eq!((p.health, p.hunger), (1000, 0));
        assert!(p.hungry.is_none() && p.weak.is_none());
        assert!(w.powers.illness(person).is_none());
        untouched(&before, w, &[person]);
        sound(w);

        let new: Vec<&Event> = w.events.iter().skip(before.events.len() + 1).collect();
        let kinds: Vec<&EventKind> = new.iter().map(|e| &e.kind).collect();
        assert_eq!(
            kinds,
            [
                &EventKind::Healed,
                &EventKind::Recovered,
                &EventKind::HungerEnded,
                &EventKind::Regained
            ]
        );
        assert_eq!(new[0].causes, [command]);
        for event in &new[1..] {
            assert_eq!(event.causes[0], new[0].id, "{:?}", event.kind);
            assert_eq!(event.people, [person]);
        }
        let person_was = before.person(person);
        assert!(new[2].causes.contains(&person_was.hungry.unwrap()));
        assert!(new[3].causes.contains(&person_was.weak.unwrap()));
    }
}

#[test]
fn an_idea_is_put_into_one_head_and_costs_nothing() {
    let mut sim = Sim::new(1).ordered();
    sim.advance_days(40);
    let before = sim.world().clone();
    let person = somebody_grown(&before);
    let command = sim.apply(Command::Inspire {
        person,
        work: WorkKind::Mill,
    });
    let w = sim.world();
    let idea = w.works.idea.expect("an idea");
    assert_eq!((idea.kind, idea.person), (WorkKind::Mill, person));
    let came = w.events.get(idea.event).unwrap();
    assert_eq!(
        came.kind,
        EventKind::IdeaCame {
            work: WorkKind::Mill
        }
    );
    assert_eq!(came.causes, [command]);
    assert_eq!(came.people, [person]);
    assert_eq!(w.works.built, before.works.built);
    untouched(&before, w, &[]);
    sound(w);

    // Where the ways are fixed nobody builds, whatever is whispered.
    let mut fixed = Sim::found_with(Homeland::Valley, 1, Tradition::Fixed).ordered();
    let person = somebody_grown(fixed.world());
    fixed.apply(Command::Inspire {
        person,
        work: WorkKind::Mill,
    });
    assert_eq!(fixed.world().works.idea, None);
}

fn somebody_grown(w: &World) -> PersonId {
    let mut residents = w.residents.iter().copied();
    let adult = residents.find(|p| w.person(*p).age(w.tick) >= 20);
    adult.expect("an adult")
}

/// The first work begun after `since`.
fn next_begun(w: &World, since: EventId) -> Option<&Event> {
    let mut later = w.events.iter().filter(|e| e.id > since);
    later.find(|e| matches!(e.kind, EventKind::WorkBegun { .. }))
}

#[test]
fn a_whispered_idea_is_the_next_work_begun() {
    let followed = for_seeds(|seed| {
        let mut sim = Sim::new(seed).ordered();
        sim.advance_years(2);
        let person = somebody_grown(sim.world());
        let work = WorkKind::Hall;
        let command = sim.apply(Command::Inspire { person, work });
        sim.advance_years(5);
        let w = sim.world();
        sound(w);
        let idea = citing(w, command).find(|e| e.kind == EventKind::IdeaCame { work });
        let idea = idea.expect("it was heard").id;
        next_begun(w, command).is_some_and(|b| {
            matches!(b.kind, EventKind::WorkBegun { work: begun, .. } if begun == work)
                && b.causes.contains(&idea)
        })
    });
    println!("begun next: {followed:?}");
    assert!(followed.iter().filter(|f| **f).count() >= 8, "{followed:?}");
}

#[test]
fn a_village_too_poor_for_a_whispered_idea_does_not_begin() {
    let poor = for_seeds(|seed| {
        // The founders' silver is spent there by now.
        let mut sim = Sim::found(Homeland::Snow, seed).ordered();
        sim.advance_years(4);
        let person = somebody_grown(sim.world());
        let work = WorkKind::Hall;
        let command = sim.apply(Command::Inspire { person, work });
        let mut days = 0;
        for _ in 0..5 * YEAR / DAY {
            let waits = works::waits_for(sim.world());
            sim.advance(DAY);
            let w = sim.world();
            if let Some(begun) = next_begun(w, command) {
                let EventKind::WorkBegun { pence, .. } = begun.kind else {
                    unreachable!("asked for one");
                };
                // It held three times the price, and has paid it today.
                let left = w.money.balance(Money::Treasury);
                assert!(left >= 2 * pence, "seed {seed}: {left} after {pence}");
                assert_eq!(begun.people, [person], "seed {seed}");
                break;
            }
            days += i32::from(matches!(waits, Some(Wait::Money { .. })));
        }
        days
    });
    println!("days spent waiting for money: {poor:?}");
    assert!(poor.iter().sum::<i32>() > 0, "none was ever too poor");
}

#[test]
fn aimed_at_nothing_a_power_is_logged_and_does_nothing() {
    let mut sim = Sim::new(2).ordered();
    sim.advance_years(2);
    let w = sim.world();
    let dead = w.people.iter().find(|p| !p.is_alive()).expect("a death").id;
    let child = w.residents.iter().copied();
    let child = child
        .into_iter()
        .find(|p| w.person(*p).occupation == Occupation::Child)
        .expect("a child");
    let nobody = PersonId(u32::MAX);
    let empty = w.free_plot().expect("an empty plot");
    let aimed_at_nothing = [
        Command::Strike {
            at: Mark::Home(u32::MAX),
        },
        Command::Strike { at: Mark::Work(99) },
        Command::Heal { person: dead },
        Command::Heal { person: nobody },
        Command::Inspire {
            person: dead,
            work: WorkKind::Mill,
        },
        Command::Inspire {
            person: nobody,
            work: WorkKind::Mill,
        },
        Command::Inspire {
            person: child,
            work: WorkKind::Mill,
        },
    ];
    let before = w.clone();
    for command in aimed_at_nothing {
        let logged = sim.apply(command);
        let w = sim.world();
        assert_eq!(logged.index(), w.events.len() - 1, "{command}");
        narrate::line(w, logged);
    }
    let w = sim.world();
    assert_eq!(w.works, before.works);
    assert_eq!(w.hydrology, before.hydrology);
    untouched(&before, w, &[]);

    // An empty house is struck, and there is nobody to burn out.
    let before = sim.world().events.len();
    sim.apply(Command::Strike {
        at: Mark::Home(empty),
    });
    assert_eq!(sim.world().events.len(), before + 2);
    assert!(sim.world().works.burnt.is_empty());
    sound(sim.world());
}

#[test]
fn pointed_powers_are_the_same_again_from_a_save() {
    let mut sim = Sim::new(4).ordered();
    sim.advance_days(400);
    let person = somebody_grown(sim.world());
    for command in [
        Command::Strike { at: Mark::Store },
        Command::Heal { person },
        Command::Inspire {
            person,
            work: WorkKind::Hall,
        },
        Command::Strike { at: Mark::Home(0) },
    ] {
        sim.apply(command);
        sim.advance_days(30);
    }
    let end = sim.world().tick;
    let mut archive = Archive::new(sim.clone());
    archive
        .branch(TRUNK, "again", Some(end - 50 * DAY))
        .unwrap();
    let archive = Archive::from_bytes(&archive.to_bytes()).unwrap();
    let mut again = archive.sim("again").unwrap();
    for logged in sim
        .world()
        .commands
        .iter()
        .skip(again.world().commands.len())
    {
        again.advance(logged.tick - again.world().tick);
        again.apply(logged.command);
    }
    again.advance(end - again.world().tick);
    assert_eq!(again.hash(), sim.hash());
    let loaded = archive.sim(TRUNK).unwrap();
    assert_eq!(loaded.hash(), sim.hash());
}
