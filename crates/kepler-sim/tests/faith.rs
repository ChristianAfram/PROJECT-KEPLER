//! Milestone 5: gates B1 to B5 and the hash part of B7, and what all of faith rests on.
//! The wording and the numbers are those of `docs/GATES.md`.

mod common;
mod players;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use common::Gated;
use kepler_sim::clock::{DAY, MONTH, Tick, YEAR};
use kepler_sim::events::Far;
use kepler_sim::gods::{
    BELIEVES, Beliefs, Faith, Feeling, God, Gods, HAND_FELT, Verdict, did, price,
};
use kepler_sim::ids::{EventId, PersonId};
use kepler_sim::ledger::Food;
use kepler_sim::narrate::describe;
use kepler_sim::save::{Archive, RealmArchive, TRUNK};
use kepler_sim::{Command, EventKind, Homeland, Realm, Roads, Sim, Tradition, WithGods, World};
use players::Player;

fn sim(land: Homeland, seed: u64) -> Sim {
    Sim::found_among(land, seed, Tradition::Living, WithGods::On).ordered()
}

fn realm(seed: u64) -> Realm {
    Realm::found_among(seed, Tradition::Living, Roads::Open, WithGods::On).ordered()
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
            let forgotten = gods(sim.world()).of(God::You).lost.is_some();
            sim.apply(command);
            if !forgotten && price(&command) <= before {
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
    let [yours, rivals] = God::ALL.map(|god| held(sim.world(), god));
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
            held: yours,
        };
        assert_eq!(w.events.get(event).expect("logged").kind, refused);
        assert_eq!((w.commands.len(), w.commands[n].command), (n + 1, command));
    }
    // What is affordable happens, is paid for once, and is known as a god's deed.
    let event = sim.apply(Command::GiftGrain { tons: 5 });
    let w = sim.world();
    assert_eq!(w.food.volume(Food::Gift), 5_000_000);
    assert_eq!(held(w, God::You), yours - 40);
    assert_eq!(held(w, God::Rival), rivals);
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
    let without = Sim::found(Homeland::Woods, 5).ordered();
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

/// Nobody sees anything of the player here, so in the end nobody believes in them. The
/// year after that decides it, once for good. That it goes for the rival too is
/// tested in `systems::faith`, for here it looks after itself.
#[test]
fn a_god_is_forgotten_a_year_after_its_last_believer() {
    let god = God::You;
    let mut sim = sim(Homeland::Snow, 4);
    for _ in 0..120 {
        sim.advance_years(1);
        if gods(sim.world()).of(god).lost.is_some() {
            break;
        }
    }
    sim.advance_years(5);
    let world = sim.world();
    let standing = gods(world).of(god);
    let logged = |e: EventId| world.events.get(e).expect("logged");
    let lost = logged(standing.lost.expect("lost"));
    assert_eq!(lost.kind, EventKind::GodForgotten { god });
    assert_eq!(lost.tick - standing.last_believed, YEAR);
    // By whoever died, went or turned away last, and why they did.
    let loss = logged(lost.causes[0]);
    assert!(loss.id < lost.id && loss.tick >= standing.last_believed);
    let turned = |k: &EventKind| *k == EventKind::LostFaith { god };
    for event in world.events.iter().filter(|e| turned(&e.kind)) {
        let last = event
            .causes
            .iter()
            .map(|c| logged(*c))
            .max_by_key(|c| c.tick);
        let last = last.expect("a cause");
        let sign = matches!(last.kind, EventKind::Credited { god: of, .. } if of == god);
        let told = describe(world, event);
        let unseen = told.contains("seen nothing since");
        assert_eq!(unseen, sign && last.tick < event.tick, "{told}");
    }
    assert!(world.events.iter().any(|e| turned(&e.kind)));
    let forgotten = |k: &EventKind| *k == EventKind::GodForgotten { god };
    let forgotten = world.events.iter().filter(|e| forgotten(&e.kind));
    assert_eq!(forgotten.count(), 1);
    assert_eq!(gods(world).believers(god), 0);
    const { assert!(BELIEVES > 200, "strangers have only heard of gods") }
}

// ---- gates B2 to B4: the game of faith --------------------------------------

const SEEDS: u64 = 10;
/// At least so many of the seeds have to come out right, in each land.
const MOST: usize = 8;
/// So many runs at a time.
const WORKERS: usize = 2;

