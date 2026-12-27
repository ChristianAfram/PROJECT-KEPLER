//! Gates T1 to T5: people mean something to each other because of what happened
//! between them, and it changes what they do. The wording and the numbers are those
//! of `docs/GATES.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

use kepler_sim::clock::{DAY, MONTH, Tick, YEAR};
use kepler_sim::customs::Tradition;
use kepler_sim::events::{self, FeudEnd};
use kepler_sim::gods::{Beliefs, Feeling, God};
use kepler_sim::narrate;
use kepler_sim::road::Identity;
use kepler_sim::save::{Archive, RealmArchive, TRUNK};
use kepler_sim::stories::{FEWEST, LEAST_SPAN, MOST, Story, StoryKind, life_of, stories, ties_of};
use kepler_sim::ties::{Tie, TieKind, Ties};
use kepler_sim::{
    Bonds, Command, Event, EventId, EventKind, Homeland, PersonId, Realm, Roads, Sim, WithGods,
    World,
};

const SEEDS: std::ops::RangeInclusive<u64> = 1..=10;
const YEARS: i64 = 100;
/// How often the ties of a century are looked at.
const LOOK_EVERY: i64 = 5;
/// Years over which each decision is compared with that of strangers.
const COMPARED_YEARS: i64 = 40;
/// Runs at a time; the machine is shared.
const THREADS: usize = 2;
const MOVED_PERCENT: usize = 20;
const RUNS_THAT_INHERIT: usize = 20;
const STORIES: usize = 10;
/// Well under the third that is allowed.
const LOG_PERCENT: usize = 25;
#[cfg(target_os = "linux")]
const TIME_PERCENT: u64 = 130;

struct Century {
    land: Homeland,
    seed: u64,
    sim: Sim,
    /// What is wrong with a tie that was there on some day.
    wrong: Vec<String>,
    looked_at: usize,
    /// Who courted, loved or married at the end of some month and must not.
    unfit: BTreeSet<String>,
    couples: usize,
    /// Endings of feuds and homecomings that are told otherwise than they were.
    untrue: Vec<String>,
}

impl Century {
    fn at(&self) -> String {
        format!("{} seed {}", self.land, self.seed)
    }

    fn world(&self) -> &World {
        self.sim.world()
    }
}

fn ties(world: &World) -> &Ties {
    world.ties.as_ref().expect("founded with ties")
}

/// Every land and seed once, on a few threads, in order.
fn everywhere<T: Send>(live: impl Fn(Homeland, u64) -> T + Sync) -> Vec<T> {
    let of_land = |land: Homeland| SEEDS.map(move |seed| (land, seed));
    let to_do: Vec<_> = Homeland::ALL.into_iter().flat_map(of_land).collect();
    let to_do = Mutex::new(to_do.into_iter().enumerate());
    let next = || to_do.lock().expect("no run failed").next();
    let work = || {
        let mut lived = Vec::new();
        while let Some((n, (land, seed))) = next() {
            lived.push((n, live(land, seed)));
        }
        lived
    };
    let mut runs: Vec<(usize, T)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..THREADS).map(|_| s.spawn(work)).collect();
        let runs = threads.into_iter();
        runs.flat_map(|t| t.join().expect("lived")).collect()
    });
    runs.sort_by_key(|(n, _)| *n);
    runs.into_iter().map(|(_, run)| run).collect()
}

fn centuries() -> &'static [Century] {
    static RUNS: OnceLock<Vec<Century>> = OnceLock::new();
    RUNS.get_or_init(|| {
        everywhere(|land, seed| {
            let mut sim = Sim::found(land, seed).with_ties(Bonds::On);
            let (mut wrong, mut looked_at) = (Vec::new(), 0);
            let (mut unfit, mut couples, mut heard) = (BTreeSet::new(), 0, 0);
            let mut untrue = Vec::new();
            for month in 1..=YEARS * YEAR / MONTH {
                sim.advance(MONTH);
                let world = sim.world();
                couples += look_at_couples(world, heard, &mut unfit);
                let news = world.events.iter().skip(heard);
                untrue.extend(news.filter_map(|e| what_is_untrue(world, e)));
                heard = world.events.len();
                if month % (LOOK_EVERY * YEAR / MONTH) != 0 {
                    continue;
                }
                for tie in ties(world).all() {
                    looked_at += 1;
                    if let Err(what) = has_its_reason(world, tie) {
                        wrong.push(format!("{land} seed {seed}: {tie:?} {what}"));
                    }
                }
                if let Err(what) = feuds_are_sound(world) {
                    wrong.push(format!("{land} seed {seed}: {what}"));
                }
            }
            Century {
                land,
                seed,
                sim,
                wrong,
                looked_at,
                unfit,
                couples,
                untrue,
            }
        })
    })
}

/// Why these two may not court, love or marry at this time, if so.
fn too_near_or_too_young(world: &World, a: PersonId, b: PersonId, at: Tick) -> Option<String> {
    let ages = [a, b].map(|p| world.person(p).age(at));
    if ages.iter().any(|age| !(18..=45).contains(age)) {
        return Some(format!("are {ages:?}"));
    }
    let of = |p: PersonId| {
        let parents = |p: PersonId| [world.person(p).mother, world.person(p).father];
        let mut all = vec![p];
        all.extend(parents(p).into_iter().flatten());
        let grand: Vec<PersonId> = all[1..]
            .iter()
            .flat_map(|q| parents(*q))
            .flatten()
            .collect();
        all.extend(grand);
        all
    };
    let of_b = of(b);
    let kin = of(a).iter().any(|p| of_b.contains(p));
    kin.then(|| "are close kin".into())
}

