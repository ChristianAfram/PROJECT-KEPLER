//! Gate L3: four lands in one world lose nothing on the road, and the road
//! matters. The wording and the numbers are those of `docs/GATES.md`.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use kepler_sim::clock::{DAY, MONTH, Tick, YEAR};
use kepler_sim::events::DeathReason;
use kepler_sim::ledger::{Account, Book, Food, Money, RoadFood, RoadMoney, Role};
use kepler_sim::realm::{Found, land_seed};
use kepler_sim::road::{Identity, Load, Traveller, longest_way, way};
use kepler_sim::save::{RealmArchive, TRUNK};
use kepler_sim::{
    Bonds, Command, EventId, EventKind, Far, Homeland, PersonId, Realm, Roads, Sim, Tradition,
    World,
};

use common::{BOTH, Gated};

const SEEDS: std::ops::RangeInclusive<u64> = 1..=10;
const YEARS: i64 = 50;
const LEAST_CARAVANS: usize = 50;

/// One seed with roads open, watched every day, and with roads closed.
struct Pair {
    seed: u64,
    open: Realm,
    closed: Realm,
    company: [usize; 4],
}

fn pairs() -> &'static [Pair] {
    static RUNS: OnceLock<Vec<Pair>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let seeds: Vec<u64> = SEEDS.collect();
        let next = AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut pairs: Vec<Pair> = std::thread::scope(|s| {
            let work = || {
                let mut done = Vec::new();
                while let Some(&seed) = seeds.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut closed = Realm::found(seed, Tradition::Living, Roads::Closed).gated();
                    closed.advance_years(YEARS);
                    let (open, company) = watched(seed);
                    done.push(Pair {
                        seed,
                        open,
                        closed,
                        company,
                    });
                }
                done
            };
            let handles: Vec<_> = (0..workers).map(|_| s.spawn(work)).collect();
            let done = handles.into_iter();
            done.flat_map(|h| h.join().expect("a realm panicked (see above)"))
                .collect()
        });
        pairs.sort_by_key(|p| p.seed);
        pairs
    })
}

// ---- 1. nothing is lost ----------------------------------------------------

/// What an account book says went in and came out, without what it now holds.
fn made_and_gone<A: Account>(book: &Book<A>) -> (i64, i64) {
    let sum = |role: Role| -> i64 {
        let of_role = A::FIXED.iter().filter(|a| a.role() == role);
        of_role.map(|a| book.volume(*a)).sum()
    };
    (sum(Role::Source), sum(Role::Sink))
}

/// Recounts food, money and people every day against the founding.
struct Watch {
    seed: u64,
    food: i64,
    money: i64,
    people: i64,
    /// Events of each land already counted.
    seen: [usize; 4],
}

fn count_people(realm: &Realm) -> i64 {
    let in_lands = |w: &World| {
        let alive = w.people.iter().filter(|p| p.is_alive()).count() as i64;
        alive + w.census.hinterland_pool()
    };
    realm.lands().iter().map(in_lands).sum::<i64>() + realm.road().people().count() as i64
}

impl Watch {
    fn new(seed: u64, realm: &Realm) -> Self {
        let sum = |f: fn(&World) -> i64| realm.lands().iter().map(f).sum();
        Self {
            seed,
            food: sum(|w| w.food.in_stock()),
            money: sum(|w| w.money.in_stock()),
            people: count_people(realm),
            seen: [0; 4],
        }
    }

