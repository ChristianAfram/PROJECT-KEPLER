//! Milestone 0 gates from `docs/GATES.md`, written against the public API only,
//! and run in every homeland (gate L1 of milestone 2). A panic in the thread
//! `desert` is a failure of the desert.
//! G5 is a CLI command and is not here. The CLI halves of G6 and G7 live in
//! `kepler-cli`. A gate is never weakened to pass it.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use kepler_sim::clock::{DAY, Date, MONTH, Tick, YEAR};
use kepler_sim::commands::PENCE_PER_POUND;
use kepler_sim::events::{DeathReason, FoodSource, LeaveReason, StockBand};
use kepler_sim::homeland::Way;
use kepler_sim::ledger::{Food, Money, Water};
use kepler_sim::save::{Archive, SaveError, TRUNK, VERSION};
use kepler_sim::world::{Regime, RiverBand, SoilBand};
use kepler_sim::{Bonds, Command, Event, EventId, EventKind, Homeland, PersonId, Sim, World};

use common::{BOTH, Gated, gods};

// ---- helpers ---------------------------------------------------------------

/// Run a check in all four homelands at once, each in a thread of its name.
fn in_every_land(check: fn(Homeland)) {
    std::thread::scope(|s| {
        let runs = Homeland::ALL.map(|land| {
            let named = std::thread::Builder::new().name(land.to_string());
            let run = named.spawn_scoped(s, move || check(land));
            (land, run.expect("a thread"))
        });
        let failed: Vec<Homeland> = runs
            .into_iter()
            .filter_map(|(land, run)| run.join().is_err().then_some(land))
            .collect();
        assert!(failed.is_empty(), "failed in {failed:?} (see above)");
    });
}

/// The main threat of a land, as a command. See "Milestone 2" in the gates doc.
fn threat(land: Homeland, years: u32) -> Command {
    match land {
        Homeland::Valley | Homeland::Desert => Command::Drought { years },
        Homeland::Woods | Homeland::Snow => Command::Cold { years },
    }
}

/// Grams of the main food of a land, if the event brought some in.
fn main_food(land: Homeland, kind: &EventKind) -> Option<i64> {
    match (land, kind) {
        (Homeland::Valley | Homeland::Desert, EventKind::HarvestDone { grams, .. }) => Some(*grams),
        (
            Homeland::Woods,
            EventKind::FoodWon {
                source: FoodSource::Game,
                grams,
                ..
            },
        )
        | (
            Homeland::Snow,
            EventKind::FoodWon {
                source: FoodSource::Herd,
                grams,
                ..
            },
        ) => Some(*grams),
        _ => None,
    }
}

fn date(tick: Tick) -> Date {
    Date::at(tick)
}

fn advance_to(sim: &mut Sim, tick: Tick) {
    sim.advance(tick - sim.world().tick);
}

fn is_hunger_death(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Died {
            reason: DeathReason::Starvation | DeathReason::Weakness,
            ..
        }
    )
}

fn is_fever_death(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Died {
            reason: DeathReason::Fever,
            ..
        }
    )
}

fn is_departure(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Left {
            reason: LeaveReason::Hunger | LeaveReason::NoWork
        }
    )
}

/// What G2 sums from the event log.
#[derive(Default)]
struct Totals {
    harvest_grams: i64,
    harvests: i64,
    /// By source, in the order of `FoodSource::ALL`.
    won_grams: [i64; 5],
    bought_grams: i64,
    main_grams: i64,
    births: i64,
    deaths: i64,
}

impl Totals {
    fn of(world: &World) -> Self {
        let mut t = Self::default();
        for e in world.events.iter() {
            t.main_grams += main_food(world.homeland, &e.kind).unwrap_or(0);
            match e.kind {
                EventKind::HarvestDone { grams, .. } => {
                    t.harvest_grams += grams;
                    t.harvests += 1;
                }
                EventKind::FoodWon { source, grams, .. } => {
                    let source = FoodSource::ALL.iter().position(|s| *s == source);
                    t.won_grams[source.expect("a known source")] += grams;
                }
                EventKind::CaravanCame { grams, .. } => t.bought_grams += grams,
                EventKind::Born => t.births += 1,
                EventKind::Died { .. } => t.deaths += 1,
                _ => {}
            }
        }
        t
    }
}

/// Silver in pence, grain in grams and rain in um that gods gave, by the log of what
/// they did.
fn given(world: &World) -> (i64, i64, i64) {
    let mut given = (0, 0, 0);
    for (_, command) in world.events.iter().filter_map(|e| e.kind.deed()) {
        match command {
            Command::GiftMoney { pounds } => given.0 += i64::from(pounds) * PENCE_PER_POUND,
            Command::GiftGrain { tons } => given.1 += i64::from(tons) * 1_000_000,
            Command::Rain { mm } => given.2 += i64::from(mm) * 1_000,
            _ => {}
        }
    }
    given
}

/// Who lives in the valley, going by the founders and the event log alone.
struct Recount {
    residents: BTreeSet<PersonId>,
    seen: usize,
}

impl Recount {
    fn of_founders(world: &World) -> Self {
        Self {
            residents: world.residents.iter().copied().collect(),
            seen: world.events.len(),
        }
    }

    fn catch_up(&mut self, world: &World) {
        for e in world.events.iter().skip(self.seen) {
            for p in &e.people {
                let expected = match e.kind {
                    EventKind::Born | EventKind::Arrived { .. } | EventKind::Returned { .. } => {
                        self.residents.insert(*p)
                    }
                    EventKind::Left { .. } => self.residents.remove(p),
                    // Tagged approximate exactly if they were away.
                    EventKind::Died { .. } => self.residents.remove(p) != e.approximate,
                    _ => true,
                };
                assert!(expected, "{} {:?}: {p} was not where it says", e.id, e.kind);
            }
        }
        self.seen = world.events.len();
    }
}

fn history_events(world: &World, person: PersonId) -> Vec<Event> {
    world
        .events
        .history(person)
        .iter()
        .map(|id| world.events.get(*id).expect("history id in log").clone())
        .collect()
}

fn load(bytes: &[u8], what: &str) -> Sim {
    Archive::from_bytes(bytes)
        .unwrap_or_else(|e| panic!("{what}: load refused: {e:?}"))
        .sim(TRUNK)
        .unwrap_or_else(|e| panic!("{what}: no trunk after load: {e:?}"))
}