/// One village and its player, as it stood at the end.
struct Lived {
    land: Homeland,
    seed: u64,
    /// After [`CHOICES`] years.
    then: Option<Mood>,
    /// Believers in the player at the end, and in the rival.
    believers: usize,
    of_rival: usize,
    /// Whether the rival is feared more than trusted at the end.
    dreads_rival: bool,
    credited: Credits,
    /// When which god did what, and how long the log is after `years`.
    deeds: Vec<(Tick, God, Command)>,
    years: i64,
    events: usize,
}

#[derive(Default)]
struct Credits {
    right: usize,
    wrong: usize,
}

struct Mood {
    residents: usize,
    trust: i32,
    fear: i32,
    stands: Vec<String>,
    customs: String,
}

/// Years after which choices must show, and after which it is asked who believes.
const CHOICES: i64 = 50;
const FORGET: i64 = 60;
const CENTURY: i64 = 100;

/// Every land and seed with this player, for so many years.
fn play(player: Player, years: i64) -> Vec<Lived> {
    let runs = Homeland::ALL.into_iter();
    let runs = runs.flat_map(|land| (1..=SEEDS).map(move |seed| (land, seed)));
    let next = std::sync::Mutex::new(runs);
    let live = || {
        let mut lived = Vec::new();
        loop {
            let run = next.lock().expect("no panic").next();
            let Some((land, seed)) = run else {
                return lived;
            };
            lived.push(live_through(player, land, seed, years));
        }
    };
    std::thread::scope(|s| {
        let threads: Vec<_> = (0..WORKERS).map(|_| s.spawn(live)).collect();
        let runs = threads.into_iter();
        let mut runs: Vec<Lived> = runs.flat_map(|t| t.join().expect("lived")).collect();
        runs.sort_by_key(|r| (r.land, r.seed));
        runs
    })
}

fn live_through(player: Player, land: Homeland, seed: u64, years: i64) -> Lived {
    let mut sim = sim(land, seed);
    let mut then = None;
    let mut held = gods(sim.world()).faith.clone();
    for day in 0..years * 360 {
        if let Some(command) = player.acts(sim.world()) {
            sim.apply(command);
        }
        sim.advance(DAY);
        held = changes_have_causes(sim.world(), &held);
        if day + 1 == CHOICES * 360 {
            then = Some(mood(sim.world()));
        }
    }
    let world = sim.world();
    assert_eq!(world.audit(), Vec::<String>::new());
    Lived {
        land,
        seed,
        then,
        believers: gods(world).believers(God::You),
        of_rival: gods(world).believers(God::Rival),
        dreads_rival: {
            let (trust, fear) = gods(world).mean(God::Rival);
            fear > trust
        },
        credited: {
            worship_has_reasons(world);
            marked_as_it_is(world)
        },
        deeds: deeds_paid(world),
        years,
        events: world.events.len(),
    }
}

fn gods(world: &World) -> &Gods {
    world.gods.as_ref().expect("gods")
}

fn mood(world: &World) -> Mood {
    let (trust, fear) = gods(world).mean(God::You);
    // Not the works, which differ by what was given. Only faith builds shrines.
    let shrines = gods(world).shrines.iter().filter(|s| s.stands());
    let shrines = shrines.map(|s| format!("{:?} {:?}", s.god, s.built_of));
    Mood {
        residents: world.residents.len(),
        trust,
        fear,
        stands: shrines.collect(),
        customs: format!("{:?}", world.customs.forms()),
    }
}

type Held = BTreeMap<PersonId, Beliefs>;