    fn check(&mut self, realm: &Realm) {
        let when = format!("seed {} day {}", self.seed, realm.tick() / DAY);
        let (lands, road) = (realm.lands(), realm.road());

        // The founders' own stock is a source too, and already counted.
        let mut food = self.food;
        for w in lands {
            let (made, gone) = made_and_gone(&w.food);
            food += made - w.food.volume(Food::Founding) - gone;
        }
        food -= road.food.volume(RoadFood::Eaten);
        let carried: i64 = road.under_way.iter().map(|j| j.food).sum();
        let held: i64 = lands.iter().map(|w| w.food.in_stock()).sum();
        assert_eq!(held + carried, food, "{when}: food, grams");
        assert_eq!(road.food.balance(RoadFood::Carried), carried, "{when}");

        // Money comes from and goes to the world beyond the map only, or is a gift.
        let from_beyond =
            |w: &World| w.money.volume(Money::Gift) - w.money.balance(Money::Hinterland);
        let money = self.money + lands.iter().map(from_beyond).sum::<i64>();
        let carried: i64 = road.under_way.iter().map(|j| j.money).sum();
        let held: i64 = lands.iter().map(|w| w.money.in_stock()).sum();
        assert_eq!(held + carried, money, "{when}: money, pence");
        assert_eq!(road.money.balance(RoadMoney::Carried), carried, "{when}");

        for (w, seen) in lands.iter().zip(&mut self.seen) {
            for e in w.events.iter().skip(*seen) {
                match e.kind {
                    EventKind::Born => self.people += 1,
                    EventKind::Died { .. } => self.people -= 1,
                    _ => {}
                }
            }
            *seen = w.events.len();
        }
        assert_eq!(count_people(realm), self.people, "{when}: people");

        for j in &road.under_way {
            let (least, most) = (way(j.from, j.to) * DAY, longest_way(j.from, j.to) * DAY);
            let days = j.arrives - j.set_out;
            assert!(
                (least..=most).contains(&days) && j.arrives > realm.tick(),
                "{when}: journey {} is overdue",
                j.id
            );
        }
        if realm.tick() % MONTH == 0 {
            assert_eq!(realm.audit(), Vec::<String>::new(), "{when}");
        }
    }
}

/// The most that a day of three meals can mend, far above what
/// `systems::people` allows and far below a fresh start.
const MOST_HEALTH_REGAINED: i32 = 60;

/// Who was on the road yesterday, to compare with who they are today.
#[derive(Default)]
struct Company {
    yesterday: Vec<Traveller>,
    /// Arrivals who were weak, arrivals with a partner, days of growing hunger,
    /// saves with a refused family on its way home.
    seen: [usize; 4],
    /// The last journey home that was saved and loaded.
    saved: Option<u32>,
}

impl Company {
    fn check(&mut self, seed: u64, realm: &Realm) {
        for before in &self.yesterday {
            let what = format!("seed {seed} day {}: {}", realm.tick() / DAY, before.who);
            let found = realm.find(before.who).expect("everybody is somewhere");
            let now = found.person();
            if !now.is_alive() {
                continue;
            }
            let was = &before.person;
            assert!(
                now.health <= was.health + MOST_HEALTH_REGAINED,
                "{what}: health {} became {} overnight",
                was.health,
                now.health
            );
            // Three good meals leave more than a tenth of any hunger.
            assert!(
                now.hunger >= was.hunger / 10,
                "{what}: hunger {} became {} overnight",
                was.hunger,
                now.hunger
            );
            self.seen[2] += usize::from(now.hunger > was.hunger);
            let Found::In(land, _) = found else {
                continue;
            };
            self.seen[0] += usize::from(was.health < 900 - MOST_HEALTH_REGAINED);
            let alive = |who: &Identity| realm.find(*who).is_some_and(|f| !f.person().is_dead());
            let Some(partner) = before.partner.filter(alive) else {
                continue;
            };
            self.seen[1] += 1;
            let there = now.partner.unwrap_or_else(|| panic!("{what}: alone"));
            assert_eq!(realm.identity(land, there), partner, "{what}: partner");
            let back = realm.land(land).people[there.index()].partner;
            assert_eq!(
                back,
                Some(now.id),
                "{what}: the partner knows nothing of it"
            );
        }
        self.yesterday = realm.road().people().cloned().collect();
        let mut home = realm.road().under_way.iter();
        let home = home.find(|j| matches!(j.load, Load::FamilyHome(_)));
        if let Some(journey) = home.filter(|j| self.saved != Some(j.id)) {
            self.saved = Some(journey.id);
            self.seen[3] += 1;
            let bytes = RealmArchive::new(realm.clone()).to_bytes();
            let loaded = RealmArchive::from_bytes(&bytes).and_then(|a| a.sim(TRUNK));
            let day = realm.tick() / DAY;
            let loaded = loaded.unwrap_or_else(|e| panic!("seed {seed} day {day}: {e}"));
            assert!(loaded == *realm, "seed {seed} day {day}: loads as another");
        }
        if realm.tick() % MONTH == 0 {
            Self::nobody_is_bound_to_the_dead(seed, realm);
        }
    }