/// All who court, love or are married now, and who came to love or married since
/// `heard`. What is wrong goes to `unfit`, how many there were comes back.
fn look_at_couples(world: &World, heard: usize, unfit: &mut BTreeSet<String>) -> usize {
    let mut seen = 0;
    let now = world.tick;
    let mut look = |what: &str, a: PersonId, b: PersonId, at: Tick, free: bool| {
        seen += 1;
        let elsewhere = free && [a, b].iter().any(|p| world.person(*p).partner.is_some());
        let wrong = if elsewhere {
            Some("are not free".into())
        } else {
            too_near_or_too_young(world, a, b, at)
        };
        if let Some(wrong) = wrong {
            let land = (world.homeland, world.seed);
            unfit.insert(format!("{land:?} {what}: {a} and {b} {wrong}"));
        }
    };
    for c in ties(world).courting() {
        look("courting", c.pair[0], c.pair[1], now, true);
        look("began to court", c.pair[0], c.pair[1], c.since, false);
    }
    for tie in ties(world).all() {
        // Husband and wife may grow old together.
        if tie.kind == TieKind::Love && world.person(tie.from).partner != Some(tie.to) {
            look("love", tie.from, tie.to, now, true);
        }
    }
    for event in world.events.iter().skip(heard) {
        let loves = matches!(event.kind, EventKind::FellInLove { .. });
        if !loves && event.kind != EventKind::Married {
            continue;
        }
        let [a, b] = event.people[..] else {
            panic!("{event:?}");
        };
        look("couple", a, b, event.tick, false);
        // Nor may anything they lived through before both were grown have led to it.
        // What kept one of them from somebody else brought these two no closer.
        let origins = [a, b].map(|p| world.person(p).origin);
        for cause in event.causes.iter().filter(|c| !origins.contains(c)) {
            let cause = world.events.get(*cause).expect("logged");
            let of_these = [a, b].iter().all(|p| cause.people.contains(p));
            let hostile = matches!(
                cause.kind,
                EventKind::FellOut | EventKind::FeudBegan { .. } | EventKind::FeudTakenUp { .. }
            );
            if of_these || !hostile {
                look("reason to be a couple", a, b, cause.tick, false);
            }
        }
    }
    // Who comes married came to it grown.
    for p in world.residents.iter().map(|p| world.person(*p)) {
        let age = p.age(now);
        if p.partner.is_some() && age < 18 {
            unfit.insert(format!("{} is married at {age}", p.name()));
        }
        for parent in [p.mother, p.father].into_iter().flatten() {
            let age = world.person(parent).age(p.born);
            if age < 18 {
                unfit.insert(format!(
                    "{} was a parent at {age}",
                    world.person(parent).name()
                ));
            }
        }
    }
    seen
}

/// What an ending of a feud or a homecoming of the last month claims and was not so.
fn what_is_untrue(world: &World, event: &Event) -> Option<String> {
    let causes = || event.causes.iter().filter_map(|c| world.events.get(*c));
    let wrong = match event.kind {
        EventKind::FeudEnded { by, .. } => {
            let [x, y] = event.people[..] else {
                panic!("{event:?}");
            };
            match by {
                FeudEnd::Marriage => {
                    let of = |head: PersonId, p: PersonId| {
                        let home = |p: PersonId| world.person(p).household;
                        head == p || are_kin(world, head, p) || home(head) == home(p)
                    };
                    let mut weddings = causes().filter(|c| c.kind == EventKind::Married);
                    let between = weddings.any(|w| {
                        let [a, b] = w.people[..] else { return false };
                        of(x, a) && of(y, b) || of(x, b) && of(y, a)
                    });
                    (!between).then_some("no wedding between these houses")
                }
                FeudEnd::HouseEnded => {
                    let after = event.tick + 1;
                    let gone = [x, y].into_iter().filter(|p| !lived_here(world, *p, after));
                    let left = |p: PersonId| {
                        let mut all = world.people.iter();
                        all.any(|q| {
                            let grown = q.age(event.tick) >= 14 && are_kin(world, p, q.id);
                            p != q.id && grown && lived_here(world, q.id, after)
                        })
                    };
                    let mut gone = gone.peekable();
                    let ended = gone.peek().is_some() && gone.any(|p| !left(p));
                    (!ended).then_some("somebody was left")
                }
                _ => None,
            }
        }
        EventKind::Returned { .. } => {
            // Another house may have left that day, whose land lies idle now.
            let own = |c: &&Event| c.household == event.household;
            let left = causes().filter(|c| matches!(c.kind, EventKind::Left { .. }));
            let mut left = left.filter(own);
            left.any(|l| l.tick >= event.tick)
                .then_some("called home as they left")
        }
        _ => None,
    };
    let at = || format!("{:?} seed {}", world.homeland, world.seed);
    wrong.map(|what| format!("{}: {what}: {}", at(), narrate::describe(world, event)))
}

#[test]
fn feuds_end_and_people_come_home_as_it_is_told() {
    let untrue: Vec<&String> = centuries().iter().flat_map(|run| &run.untrue).collect();
    let some = &untrue[..untrue.len().min(8)];
    assert!(untrue.is_empty(), "{}: {some:#?}", untrue.len());
}

/// The rule without exception: only two grown people of 18 to 45, free and no close
/// kin, court, love and marry, and nothing from before both were grown leads to it.
#[test]
fn only_grown_and_free_people_court_love_and_marry() {
    let couples: usize = centuries().iter().map(|run| run.couples).sum();
    let unfit: Vec<&String> = centuries().iter().flat_map(|run| &run.unfit).collect();
    println!("{couples} looks at a couple");
    assert!(couples > 10_000, "{couples}");
    let some = &unfit[..unfit.len().min(8)];
    assert!(unfit.is_empty(), "{}: {some:#?}", unfit.len());
}