/// Whatever a resident holds otherwise than the day before, they do for a reason. It
/// rose by what they credited to that god today, or by what their parents hold it for.
/// It fell by what they credited, by a prayer that nobody heard, or because of what
/// cost their parents theirs. Only on the day of the year on which all faith fades
/// it may fall by itself, and then by no more than it fades. Returns what is held now.
fn changes_have_causes(world: &World, before: &Held) -> Held {
    let now = &gods(world).faith;
    let drifts = world.tick % YEAR == 0;
    for (person, held) in now {
        let Some(had) = before.get(person).filter(|had| *had != held) else {
            continue;
        };
        // Who left and came home within the day begins anew.
        let today = world.events.iter().rev();
        let mut today = today.take_while(|e| world.tick - e.tick < DAY);
        if today.any(|e| matches!(e.kind, EventKind::Returned { .. }) && e.people.contains(person))
        {
            continue;
        }
        let parents = [world.person(*person).mother, world.person(*person).father];
        let parents: Vec<PersonId> = parents.into_iter().flatten().collect();
        for (god, feeling) in God::ALL.iter().flat_map(|g| Feeling::ALL.map(|f| (*g, f))) {
            let (is, was) = (&held[god as usize], &had[god as usize]);
            let (value, old) = (is.of(feeling), was.of(feeling));
            // Of what is news to their parents too they may hear on the same day.
            let of_parents = |of: &dyn Fn(PersonId, &Faith) -> bool| {
                let both = [before, now].into_iter();
                let mut all = both.flat_map(|all| {
                    let theirs = parents.iter();
                    theirs.filter_map(|p| Some((*p, &all.get(p)?[god as usize])))
                });
                drifts && all.any(|(p, faith)| of(p, faith))
            };
            let why = is.why(feeling);
            let raised = moves(world, *person, why, god, feeling, true)
                || of_parents(&|p, f| f.why(feeling) == why || is_coming(world, p, why));
            let lost = is.lost(feeling);
            let lowered = lost.is_some_and(|lost| {
                moves(world, *person, lost, god, feeling, false)
                    || of_parents(&|_, f| f.lost(feeling) == Some(lost))
            });
            let share = if feeling == Feeling::Trust { 60 } else { 135 };
            let fades = drifts && old - value <= (old * share / 1000).max(1);
            let told = format!(
                "{} {}, {person}: {feeling:?} of {god} went from {old} to {value} for {why}, {:?}, less for {lost:?}",
                world.homeland,
                world.tick / DAY,
                world.events.get(why.event).map(|e| &e.kind),
            );
            assert!(why == was.why(feeling) || raised, "{told}");
            assert!(
                lost.is_none() || lost == was.lost(feeling) || lowered,
                "{told}"
            );
            assert!(value <= old || raised, "{told}");
            // Or it was raised again on the same day, but by less.
            let first = || {
                let today = world.events.iter().rev();
                let mut today = today.take_while(|e| world.tick - e.tick < DAY);
                let here = |event| Far {
                    land: world.homeland,
                    event,
                };
                today.any(|e| moves(world, *person, here(e.id), god, feeling, false))
            };
            let both = || raised && first();
            assert!(value >= old || lowered || fades || both(), "{told}");
        }
    }
    now.clone()
}

fn is_coming(world: &World, person: PersonId, why: Far) -> bool {
    why.land == world.homeland && why.event == world.person(person).origin
}

/// Whether this event of today raises what a person holds of a god, or lowers it.
fn moves(world: &World, person: PersonId, why: Far, god: God, feeling: Feeling, up: bool) -> bool {
    let event = world.events.get(why.event);
    let Some(event) = event.filter(|_| why.land == world.homeland) else {
        return false;
    };
    let theirs = event.people.is_empty() || event.people.contains(&person);
    let days = (world.tick - event.tick) / DAY;
    let does = match event.kind {
        EventKind::Credited {
            god: of, verdict, ..
        } => {
            let thanks = verdict == Verdict::Thanks;
            days == 0
                && match (feeling, up) {
                    (Feeling::Trust, true) => of == god && thanks,
                    // Who thanks one god has less left for the other, and whom one
                    // struck, the other did not guard.
                    (Feeling::Trust, false) => of != god || !thanks,
                    (Feeling::Fear, true) => of == god && !thanks,
                    (Feeling::Fear, false) => of == god && thanks,
                }
        }
        // That a prayer went unheard shows when they pray again.
        EventKind::Prayed { god: to, .. } => {
            to == god && feeling == Feeling::Trust && !up && days <= 90
        }
        _ => false,
    };
    theirs && does
}

/// People pray to a god, or feed it, for what makes them trust or fear it, if not for
/// what they want of it now.
fn worship_has_reasons(world: &World) {
    for event in world.events.iter() {
        let (god, not) = match event.kind {
            EventKind::Prayed { god, .. } => (god, Verdict::Blame),
            EventKind::OfferingMade { god, .. } => (god, Verdict::Thanks),
            _ => continue,
        };
        for cause in event.causes.iter().filter_map(|c| world.events.get(*c)) {
            if let EventKind::Credited {
                god: of, verdict, ..
            } = cause.kind
            {
                assert!(
                    of == god && verdict != not,
                    "{}: {:?}",
                    event.id,
                    cause.kind
                );
            }
        }
    }
}