    fn nobody_is_bound_to_the_dead(seed: u64, realm: &Realm) {
        for w in realm.lands() {
            for p in w.people.iter().filter(|p| p.is_resident()) {
                let Some(partner) = p.partner else { continue };
                let who = realm.identity(w.homeland, partner);
                let found = realm.find(who).expect("everybody is somewhere");
                assert!(
                    !found.person().is_dead(),
                    "seed {seed} day {}: {} is still bound to {who}, who is dead",
                    realm.tick() / DAY,
                    p.name()
                );
            }
        }
    }
}

/// Fifty years with roads open, recounted at every day end.
fn watched(seed: u64) -> (Realm, [usize; 4]) {
    let mut realm = Realm::found(seed, Tradition::Living, Roads::Open).gated();
    let mut watch = Watch::new(seed, &realm);
    let mut company = Company::default();
    for _ in 0..YEARS * YEAR / DAY {
        realm.advance(DAY);
        watch.check(&realm);
        company.check(seed, &realm);
    }
    (realm, company.seen)
}

#[test]
fn l3_nothing_is_lost_or_made_on_any_day() {
    // Checked while the realms are lived through.
    for pair in pairs() {
        assert_eq!(pair.open.tick(), YEARS * YEAR);
        let eaten = pair.open.road().food.volume(RoadFood::Eaten);
        assert!(eaten > 0, "seed {}: nobody ate on the road", pair.seed);
    }
}

#[test]
fn l3_commands_and_absurd_amounts_lose_nothing_either() {
    let mut realm = Realm::found(4, Tradition::Living, Roads::Open).ordered();
    let mut watch = Watch::new(4, &realm);
    for day in 0..12 * 360 {
        match day {
            100 => drop(realm.apply(Homeland::Desert, Command::Drought { years: 3 })),
            200 => drop(realm.apply(Homeland::Snow, Command::Cold { years: 4 })),
            900 => drop(realm.apply(Homeland::Valley, Command::GiftGrain { tons: u32::MAX })),
            _ => {}
        }
        realm.advance(DAY);
        watch.check(&realm);
    }
    // The gift went round. (What the valley sold it may buy back in later years.)
    let valley = realm.land(Homeland::Valley).events.iter();
    let mut later = valley.filter(|e| e.tick > 900 * DAY);
    assert!(later.any(|e| matches!(e.kind, EventKind::CaravanSent { .. })));
}

/// Gate P3: the same with every power, in lands that trade and send families.
#[test]
fn p3_every_power_loses_nothing_between_the_lands() {
    let (valley, desert) = (Homeland::Valley, Homeland::Desert);
    let (woods, snow) = (Homeland::Woods, Homeland::Snow);
    let orders = [
        (100, desert, Command::Drought { years: 3 }),
        (100, snow, Command::Cold { years: 3 }),
        (200, woods, Command::Fair { years: 2 }),
        (300, valley, Command::Rain { mm: 90 }),
        (500, desert, Command::Fever { severity: 3 }),
        (520, snow, Command::OpenStores { months: 18 }),
        (560, snow, Command::GiftMoney { pounds: 4_999 }),
        (600, snow, Command::Fever { severity: 2 }),
        (700, woods, Command::Settlers { households: 10 }),
        (900, valley, Command::GiftGrain { tons: 500 }),
        (1_000, desert, Command::Settlers { households: 10 }),
        (1_001, desert, Command::OpenStores { months: 24 }),
        (1_200, valley, Command::Fever { severity: 1 }),
    ];
    for seed in 1..=3 {
        let mut realm = Realm::found(seed, Tradition::Living, Roads::Open).ordered();
        let mut watch = Watch::new(seed, &realm);
        for day in 0..6 * 360 {
            for (_, land, command) in orders.iter().filter(|(at, ..)| *at == day) {
                realm.apply(*land, *command);
            }
            realm.advance(DAY);
            watch.check(&realm);
        }
        let travelled = realm.lands().iter().flat_map(|w| w.events.iter());
        let mut travelled = travelled.filter(|e| e.tick > 500 * DAY);
        assert!(travelled.any(|e| matches!(e.kind, EventKind::SetOut { .. })));
    }
}