// ---- G1 determinism --------------------------------------------------------

#[test]
fn g1_same_seed_same_hash_at_every_day_end() {
    in_every_land(same_seed_same_hash);
}

fn same_seed_same_hash(land: Homeland) {
    const SEED: u64 = 7;
    const DAYS: i64 = 50 * 360;
    let mut a = Sim::found(land, SEED).gated();
    let mut b = Sim::found(land, SEED).gated();
    let mut other = Sim::found(land, SEED + 1).gated();
    for day in 1..=DAYS {
        a.advance(DAY);
        b.advance(DAY);
        other.advance(DAY);
        assert_eq!(a.world().tick, day * DAY, "seed {SEED}: clock is off");
        assert_eq!(
            a.hash(),
            b.hash(),
            "seed {SEED}: runs diverge at day {day} of {DAYS} ({}), events {} vs {}",
            date(day * DAY),
            a.world().events.len(),
            b.world().events.len()
        );
    }
    assert_ne!(
        a.hash(),
        other.hash(),
        "seeds {SEED} and {} give the same hash at {}",
        SEED + 1,
        date(a.world().tick)
    );
    // The seed is part of the state, so also require the histories to differ.
    assert_ne!(
        a.world().events.chain(),
        other.world().events.chain(),
        "seeds {SEED} and {} have identical event logs",
        SEED + 1
    );
}

// ---- G2 conservation -------------------------------------------------------

#[test]
fn g2_nothing_appears_or_vanishes_in_a_century() {
    in_every_land(nothing_appears_or_vanishes);
}

fn nothing_appears_or_vanishes(land: Homeland) {
    const SEED: u64 = 7;
    const YEARS: i64 = 100;
    let commands = [
        (10, threat(land, 3)),
        (35, Command::Rain { mm: 60 }),
        (60, Command::GiftGrain { tons: 20 }),
        (12, Command::OpenStores { months: 12 }),
        (13, Command::GiftMoney { pounds: 5_001 }),
        (20, Command::Fever { severity: 3 }),
        (21, Command::Settlers { households: 10 }),
        (45, Command::Fair { years: 4 }),
        (70, Command::Fever { severity: 1 }),
    ];
    let mut sim = Sim::found(land, SEED).gated();
    let mut recount = Recount::of_founders(sim.world());
    for month in 1..=YEARS * 12 {
        for (year, command) in commands {
            if sim.world().tick == year * YEAR {
                sim.apply(command);
            }
        }
        sim.advance(MONTH);
        let w = sim.world();
        let when = date(w.tick);
        let errors = (w.food.error(), w.water.error(), w.money.error());
        assert_eq!(
            errors,
            (0, 0, 0),
            "seed {SEED} {when}: (food g, water um, money) ledger errors"
        );
        let audit = w.audit();
        assert!(audit.is_empty(), "seed {SEED} {when}: audit {audit:?}");

        // No harvest or season is under way at a year end, so the sums must agree.
        if month % 12 == 0 {
            let t = Totals::of(w);
            assert_eq!(
                t.harvest_grams,
                w.food.volume(Food::Harvest),
                "seed {SEED} {when}: harvest grams, events vs ledger ({} harvests)",
                t.harvests
            );
            for (source, grams) in FoodSource::ALL.into_iter().zip(t.won_grams) {
                assert_eq!(
                    grams,
                    w.food.volume(source.account()),
                    "seed {SEED} {when}: {source:?} grams, events vs ledger"
                );
            }
            assert_eq!(
                t.bought_grams,
                w.food.volume(Food::Bought),
                "seed {SEED} {when}: caravan grams, events vs ledger"
            );
            assert_eq!(
                t.births,
                w.census.births(),
                "seed {SEED} {when}: births, events vs ledger"
            );
            assert_eq!(
                t.deaths,
                w.census.deaths(),
                "seed {SEED} {when}: deaths, events vs ledger"
            );
            recount.catch_up(w);
            assert!(
                recount.residents.iter().eq(&w.residents),
                "seed {SEED} {when}: residents, {} by events, {} by census",
                recount.residents.len(),
                w.residents.len()
            );
        }
    }

    let w = sim.world();
    let when = date(w.tick);
    let logged = w.commands.len();
    assert_eq!(
        logged,
        commands.len(),
        "seed {SEED} {when}: commands logged"
    );
    let given = given(w);
    // Where powers are free every order is carried out, and there is no other giver.
    if w.gods.is_none() {
        assert_eq!(given, (5_001 * PENCE_PER_POUND, 20_000_000, 60_000));
    }
    assert_eq!(
        w.money.volume(Money::Gift),
        given.0,
        "seed {SEED} {when}: gift of silver in pence"
    );
    assert_eq!(
        w.food.volume(Food::Gift),
        given.1,
        "seed {SEED} {when}: gift grain in grams"
    );
    assert_eq!(
        w.water.volume(Water::Summoned),
        given.2,
        "seed {SEED} {when}: summoned rain in um"
    );
    // Sums of nothing would agree trivially.
    let t = Totals::of(w);
    assert!(
        t.harvest_grams > 0 && t.main_grams > 0 && t.births > 0 && t.deaths > 0,
        "seed {SEED} {when}: nothing to conserve: harvest {} g, births {}, deaths {}",
        t.harvest_grams,
        t.births,
        t.deaths
    );
}

#[test]
fn g2_the_ledger_holds_whatever_amounts_are_ordered() {
    in_every_land(|land| BOTH.into_iter().for_each(|b| the_ledger_holds(land, b)));
}

fn the_ledger_holds(land: Homeland, bonds: Bonds) {
    let mut sim = Sim::found(land, 3).with_ties(bonds);
    let mut order = |command| {
        sim.apply(command);
        sim.advance(DAY);
    };
    for _ in 0..3 {
        order(Command::GiftGrain { tons: u32::MAX });
        order(Command::Rain { mm: u32::MAX });
        order(Command::GiftGrain { tons: 0 });
        order(Command::GiftMoney { pounds: u32::MAX });
        order(Command::OpenStores { months: u32::MAX });
        order(Command::Settlers {
            households: u32::MAX,
        });
        order(Command::Fever { severity: u32::MAX });
        order(Command::Fever { severity: 0 });
    }
    order(threat(land, u32::MAX));
    for _ in 0..1_000 {
        sim.apply(Command::GiftGrain { tons: u32::MAX });
    }
    sim.advance_years(5);
    let w = sim.world();
    assert_eq!(w.audit(), Vec::<String>::new());
    assert_eq!(w.food.volume(Food::Gift), 1_003 * 10_000 * 1_000_000);
    assert_eq!(w.water.volume(Water::Summoned), 3 * 1_000 * 1_000);
    assert_eq!(w.money.volume(Money::Gift), 3 * 100_000 * PENCE_PER_POUND);
}