/// Every deed in its order. Each was paid at the price for all, and those of the rival
/// have their reasons in the log.
fn deeds_paid(world: &World) -> Vec<(Tick, God, Command)> {
    let events = world.events.iter();
    let done = events.filter_map(|e| Some((e, e.kind.deed()?)));
    let done: Vec<_> = done
        .map(|(e, (god, command))| {
            assert!(god == God::You || !e.causes.is_empty(), "{}", e.id);
            (e.tick, god, command)
        })
        .collect();
    for god in God::ALL {
        let cost = done.iter().filter(|d| d.1 == god).map(|d| price(&d.2));
        let paid = world.events.iter().filter_map(|e| match e.kind {
            EventKind::PowerPaid { god: by, favour } if by == god => Some(favour),
            _ => None,
        });
        assert_eq!(cost.sum::<i64>(), paid.sum::<i64>(), "{god:?}");
    }
    done
}

/// How much of what was credited is so by the log. Each says of itself what it is.
fn marked_as_it_is(world: &World) -> Credits {
    let mut credits = Credits::default();
    for event in world.events.iter() {
        let EventKind::Credited {
            what, god, right, ..
        } = event.kind
        else {
            continue;
        };
        assert_eq!(right, had_a_hand(world, what, god), "{}", event.id);
        assert_eq!(event.causes[0], what);
        credits.right += usize::from(right);
        credits.wrong += usize::from(!right);
    }
    credits
}

/// The same as `gods::did`, asked of the log itself: go back from `what` through
/// everything of the year before it, and stop at the first deed of any god.
fn had_a_hand(world: &World, what: EventId, god: God) -> bool {
    let since = world.events.get(what).expect("logged").tick - HAND_FELT;
    let mut level = BTreeSet::from([what]);
    while !level.is_empty() {
        let mut earlier = BTreeSet::new();
        for event in level.iter().filter_map(|e| world.events.get(*e)) {
            let Some((by, command)) = event.kind.deed() else {
                earlier.extend(&event.causes);
                continue;
            };
            let goes_on = match command {
                Command::Drought { years } | Command::Cold { years } => i64::from(years) * YEAR,
                Command::Fair { years } => i64::from(years) * YEAR,
                Command::OpenStores { months } => i64::from(months) * MONTH,
                _ => 0,
            };
            if by == god && event.tick + goes_on >= since {
                return true;
            }
        }
        let recent = |e: &EventId| {
            let event = world.events.get(*e).expect("logged");
            event.tick >= since || event.kind.deed().is_some()
        };
        level = earlier.into_iter().filter(recent).collect();
    }
    false
}

/// Each player is played once for all the gates.
fn kind() -> &'static [Lived] {
    static LIVED: OnceLock<Vec<Lived>> = OnceLock::new();
    LIVED.get_or_init(|| play(Player::Kind, CENTURY))
}

fn cruel() -> &'static [Lived] {
    static LIVED: OnceLock<Vec<Lived>> = OnceLock::new();
    LIVED.get_or_init(|| play(Player::Cruel, CHOICES))
}

/// In every land enough of the seeds. Prints how many.
fn in_most_seeds(what: &str, runs: &[Lived], holds: impl Fn(&Lived) -> bool) {
    let mut short = Vec::new();
    for land in Homeland::ALL {
        let of_land = runs.iter().filter(|r| r.land == land);
        let not: Vec<u64> = of_land.filter(|r| !holds(r)).map(|r| r.seed).collect();
        let good = SEEDS as usize - not.len();
        println!("{what}, {land}: {good} of {SEEDS}, not {not:?}");
        if good < MOST {
            short.push(land);
        }
    }
    assert!(short.is_empty(), "{what}: too few in {short:?}");
}

/// That every change of trust and fear has a cause is checked on every day of these
/// runs, in `changes_have_causes`.
#[test]
fn b2_people_have_reasons_and_are_often_right_and_often_wrong() {
    for (player, runs) in [("kind", kind()), ("cruel", cruel())] {
        assert_eq!(runs.len(), 40);
        let right: usize = runs.iter().map(|r| r.credited.right).sum();
        let wrong: usize = runs.iter().map(|r| r.credited.wrong).sum();
        println!("{player}: {right} right, {wrong} wrong");
        let least = (right + wrong) / 5;
        assert!(right > 0 && right >= least, "{player}: {right} right");
        assert!(wrong > 0 && wrong >= least, "{player}: {wrong} wrong");
    }
}