// ---- 2. departures and arrivals --------------------------------------------

struct Departure {
    from: Homeland,
    to: Homeland,
    tick: Tick,
    people: Vec<Identity>,
    heads: i32,
    grams: i64,
    pence: i64,
}

fn identities(realm: &Realm, land: Homeland, people: &[PersonId]) -> Vec<Identity> {
    let mut who: Vec<_> = people.iter().map(|p| realm.identity(land, *p)).collect();
    who.sort_unstable();
    who
}

/// Everything that ever set out, by the event of it, and everything that ever
/// arrived, by the departure it cites.
fn journeys(realm: &Realm) -> (BTreeMap<Far, Departure>, Vec<(Far, Departure)>) {
    let (mut out, mut come) = (BTreeMap::new(), Vec::new());
    // Caravans that sold and families turned away go back with what they have.
    let mut sent = BTreeMap::new();
    for w in realm.lands() {
        for e in w.events.iter() {
            if let EventKind::CaravanSent { grams, .. } = e.kind {
                let at = Far {
                    land: w.homeland,
                    event: e.id,
                };
                sent.insert(at, grams);
            }
        }
    }
    for w in realm.lands() {
        let here = w.homeland;
        for e in w.events.iter() {
            let at = Far {
                land: here,
                event: e.id,
            };
            let people = identities(realm, here, &e.people);
            let heads = people.len() as i32;
            let new = |from, to, grams, pence, heads| Departure {
                from,
                to,
                tick: e.tick,
                people: people.clone(),
                heads,
                grams,
                pence,
            };
            let cited = e.kind.far_cause();
            match e.kind {
                EventKind::CaravanSent { to, grams, .. } => {
                    out.insert(at, new(here, to, grams, 0, 0));
                }
                EventKind::SetOut { to, .. } => {
                    out.insert(at, new(here, to, 0, 0, heads));
                }
                EventKind::CaravanSold {
                    from, grams, pence, ..
                } => {
                    let cited = cited.expect("cites the sending");
                    let brought = sent[&cited];
                    assert!((0..=brought).contains(&grams), "{at}: sold more than sent");
                    come.push((cited, new(from, here, brought, 0, 0)));
                    out.insert(at, new(here, from, brought - grams, pence, 0));
                }
                EventKind::CaravanHome {
                    from, grams, pence, ..
                } => {
                    let cited = cited.expect("cites the sale");
                    come.push((cited, new(from, here, grams, pence, 0)));
                }
                EventKind::Settled { from, .. } => {
                    let cited = cited.expect("cites the setting out");
                    come.push((cited, new(from, here, 0, 0, heads)));
                }
                EventKind::TurnedAway { from, heads, .. } => {
                    let cited = cited.expect("cites the setting out");
                    come.push((cited, new(from, here, 0, 0, heads)));
                    if e.people.is_empty() {
                        out.insert(at, new(here, from, 0, 0, heads));
                    }
                }
                _ => {}
            }
        }
    }
    (out, come)
}