/// Whether somebody lived in the village at this time, read from the log.
fn lived_here(world: &World, person: PersonId, at: Tick) -> bool {
    let mut here = world.person(person).origin == EventId(0);
    for event in world.events.history(person) {
        let event = world.events.get(*event).expect("logged");
        if event.tick > at {
            break;
        }
        match event.kind {
            EventKind::Born | EventKind::Arrived { .. } | EventKind::Returned { .. } => here = true,
            // Who goes or dies that day was still here on it.
            EventKind::Left { .. } | EventKind::Died { .. } if event.tick < at => here = false,
            _ => {}
        }
    }
    here
}

/// The first event back along the causes that has none, if any chain ends in the
/// weather, a command or the founding.
fn ends_in_an_origin(world: &World, event: EventId) -> bool {
    let chain = world.events.chain_to_origin(event);
    let last = chain.and_then(|c| world.events.get(*c.last()?));
    last.is_some_and(|e| e.kind.is_outside_force() || e.kind == EventKind::Founding)
}

fn has_its_reason(world: &World, tie: &Tie) -> Result<(), String> {
    let why = world.events.get(tie.why).ok_or("cites nothing")?;
    for event in [tie.why, tie.met] {
        if !ends_in_an_origin(world, event) {
            return Err(format!("{event} has no origin"));
        }
        let tick = world.events.get(event).ok_or("cites nothing")?.tick;
        for person in [tie.from, tie.to] {
            if !lived_here(world, person, tick) {
                return Err(format!("{person} was not here at {event}"));
            }
        }
    }
    let names = |k: &EventKind| match tie.kind {
        TieKind::Friend => *k == EventKind::Befriended,
        TieKind::Love => matches!(k, EventKind::FellInLove { .. }),
        TieKind::Grudge => matches!(k, EventKind::FellOut | EventKind::FeudTakenUp { .. }),
        TieKind::Kin | TieKind::Known => true,
    };
    if !names(&why.kind) {
        return Err(format!("is not named by {:?}", why.kind));
    }
    let named = matches!(tie.kind, TieKind::Friend | TieKind::Love | TieKind::Grudge);
    if named && !(why.people.contains(&tie.from) && why.people.contains(&tie.to)) {
        return Err(format!("is not about {:?}", why.people));
    }
    Ok(())
}

/// Whether every open feud is between two people who live here and are no children, and
/// no house has more than one.
fn feuds_are_sound(world: &World) -> Result<(), String> {
    let mut homes = BTreeSet::new();
    for feud in ties(world).feuds.iter().filter(|f| f.is_open()) {
        for head in feud.heads.map(|h| world.person(h)) {
            if !head.is_resident() || head.age(world.tick) < 14 {
                return Err(format!("{} carries {feud:?}", head.name()));
            }
            if !homes.insert(head.household) {
                return Err(format!("{} has a second feud: {feud:?}", head.household));
            }
        }
    }
    Ok(())
}

/// Whether an event that names a feeling cites something between these two, or that
/// one of them did to somebody close to the other.
fn cites_what_was_between(world: &World, event: &Event) -> bool {
    let [one, other] = event.people[..] else {
        return false;
    };
    let mut causes = event.causes.iter().filter_map(|c| world.events.get(*c));
    match event.kind {
        EventKind::FellOut => causes.any(|c| c.people.contains(&other)),
        EventKind::FeudBegan { .. } => {
            causes.any(|c| c.kind == EventKind::FellOut && c.people == [one, other])
        }
        EventKind::FeudTakenUp { .. } => causes.any(|c| {
            matches!(
                c.kind,
                EventKind::FeudBegan { .. } | EventKind::FeudTakenUp { .. }
            )
        }),
        _ => {
            let here = |p| causes.clone().all(|c| lived_here(world, p, c.tick));
            here(one) && here(other)
        }
    }
}

#[test]
fn t1_ties_have_causes() {
    let (mut looked_at, mut named) = (0, 0);
    for run in centuries() {
        assert!(run.wrong.is_empty(), "{}", run.wrong[..].join("\n"));
        looked_at += run.looked_at;
        let world = run.world();
        for e in world.events.iter() {
            // What brought two people close is no reason that both of them left.
            if matches!(e.kind, EventKind::Left { .. }) {
                let mut causes = e.causes.iter().filter_map(|c| world.events.get(*c));
                let built = causes.any(|c| matches!(c.kind, EventKind::WorkFinished { .. }));
                assert!(
                    !built,
                    "{}: {} {:?} of {:?}",
                    run.at(),
                    e.id,
                    e.kind,
                    e.causes
                );
            }
            if !matches!(
                e.kind,
                EventKind::Befriended
                    | EventKind::FellInLove { .. }
                    | EventKind::FellOut
                    | EventKind::FeudBegan { .. }
                    | EventKind::FeudTakenUp { .. }
            ) {
                continue;
            }
            named += 1;
            let what = format!("{}: {} {:?} of {:?}", run.at(), e.id, e.kind, e.causes);
            assert!(cites_what_was_between(world, e), "{what}");
            assert!(ends_in_an_origin(world, e.id), "{what}");
        }
        assert_eq!(world.audit(), Vec::<String>::new(), "{}", run.at());
    }
    println!("{looked_at} ties looked at, {named} events that name one");
}