#[test]
fn b3_choices_show_after_fifty_years() {
    fn then(run: &Lived) -> &Mood {
        run.then.as_ref().expect("fifty years")
    }
    in_most_seeds("kind is trusted more than feared", kind(), |r| {
        then(r).trust > then(r).fear
    });
    in_most_seeds("cruel is feared more than trusted", cruel(), |r| {
        then(r).fear > then(r).trust
    });
    let twin = |r: &Lived| {
        let mut all = cruel().iter();
        let twin = all.find(|c| (c.land, c.seed) == (r.land, r.seed));
        then(twin.expect("the same land and seed"))
    };
    in_most_seeds("other things stand", kind(), |r| {
        then(r).stands != twin(r).stands
    });
    in_most_seeds("other customs hold", kind(), |r| {
        then(r).customs != twin(r).customs
    });
}

#[test]
fn b4_who_does_nothing_is_forgotten_and_who_helps_is_not() {
    let absent = play(Player::Absent, FORGET);
    in_most_seeds("absent is forgotten", &absent, |r| r.believers == 0);
    in_most_seeds("kind is remembered", kind(), |r| r.believers > 0);
}

/// What the rival may know is for `systems::rival` to keep to: it reads the village
/// and the feed. Here it is played against, at the end of a century.
#[test]
fn b5_the_rival_is_a_match_for_a_kind_player() {
    let ahead = kind().iter().filter(|r| r.of_rival > r.believers);
    let ahead: Vec<_> = ahead.map(|r| (r.land, r.seed)).collect();
    println!("the rival has more in {} of 40: {ahead:?}", ahead.len());
    assert_eq!(kind().len(), 40);
    assert!((12..=28).contains(&ahead.len()), "{} of 40", ahead.len());
}

/// What rivals of ten characters do in forty centuries. Some would rather be feared.
#[test]
fn the_rival_has_more_than_one_idea() {
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let deeds = kind().iter().flat_map(|r| &r.deeds);
    for (_, _, command) in deeds.filter(|d| d.1 == God::Rival) {
        let shown = format!("{command:?}");
        let name = shown.split(' ').next().unwrap_or_default();
        *kinds.entry(name.into()).or_default() += 1;
    }
    let all: usize = kinds.values().sum();
    let most = kinds.values().max().copied().unwrap_or(0);
    let dreaded = kind().iter().filter(|r| r.dreads_rival).count();
    println!("{all} deeds: {kinds:?}; it is feared more than trusted in {dreaded} of 40");
    assert!(
        all > 0 && most * 10 <= all * 6,
        "{most} of {all} are one kind"
    );
    assert!((1..20).contains(&dreaded), "feared in {dreaded} of 40");
}

/// Cruelty wins believers, but people who live in dread go sooner and strangers stay
/// away (`systems::migration`).
#[test]
fn a_cruel_god_has_a_smaller_village() {
    let residents = |runs: &[Lived]| -> usize {
        let then = runs.iter().filter_map(|r| r.then.as_ref());
        then.map(|m| m.residents).sum()
    };
    let (kind, cruel) = (residents(kind()), residents(cruel()));
    println!("{kind} residents with a kind player, {cruel} with a cruel one");
    assert!(cruel * 10 < kind * 9, "{cruel} against {kind}");
}

/// The deeds of both gods on the same days in a world that knows of none, to tell what
/// faith adds to the log from what the gods do to the village. Against a world with
/// the player's deeds alone it is more, for whom the rival feeds has more to log.
#[test]
fn faith_makes_the_log_of_a_century_at_most_a_quarter_longer() {
    let without = |run: &Lived, rival: bool| {
        let mut sim = Sim::found(run.land, run.seed).ordered();
        for (tick, _, command) in run.deeds.iter().filter(|d| rival || d.1 == God::You) {
            sim.advance(tick - sim.world().tick);
            sim.apply(*command);
        }
        sim.advance(run.years * YEAR - sim.world().tick);
        sim.world().events.len()
    };
    let runs = kind().chunks(kind().len().div_ceil(WORKERS));
    let (mut plain, mut unfed) = (0, 0);
    std::thread::scope(|s| {
        let halves = runs.map(|runs| {
            s.spawn(move || {
                let both = |r| (without(r, true), without(r, false));
                let all = runs.iter().map(both);
                all.fold((0, 0), |sum, n| (sum.0 + n.0, sum.1 + n.1))
            })
        });
        for half in halves.collect::<Vec<_>>() {
            let (one, other) = half.join().expect("lived");
            plain += one;
            unfed += other;
        }
    });
    let with: usize = kind().iter().map(|r| r.events).sum();
    println!("{with} events with faith, {plain} without, {unfed} without the rival's deeds");
    assert!(with * 4 <= plain * 5, "{with} against {plain}");
}