// ---- G3 persistence --------------------------------------------------------

/// Run from `sim` to year 20, giving each command at the start of its year.
fn run_to_year_20(mut sim: Sim, commands: &[(i64, Command)]) -> Sim {
    let start = sim.world().tick;
    for &(year, command) in commands {
        if year * YEAR >= start {
            advance_to(&mut sim, year * YEAR);
            sim.apply(command);
        }
    }
    advance_to(&mut sim, 20 * YEAR);
    sim
}

fn check_save_at_year_10(land: Homeland, seed: u64, commands: &[(i64, Command)]) {
    for bonds in BOTH {
        let founded = Sim::found(land, seed).with_gods(gods()).with_ties(bonds);
        check_save_of(founded, seed, commands);
    }
}

fn check_save_of(founded: Sim, seed: u64, commands: &[(i64, Command)]) {
    let straight = run_to_year_20(founded.clone(), commands);

    let mut first = founded;
    for &(year, command) in commands.iter().filter(|(y, _)| *y < 10) {
        advance_to(&mut first, year * YEAR);
        first.apply(command);
    }
    advance_to(&mut first, 10 * YEAR);
    let saved_hash = first.hash();
    let bytes = Archive::new(first).to_bytes();
    let loaded = load(&bytes, &format!("seed {seed} year 10"));
    assert_eq!(
        loaded.hash(),
        saved_hash,
        "seed {seed} {}: hash changed by save and load ({} bytes, commands {commands:?})",
        date(10 * YEAR),
        bytes.len()
    );
    let resumed = run_to_year_20(loaded, commands);
    assert_eq!(
        resumed.hash(),
        straight.hash(),
        "seed {seed} {}: resumed run differs from uninterrupted one: events {} vs {}, residents {} vs {}, commands {commands:?}",
        date(20 * YEAR),
        resumed.world().events.len(),
        straight.world().events.len(),
        resumed.world().residents.len(),
        straight.world().residents.len()
    );
}

#[test]
fn g3_save_at_year_10_resumes_exactly() {
    in_every_land(|land| check_save_at_year_10(land, 7, &[]));
}

#[test]
fn g3_save_with_commands_before_and_after_resumes_exactly() {
    in_every_land(|land| {
        let commands = [
            (3, threat(land, 2)),
            (8, Command::GiftGrain { tons: 20 }),
            (12, Command::Rain { mm: 60 }),
            (15, threat(land, 3)),
        ];
        check_save_at_year_10(land, 7, &commands);
    });
}

fn small_save() -> Vec<u8> {
    let mut sim = Sim::new(7).gated();
    sim.advance_years(1);
    Archive::new(sim).to_bytes()
}

#[test]
fn g3_damaged_file_is_refused() {
    let good = small_save();
    load(&good, "undamaged save");
    let n = good.len();

    let refused = |bytes: &[u8], what: String| {
        if let Ok(a) = Archive::from_bytes(bytes) {
            panic!(
                "seed 7 {}: {what} was accepted ({} of {n} bytes, {} branches)",
                date(YEAR),
                bytes.len(),
                a.branches.len()
            );
        }
    };
    refused(&[], "an empty file".into());
    refused(b"this is not a KEPLER save", "a text file".into());
    for keep in [1, 4, 8, n / 4, n / 2, n - 1] {
        refused(&good[..keep], format!("a file cut to {keep} bytes"));
    }
    // Single flipped bits spread over the whole file, both ends included.
    for at in (0..64).map(|i| i * (n - 1) / 63) {
        let mut bad = good.clone();
        bad[at] ^= 0x01;
        refused(&bad, format!("a file with a bit flipped at byte {at}"));
    }

    let path = std::env::temp_dir().join(format!("kepler-g3-{}.kepler", std::process::id()));
    let mut bad = good.clone();
    bad[n / 2] ^= 0xff;
    std::fs::write(&path, &bad).expect("write temp file");
    let read = Archive::read(&path);
    let _ = std::fs::remove_file(&path);
    assert!(
        read.is_err(),
        "seed 7: a damaged file on disk was accepted (byte {} of {n})",
        n / 2
    );
}

/// The layout is the save module's business, so find the version field by
/// bumping header bytes one at a time until the loader names a foreign version.
#[test]
fn g3_wrong_version_is_refused() {
    let good = small_save();
    load(&good, "undamaged save");
    let mut named = Vec::new();
    for at in 0..good.len().min(64) {
        let mut bad = good.clone();
        bad[at] = bad[at].wrapping_add(1);
        match Archive::from_bytes(&bad) {
            Ok(_) => panic!("seed 7: header byte {at} bumped and the file was accepted"),
            Err(SaveError::Version { found }) => {
                assert_ne!(
                    found, VERSION,
                    "seed 7: byte {at}: version error names the current version {VERSION}"
                );
                named.push((at, found));
            }
            Err(_) => {}
        }
    }
    assert!(
        !named.is_empty(),
        "seed 7: no bumped header byte (first 64 of {}) was reported as SaveError::Version (current {VERSION})",
        good.len()
    );
}

// ---- G4 and G4b: twenty centuries ------------------------------------------

const CENTURY_SEEDS: u64 = 20;
const RESIDENT_RANGE: std::ops::RangeInclusive<usize> = 50..=800;

struct Century {
    land: Homeland,
    seed: u64,
    min: usize,
    median: usize,
    max: usize,
    last: usize,
    /// First month end outside the range, with the count then.
    breach: Option<(Tick, usize)>,
    breaches: usize,
    births: usize,
    deaths: usize,
    starved: usize,
    /// People who left, counted once per departure.
    left: usize,
    returned: usize,
    /// Grams of the main food by year, for the years that logged any.
    harvests: BTreeMap<i64, i64>,
}