#[test]
fn l3_whatever_arrives_has_departed_and_whatever_departed_arrives() {
    for pair in pairs() {
        let (seed, realm) = (pair.seed, &pair.open);
        let (mut out, come) = journeys(realm);
        let set_out = out.len();
        for (cited, a) in &come {
            let what = format!("seed {seed}: arrival in {} that cites {cited}", a.to);
            let d = out.remove(cited);
            let d = d.unwrap_or_else(|| panic!("{what}: not a departure, or cited twice"));
            assert_eq!((d.from, d.to), (a.from, a.to), "{what}");
            let days = (a.tick - d.tick) / DAY;
            assert!(
                (way(d.from, d.to)..=longest_way(d.from, d.to)).contains(&days),
                "{what}: {days} days"
            );
            assert_eq!((d.grams, d.pence), (a.grams, a.pence), "{what}");
            assert_eq!(d.heads, a.heads, "{what}");
            // Who was turned away is not in the register of that land.
            if !d.people.is_empty() && !a.people.is_empty() {
                assert_eq!(d.people, a.people, "{what}: other people");
            }
        }
        let on_road = realm.road().under_way.iter().map(|j| Far {
            land: j.from,
            event: j.event,
        });
        assert!(
            on_road.collect::<BTreeSet<_>>() == out.into_keys().collect(),
            "seed {seed}: something departed, did not arrive and is not on the road"
        );
        println!("seed {seed}: {set_out} journeys, {} are over", come.len());
    }
}

// ---- 3. not empty, 4. nobody dies out, 5. it matters -----------------------

fn count(realm: &Realm, f: impl Fn(&EventKind) -> bool) -> usize {
    let logs = realm.lands().iter().flat_map(|w| w.events.iter());
    logs.filter(|e| f(&e.kind)).count()
}

/// Families that moved into another land for good, those who came home left out.
fn moved(realm: &Realm) -> usize {
    count(realm, |k| {
        let cited = matches!(k, EventKind::Settled { .. }).then(|| k.far_cause());
        cited.flatten().is_some_and(|far| {
            let departure = realm.event(far).map(|e| &e.kind);
            matches!(departure, Some(EventKind::SetOut { .. }))
        })
    })
}

#[test]
fn l3_caravans_and_families_use_the_road() {
    let mut taught = 0;
    for pair in pairs() {
        let caravans = count(&pair.open, |k| matches!(k, EventKind::CaravanSent { .. }));
        let moved = moved(&pair.open);
        let shown = count(&pair.open, |k| {
            matches!(
                k,
                EventKind::CustomChanged {
                    lesson: kepler_sim::customs::Lesson::Shown,
                    ..
                }
            )
        });
        taught += shown;
        println!(
            "seed {:2}: {caravans} caravans, {moved} families moved in, {} turned away, \
             {shown} customs changed after newcomers",
            pair.seed,
            count(&pair.open, |k| matches!(k, EventKind::TurnedAway { .. })),
        );
        assert!(
            caravans >= LEAST_CARAVANS,
            "seed {}: {caravans} caravans",
            pair.seed
        );
        assert!(moved >= 1, "seed {}: nobody moved", pair.seed);
        assert_eq!(count(&pair.closed, |k| k.far_cause().is_some()), 0);
    }
    assert!(taught > 0, "nobody learnt anything from newcomers");
}

#[test]
fn l3_no_land_dies_out() {
    let mut bad = Vec::new();
    for pair in pairs() {
        for w in pair.open.lands() {
            let residents = || w.months.iter().map(|m| m.residents);
            let (min, max) = (residents().min().unwrap(), residents().max().unwrap());
            println!("seed {:2} {:7} {min:3}..={max:3}", pair.seed, w.homeland);
            if min < 50 || max > 800 {
                bad.push(format!("seed {} {}: {min}..={max}", pair.seed, w.homeland));
            }
        }
    }
    assert!(bad.is_empty(), "outside 50..=800: {bad:?}");
}

fn starved(realm: &Realm) -> i64 {
    let rows = realm.lands().iter().flat_map(|w| &w.months);
    rows.map(|m| i64::from(m.starved)).sum()
}