/// How often strangers in the same place would have done something else.
#[derive(Clone, Copy, Debug, Default)]
struct Moved {
    cases: usize,
    differ: usize,
    /// Of those that differ: strangers would have done nothing of the kind.
    not_at_all: usize,
    /// Of those that differ: the tie points the way the decision went, and for a
    /// wedding the log says that a tie decided it.
    as_felt: usize,
}

impl Moved {
    fn count(&mut self, theirs: Option<&Event>, event: &Event, as_felt: bool) {
        let differs = theirs.is_none_or(|e| e.people != event.people);
        self.cases += 1;
        self.not_at_all += usize::from(theirs.is_none());
        self.differ += usize::from(differs);
        self.as_felt += usize::from(differs && as_felt);
    }

    fn add(&mut self, other: Self) {
        self.cases += other.cases;
        self.differ += other.differ;
        self.not_at_all += other.not_at_all;
        self.as_felt += other.as_felt;
    }
}

/// Weddings, food in need, ideas: each month is lived twice, once by the people as
/// they are and once had they all just met, and what they decide is compared.
fn compared(land: Homeland, seed: u64) -> [Moved; 4] {
    let mut sim = Sim::found(land, seed).with_ties(Bonds::On);
    let [mut weddings, mut meals, mut doors, mut ideas] = [Moved::default(); 4];
    for _ in 0..COMPARED_YEARS * YEAR / MONTH {
        let mut strangers = sim.as_strangers();
        let before = sim.clone();
        let from = sim.world().events.len();
        sim.advance(MONTH);
        strangers.advance(MONTH);
        let felt = ties(before.world());
        let both = |a: PersonId, b: PersonId| felt.warmth(a, b) + felt.warmth(b, a);
        let new = |s: &Sim| -> Vec<Event> { s.world().events.iter().skip(from).cloned().collect() };
        let (as_is, had_they_met) = (new(&sim), new(&strangers));
        for event in &as_is {
            match event.kind {
                EventKind::Married => {
                    let [a, b] = event.people[..] else { continue };
                    let theirs = had_they_met.iter().find(|e| {
                        e.kind == EventKind::Married && e.people.iter().any(|p| [a, b].contains(p))
                    });
                    let other = theirs.map_or(0, |e| both(e.people[0], e.people[1]));
                    // Chance falls differently too once anything else does. What a
                    // wedding cites beyond how the two came to be here is a tie.
                    let origins = [a, b].map(|p| sim.world().person(p).origin);
                    let decided = event.causes.iter().any(|c| !origins.contains(c));
                    weddings.count(theirs, event, decided && both(a, b) > other);
                }
                EventKind::FoodShared { .. } => {
                    let [giver, asker] = event.people[..] else {
                        continue;
                    };
                    let theirs = had_they_met.iter().find(|e| {
                        matches!(e.kind, EventKind::FoodShared { .. })
                            && e.people.get(1) == Some(&asker)
                    });
                    let house = |w: &World, p: PersonId| w.person(p).household;
                    let w = before.world();
                    let warmest = |giver: PersonId| {
                        let (one, other) = (house(w, giver), house(w, asker));
                        let ties = felt.all().iter().filter(|t| {
                            let ends = [house(w, t.from), house(w, t.to)];
                            ends == [one, other] || ends == [other, one]
                        });
                        ties.map(|t| t.warmth).max().unwrap_or(0)
                    };
                    let other = theirs.map_or(0, |e| warmest(e.people[0]));
                    meals.count(theirs, event, warmest(giver) > other);
                    // Strangers seldom share at all, so also: at whose door they
                    // would have asked first.
                    let asked = |e: &&Event| {
                        let answer = matches!(
                            e.kind,
                            EventKind::FoodShared { .. } | EventKind::FoodRefused
                        );
                        answer && e.people.get(1) == Some(&asker)
                    };
                    let theirs = had_they_met.iter().find(asked);
                    let other = theirs.map_or(0, |e| warmest(e.people[0]));
                    doors.count(theirs, event, warmest(giver) > other);
                }
                EventKind::IdeaCame { .. } => {
                    let theirs = had_they_met.iter().find(|e| e.kind == event.kind);
                    let behind = |p: PersonId| -> i32 {
                        let ties = felt.all().iter().filter(|t| t.to == p);
                        ties.map(|t| t.warmth).sum()
                    };
                    let other = theirs.map_or(0, |e| behind(e.people[0]));
                    ideas.count(theirs, event, behind(event.people[0]) > other);
                }
                _ => {}
            }
        }
    }
    [weddings, meals, doors, ideas]
}