impl Century {
    fn run(land: Homeland, seed: u64) -> Self {
        let mut sim = Sim::found(land, seed).gated();
        let mut counts = Vec::with_capacity(1200);
        let mut breach = None;
        let mut breaches = 0;
        for _ in 0..1200 {
            sim.advance(MONTH);
            let n = sim.world().residents.len();
            counts.push(n);
            if !RESIDENT_RANGE.contains(&n) {
                breach.get_or_insert((sim.world().tick, n));
                breaches += 1;
            }
        }
        let last = sim.world().residents.len();
        counts.sort_unstable();

        let mut c = Self {
            land,
            seed,
            min: counts[0],
            median: counts[counts.len() / 2],
            max: counts[counts.len() - 1],
            last,
            breach,
            breaches,
            births: 0,
            deaths: 0,
            starved: 0,
            left: 0,
            returned: 0,
            harvests: BTreeMap::new(),
        };
        for e in sim.world().events.iter() {
            if let Some(grams) = main_food(land, &e.kind) {
                // A season that ends with the year belongs to it.
                *c.harvests.entry(date(e.tick - 1).year).or_insert(0) += grams;
            }
            match &e.kind {
                EventKind::Born => c.births += 1,
                kind @ EventKind::Died { .. } => {
                    c.deaths += 1;
                    c.starved += usize::from(is_hunger_death(kind));
                }
                kind @ EventKind::Left { .. } if is_departure(kind) => c.left += e.people.len(),
                EventKind::Returned { .. } => c.returned += e.people.len(),
                _ => {}
            }
        }
        c
    }

    fn worst_best(&self) -> (i64, i64) {
        (
            self.harvests.values().copied().min().unwrap_or(0),
            self.harvests.values().copied().max().unwrap_or(0),
        )
    }

    /// The worst year is at least 20 % below the best.
    fn harvests_vary(&self) -> bool {
        let (worst, best) = self.worst_best();
        self.harvests.len() >= 2 && best > 0 && worst * 5 <= best * 4
    }
}

/// G4 and G4b read the same twenty runs per land, made once.
fn centuries() -> &'static [Century] {
    static RUNS: OnceLock<Vec<Century>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let jobs: Vec<(Homeland, u64)> = Homeland::ALL
            .into_iter()
            .flat_map(|land| (1..=CENTURY_SEEDS).map(move |seed| (land, seed)))
            .collect();
        let next = AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut runs: Vec<Century> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| {
                        let mut done = Vec::new();
                        while let Some(&(land, seed)) =
                            jobs.get(next.fetch_add(1, Ordering::Relaxed))
                        {
                            done.push(Century::run(land, seed));
                        }
                        done
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().expect("a century run panicked (see above)"))
                .collect()
        });
        runs.sort_by_key(|c| jobs.iter().position(|j| *j == (c.land, c.seed)));
        for of_land in runs.chunk_by(|a, b| a.land == b.land) {
            println!("{}:", of_land[0].land);
            print_table(of_land);
        }
        runs
    })
}

fn print_table(runs: &[Century]) {
    println!(
        "seed  min  med  max  end  births  deaths  starved   left  returned  worst t   best t"
    );
    for c in runs {
        let (worst, best) = c.worst_best();
        println!(
            "{:>4} {:>4} {:>4} {:>4} {:>4} {:>7} {:>7} {:>8} {:>6} {:>9} {:>8.1} {:>8.1}",
            c.seed,
            c.min,
            c.median,
            c.max,
            c.last,
            c.births,
            c.deaths,
            c.starved,
            c.left,
            c.returned,
            worst as f64 / 1e6,
            best as f64 / 1e6
        );
    }
    let spread = |name: &str, f: &dyn Fn(&Century) -> usize| {
        let mut v: Vec<usize> = runs.iter().map(f).collect();
        v.sort_unstable();
        println!(
            "across seeds, {name}: {} / {} / {} (min / median / max)",
            v[0],
            v[v.len() / 2],
            v[v.len() - 1]
        );
    };
    spread("lowest residents", &|c| c.min);
    spread("median residents", &|c| c.median);
    spread("highest residents", &|c| c.max);
    spread("final residents", &|c| c.last);
    spread("hunger deaths", &|c| c.starved);
    spread("departures", &|c| c.left);
}