#[test]
fn l3_fewer_starve_than_with_roads_closed() {
    let (mut open, mut closed) = (0, 0);
    for pair in pairs() {
        let (o, c) = (starved(&pair.open), starved(&pair.closed));
        println!("seed {:2}: {o} starved, {c} with roads closed", pair.seed);
        open += o;
        closed += c;
    }
    println!("all seeds: {open} starved, {closed} with roads closed");
    assert!(open < closed, "{open} against {closed}");
}

// ---- 6. determinism --------------------------------------------------------

const COMMANDS: [(i64, Homeland, Command); 4] = [
    (3, Homeland::Snow, Command::Cold { years: 2 }),
    (6, Homeland::Desert, Command::Drought { years: 3 }),
    (6, Homeland::Valley, Command::GiftGrain { tons: 200 }),
    (20, Homeland::Woods, Command::Cold { years: 2 }),
];

fn lived(seed: u64, threads: usize, through_a_save: bool) -> Vec<[u8; 32]> {
    let mut realm = Realm::found(seed, Tradition::Living, Roads::Open).gated();
    let mut hashes = Vec::new();
    for year in 0..YEARS {
        for (at, land, command) in COMMANDS {
            if at == year {
                realm.apply(land, command);
            }
        }
        let mut left = YEAR;
        // From year 5 on, once in the first year in which both are under way.
        if through_a_save && year >= 5 {
            while left > 0 && !busy(&realm) {
                // Not at a day end: a save can be made at any time.
                let step = (DAY + 7 * 60).min(left);
                realm.advance_on(threads, step);
                left -= step;
            }
            if left > 0 {
                return hashes_after_a_save(realm, left, year, hashes);
            }
        }
        realm.advance_on(threads, left);
        hashes.push(realm.hash().0);
    }
    assert!(
        !through_a_save,
        "seed {seed}: family and caravan were never under way at once"
    );
    hashes
}

/// Both a caravan and a family on the road.
fn busy(realm: &Realm) -> bool {
    let has = |f: fn(&Load) -> bool| realm.road().under_way.iter().any(|j| f(&j.load));
    has(|l| matches!(l, Load::Caravan { .. })) && has(|l| matches!(l, Load::Family(_)))
}

fn hashes_after_a_save(
    realm: Realm,
    left: Tick,
    year: i64,
    mut hashes: Vec<[u8; 32]>,
) -> Vec<[u8; 32]> {
    let bytes = RealmArchive::new(realm.clone()).to_bytes();
    let mut loaded = RealmArchive::from_bytes(&bytes)
        .and_then(|a| a.sim(TRUNK))
        .expect("loads");
    assert_eq!(loaded, realm, "changed by save and load");
    loaded.advance(left);
    hashes.push(loaded.hash().0);
    for year in year + 1..YEARS {
        for (at, land, command) in COMMANDS {
            if at == year {
                loaded.apply(land, command);
            }
        }
        loaded.advance(YEAR);
        hashes.push(loaded.hash().0);
    }
    hashes
}

#[test]
fn l3_same_hash_twice_on_four_threads_and_through_a_save() {
    let mut ends = std::collections::BTreeSet::new();
    for seed in SEEDS {
        let runs = std::thread::scope(|s| {
            let runs = [(1, false), (1, false), (4, false), (1, true)];
            let runs = runs.map(|(threads, save)| s.spawn(move || lived(seed, threads, save)));
            runs.map(|r| r.join().expect("lived"))
        });
        let [first, again, on_threads, saved] = &runs;
        assert_eq!(first.len(), YEARS as usize);
        assert!(first == again, "seed {seed}: twice the same, two results");
        assert!(
            first == on_threads,
            "seed {seed}: threads change the result"
        );
        assert!(first == saved, "seed {seed}: a save changes the result");
        assert!(
            ends.insert(first[first.len() - 1]),
            "seed {seed} is no other"
        );
    }
}

#[test]
fn l3_a_branch_from_the_past_is_that_moment() {
    BOTH.into_iter().for_each(a_branch_is_that_moment);
}