#[test]
fn t2_they_matter() {
    let mut sum = [Moved::default(); 4];
    for run in everywhere(compared) {
        for (sum, run) in sum.iter_mut().zip(run) {
            sum.add(run);
        }
    }
    let mut wrong = Vec::new();
    for (what, moved) in ["weddings", "food shared", "doors", "ideas"]
        .into_iter()
        .zip(sum)
    {
        println!("{what}: {moved:?}");
        // Only what went the way of a tie counts.
        if moved.as_felt * 100 < MOVED_PERCENT * moved.cases {
            wrong.push(format!("{what}: {moved:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn strangers_keep_the_temper_they_were_born_with() {
    let mut sim = Sim::found(Homeland::Valley, 1).with_ties(Bonds::On);
    sim.advance_years(3);
    let strangers = sim.as_strangers();
    let (known, met) = (ties(sim.world()), ties(strangers.world()));
    assert!(!known.all().is_empty() && met.all().is_empty());
    let mut people = sim.world().people.iter();
    assert!(people.all(|p| known.nature(p.id) == met.nature(p.id)));
}

#[test]
fn t3_feuds_are_inherited_and_end() {
    let (mut inherit, mut begun, mut ended) = (0, 0, 0);
    let mut ways = [0; 6];
    for run in centuries() {
        let world = run.world();
        let dead = |p: PersonId, by: Tick| {
            let log = world.events.history(p).iter();
            let mut log = log.filter_map(|e| world.events.get(*e));
            log.any(|e| matches!(e.kind, EventKind::Died { .. }) && e.tick < by)
        };
        let mut outlived = 0;
        for feud in &ties(world).feuds {
            begun += 1;
            let end = feud.ended.map(|e| world.events.get(e).expect("logged"));
            let last_day = end.map_or(world.tick, |e| e.tick);
            // Dead, not only gone or out of the feud.
            outlived += usize::from(feud.first.iter().all(|p| dead(*p, last_day)));
            if let Some(end) = end {
                ended += 1;
                let EventKind::FeudEnded { by, .. } = end.kind else {
                    panic!("{}: {end:?}", run.at());
                };
                ways[by as usize] += 1;
                let mut causes = end.causes.iter().filter_map(|c| world.events.get(*c));
                let fits = |k: &EventKind| match by {
                    FeudEnd::Marriage => *k == EventKind::Married,
                    FeudEnd::Hardship => {
                        matches!(k, EventKind::HouseholdShort { .. } | EventKind::HouseBurned)
                    }
                    FeudEnd::Gift => matches!(
                        k,
                        EventKind::FoodShared { .. } | EventKind::Sheltered | EventKind::TakenIn
                    ),
                    FeudEnd::HouseEnded | FeudEnd::NotTakenUp => {
                        matches!(k, EventKind::Died { .. } | EventKind::Left { .. })
                    }
                    FeudEnd::Forgiven => matches!(k, EventKind::Answered { yes: true, .. }),
                    FeudEnd::LetGo => matches!(k, EventKind::Married | EventKind::TakenIn),
                };
                assert!(causes.any(|c| fits(&c.kind)), "{}: {end:?}", run.at());
                assert!(end.causes.contains(&feud.latest), "{}: {end:?}", run.at());
            }
        }
        inherit += usize::from(outlived > 0);
        println!(
            "{}: {} feuds, {outlived} outlived who began them, {} events in the log",
            run.at(),
            ties(world).feuds.len(),
            world.events.len()
        );
    }
    println!(
        "{inherit} of 40 runs; {ended} of {begun} feuds ended: by marriage, hardship, gift, \
         the end of a house, not taken up, let go {ways:?}"
    );
    assert!(inherit >= RUNS_THAT_INHERIT, "in {inherit} runs");
    assert!(ended * 2 >= begun, "{ended} of {begun} ended");
}

/// Whether an event names somebody of the story, or their house.
fn names(world: &World, story: &Story, id: EventId) -> bool {
    let event = world.events.get(id).expect("logged");
    let at_home = |p: &PersonId| event.household == Some(world.person(*p).household);
    let mut people = story.people.iter();
    people.any(|p| event.people.contains(p) || at_home(p))
}

/// The most events of a story that hang together: each is the cause of another of
/// them, or comes of one.
fn linked(world: &World, story: &Story) -> usize {
    let causes = |e: EventId| &world.events.get(e).expect("logged").causes;
    let mut group: Vec<EventId> = story.events.clone();
    // Whatever is linked takes the group of the older one, until nothing changes.
    for _ in &story.events {
        for (n, e) in story.events.iter().enumerate() {
            for (m, other) in story.events.iter().enumerate() {
                if causes(*other).contains(e) {
                    let oldest = group[n].min(group[m]);
                    (group[n], group[m]) = (oldest, oldest);
                }
            }
        }
    }
    let size = |of: &EventId| group.iter().filter(|g| *g == of).count();
    group.iter().map(size).max().unwrap_or(0)
}

/// The log may grow by a third. How often the village goes hungry moves it by as
/// much from run to run, so what is counted is what ties themselves write.
#[test]
fn t5_ties_leave_room_in_the_log() {
    let mut most = (0, String::new());
    for run in centuries() {
        let log = &run.world().events;
        let of_ties = |e: &&Event| {
            matches!(
                e.kind,
                EventKind::FoodShared { .. }
                    | EventKind::FoodRefused
                    | EventKind::Sheltered
                    | EventKind::Befriended
                    | EventKind::FellInLove { .. }
                    | EventKind::FellOut
                    | EventKind::FeudBegan { .. }
                    | EventKind::FeudTakenUp { .. }
                    | EventKind::FeudEnded { .. }
                    | EventKind::IdeaPassedOver { .. }
            )
        };
        let theirs = log.iter().filter(of_ties).count();
        most = most.max((theirs * 100 / (log.len() - theirs), run.at()));
    }
    println!("at most {} % more, in {}", most.0, most.1);
    assert!(most.0 <= LOG_PERCENT, "{} % in {}", most.0, most.1);
}

/// Time the processor has spent on this thread, hundredths of a second. A busy machine
/// makes it wait longer, but not work more.
#[cfg(target_os = "linux")]
fn worked() -> u64 {
    let stat = std::fs::read_to_string("/proc/thread-self/stat").expect("Linux has it");
    // The name before it may hold anything, so count from its closing bracket.
    let (_, stat) = stat.rsplit_once(')').expect("a name in brackets");
    let user = stat.split_whitespace().nth(11).expect("user time");
    user.parse().expect("a number")
}

/// A century in each land with ties and one without. They take turns, so that what
/// slows the processor slows both.
#[cfg(target_os = "linux")]
#[test]
fn t5_a_century_with_ties_takes_little_longer() {
    let mut took = [0; 2];
    for land in Homeland::ALL {
        let mut sims = [Bonds::Off, Bonds::On].map(|b| Sim::found(land, 1).with_ties(b));
        for _ in 0..YEARS / 2 {
            for (sim, took) in sims.iter_mut().zip(&mut took) {
                let before = worked();
                sim.advance_years(2);
                *took += worked() - before;
            }
        }
    }
    let [without, with] = took;
    println!("{with} hundredths of a second with ties, {without} without");
    assert!(with * 100 <= TIME_PERCENT * without, "{with} to {without}");
}

#[test]
fn t4_every_world_tells_stories() {
    let mut fewest = usize::MAX;
    // How many there are of each kind, and in how many worlds.
    let mut kinds: BTreeMap<StoryKind, (usize, usize)> = BTreeMap::new();
    let mut in_each = Vec::new();
    for run in centuries() {
        let world = run.world();
        let told = stories(world);
        fewest = fewest.min(told.len());
        in_each.push(told.len());
        let of_world: BTreeSet<StoryKind> = told.iter().map(|s| s.kind).collect();
        for kind in of_world {
            let of_kind = told.iter().filter(|s| s.kind == kind).count();
            let (all, worlds) = kinds.entry(kind).or_default();
            *all += of_kind;
            *worlds += 1;
        }
        assert!(told.len() >= STORIES, "{}: {}", run.at(), told.len());
        let mut used = BTreeSet::new();
        for story in &told {
            let what = format!("{}: {story:?}", run.at());
            assert!((FEWEST..=MOST).contains(&story.events.len()), "{what}");
            assert!(story.until - story.from >= LEAST_SPAN, "{what}");
            let about_them = story.events.iter().filter(|e| names(world, story, **e));
            assert!(about_them.count() >= FEWEST, "{what}");
            // All of it, and so the turn, and nothing that merely names them.
            assert_eq!(linked(world, story), story.events.len(), "{what}");
            let kind = |id: EventId| &world.events.get(id).expect("logged").kind;
            // Help that is only given again, or refused again, took no turn. It takes
            // one if the other gives, a door shuts or opens, or something comes of it.
            if story.kind == StoryKind::Help {
                let of_two = |e: &EventId| {
                    let help = matches!(
                        kind(*e),
                        EventKind::FoodShared { .. } | EventKind::Sheltered
                    );
                    let event = world.events.get(*e).expect("logged");
                    (help || event.kind == EventKind::FoodRefused).then_some((help, &event.people))
                };
                let deeds: Vec<_> = story.events.iter().filter_map(of_two).collect();
                let of_help = of_two(&story.turn).is_none() && {
                    let turn = world.events.get(story.turn).expect("logged");
                    let told = |c: &&EventId| story.events.contains(c);
                    let mut causes = turn.causes.iter().filter(told);
                    causes.any(|c| of_two(c).is_some())
                };
                assert!(of_help || deeds.iter().any(|d| *d != deeds[0]), "{what}");
            }
            let turn = story.events.iter().position(|e| *e == story.turn);
            assert!(turn.is_some_and(|n| n > 0), "{what}");
            assert!((3..=6).contains(&story.told.len()), "{what}");
            for event in &story.events {
                assert!(used.insert(*event), "{event} is told twice: {what}");
                let approximate = world.events.get(*event).is_some_and(|e| e.approximate);
                assert!(!approximate, "{event} in {what}");
            }
            for sentence in &story.told {
                assert!(story.events.contains(&sentence.event), "{what}");
            }
        }
        // The viewer asks for anybody, alive or not.
        for person in world.people.iter().step_by(97) {
            assert!(!life_of(world, person.id).is_empty(), "{}", run.at());
            for felt in ties_of(world, person.id) {
                assert_eq!(felt.tie.from, person.id);
            }
        }
    }
    in_each.sort_unstable();
    let median = in_each[in_each.len() / 2];
    println!("at least {fewest} stories in every world, median {median}: {kinds:?}");
}

#[test]
fn without_ties_the_world_is_as_it_was() {
    let mut plain = Sim::found(Homeland::Valley, 1);
    let mut off = Sim::found(Homeland::Valley, 1).with_ties(Bonds::Off);
    plain.advance_years(5);
    off.advance_years(5);
    assert_eq!(plain.hash(), off.hash());
    assert!(plain.world().ties.is_none());
    let named = |e: &Event| matches!(e.kind, EventKind::Befriended | EventKind::FoodShared { .. });
    assert!(!plain.world().events.iter().any(named));
}

#[test]
fn ties_survive_saving_with_and_without_gods() {
    for gods in [WithGods::Off, WithGods::On] {
        let founded = Sim::found_among(Homeland::Woods, 3, Tradition::Living, gods);
        let mut sim = founded.with_ties(Bonds::On);
        let mut twin = sim.clone();
        sim.advance_years(12);
        twin.advance_years(12);
        assert_eq!(sim.hash(), twin.hash());
        let bytes = Archive::new(sim.clone()).to_bytes();
        let mut loaded = Archive::from_bytes(&bytes).expect("loaded");
        let mut again = loaded.sim(TRUNK).expect("the trunk");
        assert_eq!(again, sim);
        // The past is lived again with ties and gods as they were chosen.
        let past = loaded.branch(TRUNK, "past", Some(5 * YEAR));
        past.expect("the same past");
        again.advance_years(3);
        sim.advance_years(3);
        assert_eq!(again.hash(), sim.hash());
        assert_eq!(sim.world().audit(), Vec::<String>::new());
    }
}

/// Also at an hour at which somebody has just died or left.
#[test]
fn every_world_that_was_lived_can_be_loaded() {
    let run = |land: Homeland| {
        let mut sim = Sim::found(land, 6).with_ties(Bonds::On);
        for _ in 0..100 {
            sim.advance(170 * DAY + 7 * DAY / 24);
            let bytes = Archive::new(sim.clone()).to_bytes();
            let loaded = Archive::from_bytes(&bytes).and_then(|a| a.sim(TRUNK));
            let at = sim.world().tick;
            assert!(loaded.is_ok_and(|l| l == sim), "{land} at {at}");
        }
    };
    std::thread::scope(|s| {
        for lands in Homeland::ALL.chunks(2) {
            s.spawn(move || lands.iter().for_each(|l| run(*l)));
        }
    });
}

#[test]
fn a_realm_with_ties_and_gods_is_the_same_on_threads_and_through_a_save() {
    let founded = Realm::found_among(5, Tradition::Living, Roads::Open, WithGods::On);
    let founded = founded.with_ties(Bonds::On);
    let (mut one, mut two) = (founded.clone(), founded);
    one.advance_on(1, 9 * YEAR);
    two.advance_on(2, 9 * YEAR);
    assert_eq!(one.hash(), two.hash());
    let bytes = RealmArchive::new(two).to_bytes();
    let loaded = RealmArchive::from_bytes(&bytes).expect("loaded");
    let mut two = loaded.sim(TRUNK).expect("the trunk");
    assert!(one == two);
    one.advance_years(1);
    two.advance_years(1);
    assert_eq!(one.hash(), two.hash());
    assert_eq!(one.audit(), Vec::<String>::new());
}

/// Somebody, their parents and their grandparents, whatever land each is from. Asked
/// of the register of the land where each was born.
fn forebears(realm: &Realm, who: Identity) -> Vec<Identity> {
    let mut all = vec![who];
    let mut last = vec![who];
    for _ in 0..2 {
        let parents = last.iter().flat_map(|p| {
            let person = realm.land(p.land).person(p.id);
            let parents = [person.mother, person.father].into_iter().flatten();
            parents.map(|q| realm.identity(p.land, q))
        });
        last = parents.collect();
        all.extend(&last);
    }
    all
}

/// Two centuries in four lands with roads between them.
struct Far {
    realm: Realm,
    /// Of those who came over a road, how many had kin here, and who of them had no tie.
    met: usize,
    unknown: Vec<String>,
}

fn far() -> &'static [Far] {
    static RUNS: OnceLock<Vec<Far>> = OnceLock::new();
    RUNS.get_or_init(|| {
        std::thread::scope(|s| {
            let runs = [1, 2].map(|seed| s.spawn(move || travel(seed)));
            runs.map(|r| r.join().expect("lived")).into()
        })
    })
}

fn travel(seed: u64) -> Far {
    let realm = Realm::found(seed, Tradition::Living, Roads::Open);
    let mut realm = realm.with_ties(Bonds::On);
    let mut heard = [0; 4];
    let (mut met, mut unknown) = (0, Vec::new());
    for _ in 0..200 * 12 {
        realm.advance(MONTH);
        for (world, heard) in realm.lands().iter().zip(&mut heard) {
            // Who came today is heard of tomorrow.
            let events = world.events.iter().skip(*heard);
            let events = events.take_while(|e| e.tick + DAY <= world.tick);
            *heard += events.clone().count();
            let settled = events.filter(|e| matches!(e.kind, EventKind::Settled { .. }));
            for one in settled.flat_map(|e| &e.people) {
                let is_here = world.person(*one).is_resident();
                for other in world.residents.iter().filter(|r| *r != one && is_here) {
                    if are_kin(world, *one, *other) {
                        met += 1;
                        if ties(world).get(*one, *other).is_none() {
                            let at = (world.homeland, world.tick);
                            unknown.push(format!("{one} and {other} at {at:?}"));
                        }
                    }
                }
            }
        }
    }
    Far {
        realm,
        met,
        unknown,
    }
}

/// Parent and child, brothers and sisters, or a couple.
fn are_kin(world: &World, a: PersonId, b: PersonId) -> bool {
    let of = |p: PersonId| [world.person(p).mother, world.person(p).father];
    let shared = |n: usize| of(a)[n].is_some() && of(a)[n] == of(b)[n];
    of(a).contains(&Some(b))
        || of(b).contains(&Some(a))
        || shared(0)
        || shared(1)
        || world.person(a).partner == Some(b)
}

/// Whoever follows kin over a road is known to be theirs.
#[test]
fn kin_who_come_later_find_each_other() {
    for run in far() {
        println!("{} who came and had kin here", run.met);
        assert!(run.met > 100, "{}", run.met);
        let some = &run.unknown[..run.unknown.len().min(5)];
        assert!(some.is_empty(), "{}: {some:?}", run.unknown.len());
    }
}

#[test]
fn no_close_kin_ever_love_or_marry() {
    let (mut couples, mut travelled, mut wrong) = (0, 0, Vec::new());
    for Far { realm, .. } in far() {
        for world in realm.lands() {
            let land = world.homeland;
            for event in world.events.iter() {
                if !matches!(
                    event.kind,
                    EventKind::Married | EventKind::FellInLove { .. }
                ) {
                    continue;
                }
                let [a, b] = event.people[..] else {
                    panic!("{event:?}");
                };
                let [a, b] = [a, b].map(|p| realm.identity(land, p));
                couples += 1;
                travelled += usize::from(a.land != land || b.land != land);
                let of_b = forebears(realm, b);
                if forebears(realm, a).iter().any(|p| of_b.contains(p)) {
                    wrong.push(format!("{land} {:?} of {a} and {b}", event.kind));
                }
            }
        }
    }
    println!("{couples} couples, {travelled} with somebody from another land");
    assert!(couples > 1000 && travelled > 20, "{couples}, {travelled}");
    let some = &wrong[..wrong.len().min(5)];
    assert!(wrong.is_empty(), "{}: {}", wrong.len(), some.join("\n"));
}

#[test]
fn people_bring_their_nature_over_the_roads() {
    let mut realm = Realm::found(2, Tradition::Living, Roads::Open).with_ties(Bonds::On);
    realm.advance_years(25);
    for land in realm.lands() {
        assert_eq!(land.audit(), Vec::<String>::new(), "{}", land.homeland);
        for person in &land.people {
            assert!(ties(land).nature(person.id).traits().count() <= 4);
        }
    }
}

/// `new --seed 3 --land woods`, `run --days 40`, `do gift-grain 5`, `run --days 25`
/// by version 1.1.
#[test]
fn a_save_from_before_ties_has_none() {
    let old = include_bytes!("data/woods.v7");
    let archive = Archive::from_bytes(old).expect("an older save loads");
    let mut loaded = archive.sim(TRUNK).expect("the trunk");
    let mut then = Sim::found(Homeland::Woods, 3);
    then.advance_days(40);
    then.apply(Command::GiftGrain { tons: 5 });
    then.advance_days(25);
    assert_eq!(loaded.hash(), then.hash());
    loaded.advance_years(1);
    then.advance_years(1);
    assert_eq!(loaded.hash(), then.hash());
    assert!(loaded.world().ties.is_none());
}

/// What a land holds of its gods, as version 1.2 itself said of these two files: the
/// favour and the believers of either god, the sums of all trust, fear, ids of reasons
/// and ids (from 1) of losses, and how many events there are.
type Said = ([i64; 2], [usize; 2], [i64; 4], usize);

fn sums<'a>(held: impl Iterator<Item = &'a Beliefs>) -> [i64; 4] {
    let id = |far: events::Far| i64::from(far.event.0);
    held.flatten().fold([0; 4], |sum, faith| {
        let losses = Feeling::ALL.map(|f| [faith.lost(f), faith.ended(f)]);
        let losses = losses.into_iter().flatten().flatten().map(|l| id(l) + 1);
        [
            sum[0] + i64::from(faith.trust),
            sum[1] + i64::from(faith.fear),
            sum[2] + faith.reasons().map(id).sum::<i64>(),
            sum[3] + losses.sum::<i64>(),
        ]
    })
}

fn said(world: &World) -> Said {
    let gods = world.gods.as_ref().expect("gods");
    (
        God::ALL.map(|god| gods.of(god).held()),
        God::ALL.map(|god| gods.believers(god)),
        sums(gods.faith.values()),
        world.events.len(),
    )
}

/// `new --seed 3 --land woods --gods on`, `run --days 40`, `do gift-grain 5`,
/// `run --days 25` by version 1.2, whose rival had other rules and whose log tells of
/// a price apart from the deed. So it is not lived again, but lives on.
#[test]
fn a_save_with_gods_from_before_ties_keeps_its_gods() {
    let old = include_bytes!("data/woods.v8");
    assert_eq!(old[8..12], 8_u32.to_le_bytes());
    let archive = Archive::from_bytes(old).expect("an older save loads");
    let mut loaded = archive.sim(TRUNK).expect("the trunk");
    let then = ([300, 147], [76, 129], [115_253, 29_228, 6_302, 4_240], 21);
    assert_eq!(said(loaded.world()), then);
    assert_eq!(loaded.world().tick, 65 * DAY);
    assert!(loaded.world().ties.is_none());
    // The price of the gift was paid once.
    assert_eq!(loaded.world().audit(), Vec::<String>::new());
    let again = Archive::from_bytes(&archive.to_bytes()).expect("a newer save");
    assert_eq!(again, archive);
    loaded.advance_years(2);
    assert_eq!(loaded.world().audit(), Vec::<String>::new());
}

/// `new --seed 4 --land all --gods on`, `run --days 780` by the same version. A family
/// is on the road, and what they believe with them.
#[test]
fn a_realm_with_gods_from_before_ties_keeps_the_faith_of_travellers() {
    let old = include_bytes!("data/realm.v8");
    assert_eq!(old[8..12], 8_u32.to_le_bytes());
    let archive = RealmArchive::from_bytes(old).expect("an older save loads");
    let mut loaded = archive.sim(TRUNK).expect("the trunk");
    let then: [Said; 4] = [
        (
            [518, 174],
            [56, 185],
            [161_462, 26_972, 70_607, 46_560],
            133,
        ),
        (
            [494, 159],
            [63, 193],
            [169_992, 28_025, 56_570, 36_922],
            102,
        ),
        ([482, 132], [51, 156], [133_384, 22_995, 41_355, 26_125], 98),
        (
            [497, 154],
            [56, 181],
            [151_816, 28_802, 77_050, 47_459],
            134,
        ),
    ];
    let lands: Vec<Said> = loaded.lands().iter().map(said).collect();
    assert_eq!(lands, then);
    let road = loaded.road();
    let travellers = road.people().filter_map(|t| loaded.beliefs_on_road(t.who));
    let travellers: Vec<&Beliefs> = travellers.collect();
    assert_eq!(travellers.len(), 5);
    assert_eq!(sums(travellers.into_iter()), [4_578, 581, 2_110, 1_394]);
    let again = RealmArchive::from_bytes(&archive.to_bytes()).expect("a newer save");
    assert!(again == archive);
    loaded.advance_years(2);
    for world in loaded.lands() {
        assert_eq!(world.audit(), Vec::<String>::new(), "{}", world.homeland);
    }
}