#[test]
fn g4_residents_stay_between_50_and_800() {
    let bad: Vec<String> = centuries()
        .iter()
        .filter_map(|c| {
            let (tick, n) = c.breach?;
            Some(format!(
                "{} seed {}: {n} residents at {}, {} of 1200 month ends outside 50..=800 (min {}, median {}, max {})",
                c.land,
                c.seed,
                date(tick),
                c.breaches,
                c.min,
                c.median,
                c.max
            ))
        })
        .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn g4b_not_frozen() {
    let wrong: Vec<String> = centuries()
        .chunk_by(|a, b| a.land == b.land)
        .flat_map(|runs| {
            frozen_signs(runs)
                .into_iter()
                .map(|w| format!("{}: {w}", runs[0].land))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What shows that the runs of one land do not move enough.
fn frozen_signs(runs: &[Century]) -> Vec<String> {
    let seeds = |f: &dyn Fn(&Century) -> bool| -> Vec<u64> {
        runs.iter().filter(|c| f(c)).map(|c| c.seed).collect()
    };
    let starving = seeds(&|c| c.starved > 0);
    let leaving = seeds(&|c| c.left > 0);
    let returning = seeds(&|c| c.returned > 0);
    let mut wrong = Vec::new();
    let mut need = |name: &str, got: &[u64], want: usize| {
        if got.len() < want {
            wrong.push(format!(
                "{name}: {} seeds, need {want} (seeds {got:?}, by {})",
                got.len(),
                date(100 * YEAR)
            ));
        }
    };
    need("hunger deaths", &starving, 5);
    need("departures from hunger or lack of work", &leaving, 15);
    need("returns", &returning, 15);
    for c in runs.iter().filter(|c| !c.harvests_vary()) {
        let (worst, best) = c.worst_best();
        wrong.push(format!(
            "seed {}: harvests differ by less than 20 %: worst {worst} g, best {best} g over {} harvests by {}",
            c.seed,
            c.harvests.len(),
            date(100 * YEAR)
        ));
    }
    wrong
}

// ---- G6 causality ----------------------------------------------------------

/// Roots only without cause, causes before effects in id and in time.
fn check_graph(seed: u64, world: &World) {
    for (i, e) in world.events.iter().enumerate() {
        let what = format!("seed {seed} {}: {} {:?}", date(e.tick), e.id, e.kind);
        assert_eq!(e.id.index(), i, "{what}: stored at {i}");
        assert!(
            !e.causes.is_empty() || e.kind.may_be_root(),
            "{what} has no cause"
        );
        for &cause in &e.causes {
            assert!(cause < e.id, "{what}: cause {cause} is not earlier by id");
            let c = world
                .events
                .get(cause)
                .unwrap_or_else(|| panic!("{what}: cause {cause} is not in the log"));
            assert!(
                c.tick <= e.tick,
                "{what}: cause {cause} happened later, at {}",
                date(c.tick)
            );
        }
    }
}

/// The chain must be real links from the effect to weather or a command.
fn check_chain(seed: u64, world: &World, effect: &Event) {
    let what = format!(
        "seed {seed} {}: {} {:?} of {:?}",
        date(effect.tick),
        effect.id,
        effect.kind,
        effect.people
    );
    let chain: Vec<EventId> = world
        .events
        .chain_to_outside_force(effect.id)
        .unwrap_or_else(|| {
            panic!(
                "{what}: no chain to weather or a command ({} events in its why graph)",
                world.events.why(effect.id).len()
            )
        });
    assert_eq!(chain.first(), Some(&effect.id), "{what}: chain {chain:?}");
    for link in chain.windows(2) {
        let e = world.events.get(link[0]).expect("chain id in log");
        assert!(
            e.causes.contains(&link[1]),
            "{what}: {} is not a cause of {}",
            link[1],
            link[0]
        );
    }
    let root = world
        .events
        .get(*chain.last().expect("non-empty chain"))
        .expect("chain id in log");
    assert!(
        // Of either god: the rival has the same commands.
        matches!(root.kind, EventKind::WeatherTurned { .. }) || root.kind.deed().is_some(),
        "{what}: chain ends in {:?}",
        root.kind
    );
}

#[test]
fn g6_every_hunger_death_and_departure_traces_to_weather_or_command() {
    in_every_land(every_hunger_death_and_departure_traces);
}

fn every_hunger_death_and_departure_traces(land: Homeland) {
    let mut explained = (0, 0);
    for seed in 1..=5 {
        let mut sim = Sim::found(land, seed).gated();
        sim.advance_years(50);
        let w = sim.world();
        check_graph(seed, w);
        for e in w.events.iter() {
            if is_hunger_death(&e.kind) {
                explained.0 += 1;
            } else if matches!(e.kind, EventKind::Left { .. }) {
                explained.1 += 1;
            } else {
                continue;
            }
            check_chain(seed, w, e);
        }
    }
    assert!(
        explained.0 + explained.1 > 0,
        "seeds 1..=5 to {}: {} hunger deaths and {} departures, nothing was tested",
        date(50 * YEAR),
        explained.0,
        explained.1
    );
}

/// Run with commands, each on its day, for `days` in all.
fn run_with(land: Homeland, seed: u64, commands: &[(i64, Command)], days: i64) -> Sim {
    let mut sim = Sim::found(land, seed).ordered();
    for &(day, command) in commands {
        advance_to(&mut sim, day * DAY);
        sim.apply(command);
    }
    advance_to(&mut sim, days * DAY);
    sim
}

fn commands_behind(world: &World, id: EventId) -> Vec<Command> {
    let steps = world.events.why(id);
    let kinds = steps.iter().filter_map(|s| world.events.get(s.event));
    kinds
        .filter_map(|e| match e.kind {
            EventKind::Command(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// Gifts too small to end a famine must not hide the drought behind it.
#[test]
fn g6_small_gifts_do_not_hide_the_drought() {
    in_every_land(small_gifts_do_not_hide_the_threat);
}

fn small_gifts_do_not_hide_the_threat(land: Homeland) {
    let drought = threat(land, 3);
    let gift = |tons| Command::GiftGrain { tons };
    let commands = [
        (0, drought),
        (300, gift(2)),
        (570, gift(5)),
        (610, gift(0)),
        (640, gift(3)),
        (700, Command::Rain { mm: 5 }),
        (900, gift(1)),
    ];
    let (mut deaths, mut departures) = (0, 0);
    for seed in 1..=5 {
        let sim = run_with(land, seed, &commands, 3 * 360);
        let w = sim.world();
        for e in w.events.iter() {
            if is_hunger_death(&e.kind) {
                deaths += 1;
            } else if matches!(
                e.kind,
                EventKind::Left {
                    reason: LeaveReason::Hunger
                }
            ) {
                departures += 1;
            } else {
                continue;
            }
            let behind = commands_behind(w, e.id);
            assert!(
                behind.contains(&drought),
                "seed {seed} {}: {} {:?} is traced to {behind:?}, not to the drought",
                date(e.tick),
                e.id,
                e.kind
            );
        }
    }
    println!("{land}: {deaths} hunger deaths, {departures} hunger departures traced to {drought}");
    assert!(
        deaths > 0 && departures > 0,
        "nothing tested: {deaths} hunger deaths, {departures} departures"
    );
}

/// When the main food of the second year is in the store: the harvest by month
/// 10, game season by season, the slaughter reckoned at the end of the year.
fn second_haul_is_in(land: Homeland) -> Tick {
    match land {
        Homeland::Snow => 2 * YEAR,
        _ => YEAR + 9 * MONTH,
    }
}

/// Droughts add up: soil (elsewhere also the river, the thaw and the first
/// seasons of the other foods) of the first year is owed to the first alone, hunger
/// that begins after the second failed harvest to both.
#[test]
fn g6_overlapping_droughts_are_both_named() {
    in_every_land(overlapping_threats_are_both_named);
}

fn overlapping_threats_are_both_named(land: Homeland) {
    let (first, second) = (threat(land, 1), threat(land, 2));
    let (mut early, mut late) = (0, 0);
    for seed in 1..=5 {
        let sim = run_with(land, seed, &[(0, first), (100, second)], 4 * 360);
        let w = sim.world();
        for e in w.events.iter() {
            let behind = commands_behind(w, e.id);
            if e.tick < YEAR {
                let of_weather = matches!(
                    e.kind,
                    EventKind::SoilTurned { .. }
                        | EventKind::RiverTurned { .. }
                        | EventKind::WinterCame { .. }
                        | EventKind::WinterEnded { .. }
                        | EventKind::FoodWon { .. }
                );
                if of_weather && !behind.is_empty() {
                    assert_eq!(behind, [first], "seed {seed}: {} {:?}", e.id, e.kind);
                    early += 1;
                }
            } else if e.tick > second_haul_is_in(land) && e.kind == EventKind::WentHungry {
                assert!(
                    behind.contains(&first) && behind.contains(&second),
                    "seed {seed}: {} {:?} is traced to {behind:?}",
                    e.id,
                    e.kind
                );
                late += 1;
            }
        }
    }
    assert!(early > 0 && late > 0, "nothing tested: {early}, {late}");
}

/// Things getting worse, for the village, a household or a person.
fn is_trouble(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::GranaryLow { .. }
            | EventKind::GranaryEmpty
            | EventKind::PriceRose { .. }
            | EventKind::HouseholdShort { .. }
            | EventKind::WorkScarce
            | EventKind::WentHungry
            | EventKind::Weakened
            | EventKind::FellIll
            | EventKind::WorkWorn { .. }
            | EventKind::WorkRuined { .. }
            | EventKind::StockTurned {
                band: StockBand::Scarce,
                ..
            }
    )
}

fn is_relief(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::GranaryRecovered { .. }
            | EventKind::PriceFell { .. }
            | EventKind::HouseholdFed
            | EventKind::WorkReturned
            | EventKind::HungerEnded
            | EventKind::Regained
            | EventKind::Recovered
            | EventKind::Command(Command::GiftGrain { .. } | Command::GiftMoney { .. })
            | EventKind::CaravanCame { .. }
            | EventKind::WorkFinished { .. }
            | EventKind::WorkMended { .. }
            | EventKind::HouseRebuilt
            | EventKind::StockTurned {
                band: StockBand::Plenty,
                ..
            }
    )
}

/// Whether `relief` ends just what `trouble` opened.
fn ends(relief: &Event, trouble: &Event) -> bool {
    let same_home = relief.household == trouble.household;
    let same_person = relief.people == trouble.people;
    match (&relief.kind, &trouble.kind) {
        (
            EventKind::GranaryRecovered { .. },
            EventKind::GranaryLow { .. } | EventKind::GranaryEmpty,
        ) => true,
        (EventKind::HouseholdFed, EventKind::HouseholdShort { .. })
        | (EventKind::WorkReturned, EventKind::WorkScarce) => same_home,
        (EventKind::HungerEnded, EventKind::WentHungry)
        | (EventKind::Regained, EventKind::Weakened)
        | (EventKind::Recovered, EventKind::FellIll) => same_person,
        (EventKind::WorkMended { work: a, nth: n }, EventKind::WorkWorn { work: b, nth: m }) => {
            (a, n) == (b, m)
        }
        (EventKind::StockTurned { source: a, .. }, EventKind::StockTurned { source: b, .. }) => {
            a == b
        }
        _ => false,
    }
}

/// Lives going on: hunger, dearth and weakness make these less likely.
fn is_hopeful(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Born
            | EventKind::Married
            | EventKind::CameOfAge { .. }
            | EventKind::TakenIn
            | EventKind::Arrived { .. }
            | EventKind::Returned { .. }
    )
}

/// How wet a band is, to tell which way a change went.
fn wetness(kind: &EventKind) -> Option<(bool, i32)> {
    match kind {
        EventKind::SoilTurned { band, .. } => Some((
            true,
            match band {
                SoilBand::Parched => 0,
                SoilBand::Dry => 1,
                SoilBand::Good => 2,
                SoilBand::Waterlogged => 3,
            },
        )),
        EventKind::RiverTurned { band, .. } => Some((
            false,
            match band {
                RiverBand::Low => 0,
                RiverBand::Normal => 1,
                RiverBand::Flood => 2,
            },
        )),
        _ => None,
    }
}

/// A cause points the way of its effect. What made an event less likely is not
/// its cause; the trouble that a relief ends is the one exception, cited last.
fn check_directions(what: &str, world: &World, tested: &mut BTreeMap<String, usize>) {
    let mut bands: BTreeMap<bool, i32> = BTreeMap::new();
    for e in world.events.iter() {
        let causes: Vec<&Event> = e
            .causes
            .iter()
            .map(|c| world.events.get(*c).expect("cause in log"))
            .collect();
        let wrong: Vec<&Event> = if is_trouble(&e.kind) || matches!(e.kind, EventKind::Left { .. })
        {
            causes
                .iter()
                .copied()
                .filter(|c| is_relief(&c.kind))
                .collect()
        } else if matches!(e.kind, EventKind::CaravanCame { .. }) {
            // Bought because of a shortage: relief to others, yet its own cause
            // is trouble.
            continue;
        } else if is_relief(&e.kind) {
            let last = causes.len().saturating_sub(1);
            causes
                .iter()
                .enumerate()
                .filter(|(i, c)| is_trouble(&c.kind) && !(*i == last && ends(e, c)))
                .map(|(_, c)| *c)
                .collect()
        } else if is_hopeful(&e.kind) {
            causes
                .iter()
                .copied()
                .filter(|c| is_trouble(&c.kind))
                .collect()
        } else if matches!(
            e.kind,
            EventKind::HarvestDone { .. } | EventKind::FoodWon { .. }
        ) {
            // Dry weather that did harm is cited through the soil or the river.
            // Directly it may stand only where the crop knew nothing better.
            let dry = |c: &&Event| {
                let regime = match c.kind {
                    EventKind::WeatherTurned { regime } => regime,
                    _ => return false,
                };
                matches!(regime, Regime::Dry | Regime::Drought)
            };
            let good = |c: &&Event| {
                matches!(
                    c.kind,
                    EventKind::WeatherTurned {
                        regime: Regime::Normal | Regime::Wet
                    }
                )
            };
            let only_poor = !causes.iter().any(good);
            causes
                .iter()
                .copied()
                .filter(|c| dry(c) && !only_poor)
                .collect()
        } else if let Some((soil, wet)) = wetness(&e.kind) {
            // The first change has no earlier state to cite instead.
            let Some(before) = bands.insert(soil, wet) else {
                continue;
            };
            let hinders = |regime| match regime {
                Regime::Drought | Regime::Dry => wet > before,
                Regime::Normal | Regime::Cold => false,
                Regime::Wet => wet < before,
            };
            causes
                .iter()
                .copied()
                .filter(
                    |c| matches!(c.kind, EventKind::WeatherTurned { regime } if hinders(regime)),
                )
                .collect()
        } else {
            continue;
        };
        assert!(
            wrong.is_empty(),
            "{what} {}: {} {:?} cites {:?}",
            date(e.tick),
            e.id,
            e.kind,
            wrong.iter().map(|c| (c.id, &c.kind)).collect::<Vec<_>>()
        );
        let name = format!("{:?}", e.kind);
        let name = name.split([' ', '(', '{']).next().unwrap_or_default();
        *tested.entry(name.to_string()).or_insert(0) += 1;
    }
}

#[test]
fn g6_causes_point_the_way_of_their_effects() {
    in_every_land(causes_point_the_way);
}

fn causes_point_the_way(land: Homeland) {
    let gift = |tons| Command::GiftGrain { tons };
    let commands = [
        (5 * 360, threat(land, 3)),
        (6 * 360 + 200, gift(5)),
        (6 * 360 + 230, gift(20)),
        (7 * 360, Command::Rain { mm: 60 }),
        (7 * 360 + 100, gift(40)),
        (30 * 360, threat(land, 1)),
        (30 * 360 + 90, threat(land, 1)),
        (31 * 360, gift(10)),
    ];
    // Every other power, first in the hungry years that the threat brings.
    let powers = [
        (5 * 360, threat(land, 3)),
        (6 * 360 + 200, Command::OpenStores { months: 12 }),
        (6 * 360 + 230, Command::GiftMoney { pounds: 3_000 }),
        (7 * 360 + 60, Command::Fever { severity: 2 }),
        (8 * 360, Command::Fair { years: 2 }),
        (12 * 360, Command::Fever { severity: 3 }),
        (13 * 360, Command::Settlers { households: 10 }),
    ];
    // A village founded in a drought may eat its granary bare.
    let founded_dry = [(0, threat(land, 3)), (570, gift(5))];
    let mut tested = BTreeMap::new();
    let (mut deaths, mut departures) = (0, 0);
    for seed in 1..=6 {
        for (given, commands, years) in [
            ("alone", &[][..], 50),
            ("with commands", &commands[..], 50),
            ("with every power", &powers[..], 20),
            ("founded in a drought", &founded_dry[..], 6),
        ] {
            let sim = run_with(land, seed, commands, years * 360);
            let w = sim.world();
            check_directions(&format!("{land} seed {seed} {given}"), w, &mut tested);
            check_graph(seed, w);
            let owed = w.events.iter().filter(|e| {
                is_hunger_death(&e.kind)
                    || is_departure(&e.kind)
                    || is_fever_death(&e.kind)
                    || matches!(e.kind, EventKind::Recovered)
            });
            owed.for_each(|e| check_chain(seed, w, e));
            let count = |f: fn(&EventKind) -> bool| w.events.iter().filter(|e| f(&e.kind)).count();
            deaths += count(is_hunger_death);
            departures += count(is_departure);
        }
    }
    println!("{land}: {deaths} hunger deaths, {departures} departures; tested {tested:?}");
    assert!(deaths > 0 && departures > 0, "{deaths}, {departures}");
    let livings = land.profile().livings.iter();
    let of_livings = livings.flat_map(|l| match l.way {
        Way::Breeds(_) => &["FoodWon", "StockTurned"][..],
        Way::Ripens { .. } => &["FoodWon"][..],
    });
    for name in of_livings {
        assert!(tested.contains_key(*name), "no {name} was tested");
    }
    // Where caravans call or fish bite all year, a store is hardly ever bare for
    // a whole day. When it is, the direction is checked above all the same.
    if land.profile().livings.is_empty() {
        assert!(tested.contains_key("GranaryEmpty"), "no GranaryEmpty");
    }
    for name in [
        "GranaryLow",
        "GranaryRecovered",
        "PriceRose",
        "PriceFell",
        "HouseholdShort",
        "HouseholdFed",
        "WorkScarce",
        "WorkReturned",
        "WentHungry",
        "HungerEnded",
        "Weakened",
        "Regained",
        "Left",
        "Born",
        "Married",
        "CameOfAge",
        "TakenIn",
        "Arrived",
        "Returned",
        "SoilTurned",
        "RiverTurned",
        "FellIll",
        "Recovered",
    ] {
        assert!(tested.contains_key(name), "no {name} was tested");
    }
}

// ---- G7 branching ----------------------------------------------------------

fn departures_since(world: &World, tick: Tick) -> usize {
    world
        .events
        .iter()
        .filter(|e| e.tick >= tick && matches!(e.kind, EventKind::Left { .. }))
        .map(|e| e.people.len())
        .sum()
}

#[test]
fn g7_drought_branch_diverges_and_parent_is_untouched() {
    in_every_land(a_branch_diverges_and_its_parent_does_not);
}

fn a_branch_diverges_and_its_parent_does_not(land: Homeland) {
    const SEED: u64 = 7;
    let split = 10 * YEAR;
    let end = 20 * YEAR;

    let mut never = Sim::found(land, SEED).ordered();
    advance_to(&mut never, split);
    let at_split = never.hash();

    let mut archive = Archive::new(never.clone());
    archive
        .branch(TRUNK, "dry", None)
        .unwrap_or_else(|e| panic!("seed {SEED} {}: branch: {e:?}", date(split)));
    let get = |a: &Archive, name: &str| {
        a.sim(name)
            .unwrap_or_else(|e| panic!("seed {SEED}: branch {name}: {e:?}"))
    };

    let mut dry = get(&archive, "dry");
    assert_eq!(dry.hash(), at_split, "seed {SEED} {}: child", date(split));
    dry.apply(threat(land, 3));
    advance_to(&mut dry, end);
    archive
        .put("dry", dry)
        .unwrap_or_else(|e| panic!("seed {SEED}: put dry: {e:?}"));

    let mut parent = get(&archive, TRUNK);
    assert_eq!(
        parent.hash(),
        at_split,
        "seed {SEED} {}: parent changed at the branch point",
        date(split)
    );
    while never.world().tick < end {
        never.advance(DAY);
        parent.advance(DAY);
        assert_eq!(
            parent.hash(),
            never.hash(),
            "seed {SEED} {}: parent's future differs from a run that never branched: events {} vs {}",
            date(never.world().tick),
            parent.world().events.len(),
            never.world().events.len()
        );
    }
    archive
        .put(TRUNK, parent)
        .unwrap_or_else(|e| panic!("seed {SEED}: put trunk: {e:?}"));

    let (a, b) = (get(&archive, TRUNK), get(&archive, "dry"));
    let measure = |s: &Sim| {
        (
            s.world().residents.len(),
            s.world().food.balance(Food::Granary),
            departures_since(s.world(), split),
        )
    };
    let (main, dry) = (measure(&a), measure(&b));
    assert!(
        main.0 != dry.0 && main.1 != dry.1 && main.2 != dry.2,
        "seed {SEED} {}: (residents, granary g, departures since year 10) main {main:?} vs drought {dry:?}; all three must differ",
        date(end)
    );
}

/// Branching at year 10 from a head that has moved on, as `--at-year 10` does.
#[test]
fn g7_branch_from_the_past_matches_and_leaves_parent_alone() {
    in_every_land(|land| {
        for bonds in BOTH {
            a_branch_from_the_past_matches(land, bonds);
        }
    });
}

fn a_branch_from_the_past_matches(land: Homeland, bonds: Bonds) {
    const SEED: u64 = 7;
    let split = 10 * YEAR;
    let mut sim = Sim::found(land, SEED).with_gods(gods()).with_ties(bonds);
    sim.apply(Command::GiftGrain { tons: 20 });
    advance_to(&mut sim, split);
    let at_split = sim.hash();
    advance_to(&mut sim, 20 * YEAR);
    let head = sim.hash();

    let mut archive = Archive::new(sim);
    archive
        .branch(TRUNK, "past", Some(split))
        .unwrap_or_else(|e| panic!("seed {SEED} {}: branch: {e:?}", date(split)));
    let past = archive.sim("past").expect("the new branch");
    assert_eq!(
        past.hash(),
        at_split,
        "seed {SEED} {}: branch from the past differs from that moment (tick {})",
        date(split),
        past.world().tick
    );
    let parent = archive.sim(TRUNK).expect("the trunk");
    assert_eq!(
        parent.hash(),
        head,
        "seed {SEED} {}: parent head changed by branching",
        date(20 * YEAR)
    );
}

// ---- G8 identity -----------------------------------------------------------

/// The first person in seeds 1..=20 to leave and come back:
/// (seed, person, when they left, when they returned).
fn find_returner(land: Homeland) -> (u64, PersonId, Tick, Tick) {
    for seed in 1..=20 {
        let mut sim = Sim::found(land, seed).gated();
        let mut seen = 0;
        for _ in 0..1200 {
            sim.advance(MONTH);
            let w = sim.world();
            for e in w.events.iter().skip(seen) {
                if !matches!(e.kind, EventKind::Returned { .. }) {
                    continue;
                }
                let person = *e.people.first().expect("a Returned event names people");
                let left = w
                    .events
                    .history(person)
                    .iter()
                    .rev()
                    .filter_map(|id| w.events.get(*id))
                    .find(|l| l.id < e.id && matches!(l.kind, EventKind::Left { .. }))
                    .unwrap_or_else(|| {
                        panic!(
                            "seed {seed} {}: {person} returned without having left",
                            date(e.tick)
                        )
                    });
                return (seed, person, left.tick, e.tick);
            }
            seen = w.events.len();
        }
    }
    panic!("seeds 1..=20 over 100 years: nobody ever left and returned");
}

#[test]
fn g8_a_returner_is_the_same_person_also_after_save_and_load() {
    in_every_land(a_returner_is_the_same_person);
}

fn a_returner_is_the_same_person(land: Homeland) {
    let (seed, id, left_at, back_at) = find_returner(land);

    // Determinism lets us go back and look at them just before they left.
    let mut sim = Sim::found(land, seed).gated();
    advance_to(&mut sim, left_at - 1);
    let person = sim.world().person(id);
    let (name, born) = (person.name(), person.born);
    assert!(
        person.is_resident(),
        "seed {seed} {}: {id} {name} not resident before leaving",
        date(left_at - 1)
    );
    let before = history_events(sim.world(), id);

    advance_to(&mut sim, back_at);
    let check = |world: &World, stage: &str| {
        let what = format!(
            "seed {seed} {}: {id} {name} (left {}), {stage}",
            date(back_at),
            date(left_at)
        );
        let p = world.person(id);
        assert_eq!(p.id, id, "{what}: id");
        assert_eq!(p.name(), name, "{what}: name");
        assert_eq!(p.born, born, "{what}: birth tick");
        assert!(p.is_resident(), "{what}: status {:?}", p.status);

        let after = history_events(world, id);
        assert!(
            after.starts_with(&before),
            "{what}: history before leaving ({} events) is not a prefix of history now ({} events)",
            before.len(),
            after.len()
        );
        let since = &after[before.len()..];
        let left = since
            .iter()
            .position(|e| matches!(e.kind, EventKind::Left { .. }));
        let returned = since
            .iter()
            .position(|e| matches!(e.kind, EventKind::Returned { .. }));
        assert!(
            matches!((left, returned), (Some(l), Some(r)) if l < r),
            "{what}: history lacks Left then Returned (positions {left:?}, {returned:?})"
        );
        // Nothing that names them may be missing from their history.
        let named: Vec<Event> = world
            .events
            .iter()
            .filter(|e| e.people.contains(&id))
            .cloned()
            .collect();
        assert_eq!(
            after.len(),
            named.len(),
            "{what}: history length vs events naming them"
        );
        assert!(after == named, "{what}: history differs from the log");
    };
    check(sim.world(), "live");

    let hash = sim.hash();
    let bytes = Archive::new(sim).to_bytes();
    let loaded = load(&bytes, &format!("seed {seed} {}", date(back_at)));
    check(loaded.world(), "after save and load");
    assert_eq!(
        loaded.hash(),
        hash,
        "seed {seed} {}: hash changed by save and load",
        date(back_at)
    );
}