fn a_branch_is_that_moment(bonds: Bonds) {
    let mut realm = Realm::found(3, Tradition::Living, Roads::Open).with_ties(bonds);
    realm.apply(Homeland::Valley, Command::GiftGrain { tons: 300 });
    realm.apply(Homeland::Woods, Command::Cold { years: 1 });
    realm.advance_years(4);
    let then = realm.clone();
    realm.apply(Homeland::Snow, Command::Rain { mm: 40 });
    realm.advance_years(2);
    let mut archive = RealmArchive::new(realm.clone());
    archive
        .branch(TRUNK, "past", Some(4 * YEAR - DAY))
        .expect("branches");
    let mut past = archive.sim("past").expect("there");
    past.advance(DAY);
    assert_eq!(past, then);
    past.advance_years(2);
    archive.put("past", past).expect("continues");
    let diff = archive
        .diff(TRUNK, "past", Homeland::Snow)
        .expect("comparable");
    assert_eq!(diff.split_at, 4 * YEAR - DAY);
    assert_eq!(archive.sim(TRUNK).expect("trunk"), realm);
}

// ---- 7. closed roads -------------------------------------------------------

#[test]
fn l3_with_roads_closed_each_land_lives_as_it_would_alone() {
    let pair = &pairs()[0];
    for land in Homeland::ALL {
        let mut alone = Sim::found(land, land_seed(pair.seed, land)).gated();
        alone.advance_years(YEARS);
        assert_eq!(alone.hash(), pair.closed.land(land).hash(), "{land}");
    }
}

// ---- identity and causes ---------------------------------------------------

#[test]
fn l3_who_moves_stays_who_they_are() {
    let mut moved = 0;
    for pair in pairs() {
        let realm = &pair.open;
        for w in realm.lands() {
            for p in w.people.iter() {
                let who = realm.identity(w.homeland, p.id);
                let first = &realm.land(who.land).people[who.id.index()];
                assert_eq!((p.name(), p.born), (first.name(), first.born), "{who}");
                let found = realm.find(who).expect("everybody is somewhere");
                assert_eq!(found.person().name(), p.name(), "{who}");
                if who.land == w.homeland || !p.is_resident() {
                    continue;
                }
                moved += 1;
                assert!(matches!(found, Found::In(land, q) if land == w.homeland && q.id == p.id));
                assert!(!first.is_alive(), "{who} is in two registers");
                // Their mother and father are the same people here and there.
                for (here, there) in [(p.mother, first.mother), (p.father, first.father)] {
                    let here = here.map(|k| realm.identity(w.homeland, k));
                    let there = there.map(|k| realm.identity(who.land, k));
                    assert_eq!(here, there, "{who}: other parents");
                }
            }
        }
    }
    println!("{moved} people live in another land than the one they are from");
    assert!(moved > 0);
}

/// `watched` compared everybody on the road with who they were a day before.
/// Here it is made sure that there was something to compare.
#[test]
fn l3_hunger_and_partners_come_along() {
    let sum = |n: usize| pairs().iter().map(|p| p.company[n]).sum::<usize>();
    let [weak, partnered, hungrier, saved] = [0, 1, 2, 3].map(sum);
    println!("{weak} arrived weak, {partnered} with a partner, {hungrier} days of growing hunger");
    println!("{saved} saves with a refused family on its way home");
    assert!(weak > 0 && partnered > 0 && hungrier > 0 && saved > 0);
}

/// What sets out for another land names what is up there: a want for a caravan,
/// what fills the store for a family. The founding is an answer only until
/// something has been brought in.
#[test]
fn l3_the_road_is_taken_for_a_reason_of_the_other_land() {
    // Of either god.
    let gift = |k: &EventKind| matches!(k.deed(), Some((_, Command::GiftGrain { .. })));
    let haul =
        |k: &EventKind| matches!(k, EventKind::HarvestDone { .. } | EventKind::FoodWon { .. });
    let want = |k: &EventKind| {
        matches!(
            k,
            EventKind::PriceRose { .. } | EventKind::GranaryLow { .. } | EventKind::GranaryEmpty
        )
    };
    let mut asked = [0; 2];
    for pair in pairs() {
        for w in pair.open.lands() {
            for e in w.events.iter() {
                let caravan = matches!(e.kind, EventKind::CaravanSent { .. });
                if !caravan && !matches!(e.kind, EventKind::SetOut { .. }) {
                    continue;
                }
                let at = e.kind.far_cause().expect("a reason");
                let there = pair.open.land(at.land);
                let reason = &there.events.get(at.event).expect("logged").kind;
                let before = there.events.iter().take_while(|h| h.tick < e.tick);
                let first =
                    *reason == EventKind::Founding && !before.into_iter().any(|h| haul(&h.kind));
                assert!(
                    first || haul(reason) || if caravan { want(reason) } else { gift(reason) },
                    "seed {} {}:{} is called by {reason:?}",
                    pair.seed,
                    w.homeland,
                    e.id
                );
                asked[usize::from(caravan)] += 1;
            }
        }
    }
    println!(
        "{} families and {} caravans had their reasons",
        asked[0], asked[1]
    );
    assert!(asked[0] > 0 && asked[1] > 0);
}

/// A gift that dwarfs the harvests is why others come, not the harvest.
#[test]
fn l3_a_great_gift_is_what_draws_others() {
    let mut realm = Realm::found(4, Tradition::Living, Roads::Open).ordered();
    realm.apply(Homeland::Valley, Command::Drought { years: 3 });
    realm.apply(Homeland::Desert, Command::Drought { years: 3 });
    realm.apply(Homeland::Snow, Command::Cold { years: 3 });
    realm.advance_days(640);
    let gift = realm.apply(Homeland::Valley, Command::GiftGrain { tons: 5000 });
    let from = realm.tick();
    realm.advance_days(120);
    let gift = Far {
        land: Homeland::Valley,
        event: gift,
    };
    let (mut sent, mut drawn) = (0, 0);
    for w in realm.lands() {
        for e in w.events.iter().filter(|e| e.tick > from) {
            let at = Far {
                land: w.homeland,
                event: e.id,
            };
            match e.kind {
                EventKind::CaravanSent { .. } if at.land == gift.land => sent += 1,
                EventKind::SetOut { to, .. } if to == gift.land => drawn += 1,
                _ => continue,
            }
            assert!(realm.causes(at).contains(&gift), "{at}");
        }
    }
    println!("{sent} caravans and {drawn} families because of the gift");
    assert!(sent > 0 && drawn > 0);
}

#[test]
fn l3_why_walks_over_the_border() {
    let hunger = |k: &EventKind| {
        matches!(
            k,
            EventKind::Died {
                reason: DeathReason::Starvation | DeathReason::Weakness,
                ..
            } | EventKind::Left { .. }
        )
    };
    let (mut explained, mut crossed) = (0, 0);
    for pair in pairs() {
        let realm = &pair.open;
        for w in realm.lands() {
            for e in w.events.iter() {
                let at = Far {
                    land: w.homeland,
                    event: e.id,
                };
                if let Some(cause) = e.kind.far_cause() {
                    let cause = realm.event(cause).expect("in the other log");
                    assert!(cause.tick <= e.tick, "{at} comes before its cause");
                }
                if !hunger(&e.kind) {
                    continue;
                }
                let chain = realm.chain_to_outside_force(at);
                let chain = chain.unwrap_or_else(|| panic!("seed {} {at}: no root", pair.seed));
                for link in chain.windows(2) {
                    assert!(realm.causes(link[0]).contains(&link[1]), "{at}");
                }
                let root = realm
                    .event(*chain.last().expect("a chain"))
                    .expect("logged");
                assert!(root.kind.is_outside_force(), "{at}: {:?}", root.kind);
                explained += 1;
                crossed += usize::from(chain.iter().any(|c| c.land != at.land));
            }
        }
    }
    println!("{explained} hunger deaths and departures explained, {crossed} from another land");
    assert!(crossed > 0);
    let nowhere = Far {
        land: Homeland::Snow,
        event: EventId(u32::MAX),
    };
    assert!(pairs()[0].open.why(nowhere).is_empty());
}
