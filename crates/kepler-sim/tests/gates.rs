//! Milestone 0 gates from `docs/GATES.md`, written against the public API only.
//! G5 is a CLI command and is not here. The CLI halves of G6 and G7 live in
//! `kepler-cli`. A gate is never weakened to pass it.

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use kepler_sim::clock::{DAY, Date, MONTH, Tick, YEAR};
use kepler_sim::events::{DeathReason, LeaveReason};
use kepler_sim::ledger::{Food, Water};
use kepler_sim::save::{Archive, SaveError, TRUNK, VERSION};
use kepler_sim::{Command, Event, EventId, EventKind, PersonId, Sim, World};

// ---- helpers ---------------------------------------------------------------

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
    births: i64,
    deaths: i64,
}

impl Totals {
    fn of(world: &World) -> Self {
        let mut t = Self::default();
        for e in world.events.iter() {
            match e.kind {
                EventKind::HarvestDone { grams, .. } => {
                    t.harvest_grams += grams;
                    t.harvests += 1;
                }
                EventKind::Born => t.births += 1,
                EventKind::Died { .. } => t.deaths += 1,
                _ => {}
            }
        }
        t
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
    const SEED: u64 = 7;
    const DAYS: i64 = 50 * 360;
    let mut a = Sim::new(SEED);
    let mut b = Sim::new(SEED);
    let mut other = Sim::new(SEED + 1);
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
    const SEED: u64 = 7;
    const YEARS: i64 = 100;
    let commands = [
        (10, Command::Drought { years: 3 }),
        (35, Command::Rain { mm: 60 }),
        (60, Command::GiftGrain { tons: 20 }),
    ];
    let mut sim = Sim::new(SEED);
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

        // No harvest is under way at a year end, so the sums must agree.
        if month % 12 == 0 {
            let t = Totals::of(w);
            assert_eq!(
                t.harvest_grams,
                w.food.volume(Food::Harvest),
                "seed {SEED} {when}: harvest grams, events vs ledger ({} harvests)",
                t.harvests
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
        }
    }

    let w = sim.world();
    let when = date(w.tick);
    assert_eq!(w.commands.len(), 3, "seed {SEED} {when}: commands logged");
    assert_eq!(
        w.food.volume(Food::Gift),
        20_000_000,
        "seed {SEED} {when}: gift grain in grams"
    );
    assert_eq!(
        w.water.volume(Water::Summoned),
        60_000,
        "seed {SEED} {when}: summoned rain in um"
    );
    // Sums of nothing would agree trivially.
    let t = Totals::of(w);
    assert!(
        t.harvest_grams > 0 && t.births > 0 && t.deaths > 0,
        "seed {SEED} {when}: nothing to conserve: harvest {} g, births {}, deaths {}",
        t.harvest_grams,
        t.births,
        t.deaths
    );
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

fn check_save_at_year_10(seed: u64, commands: &[(i64, Command)]) {
    let straight = run_to_year_20(Sim::new(seed), commands);

    let mut first = Sim::new(seed);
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
    check_save_at_year_10(7, &[]);
}

#[test]
fn g3_save_with_commands_before_and_after_resumes_exactly() {
    check_save_at_year_10(
        7,
        &[
            (3, Command::Drought { years: 2 }),
            (8, Command::GiftGrain { tons: 20 }),
            (12, Command::Rain { mm: 60 }),
            (15, Command::Drought { years: 3 }),
        ],
    );
}

fn small_save() -> Vec<u8> {
    let mut sim = Sim::new(7);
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
    /// Harvest grams by year, for the years that logged a harvest.
    harvests: BTreeMap<i64, i64>,
}

impl Century {
    fn run(seed: u64) -> Self {
        let mut sim = Sim::new(seed);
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
            match &e.kind {
                EventKind::Born => c.births += 1,
                kind @ EventKind::Died { .. } => {
                    c.deaths += 1;
                    c.starved += usize::from(is_hunger_death(kind));
                }
                kind @ EventKind::Left { .. } if is_departure(kind) => c.left += e.people.len(),
                EventKind::Returned { .. } => c.returned += e.people.len(),
                EventKind::HarvestDone { grams, .. } => {
                    *c.harvests.entry(date(e.tick).year).or_insert(0) += grams;
                }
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

/// G4 and G4b read the same twenty runs, made once.
fn centuries() -> &'static [Century] {
    static RUNS: OnceLock<Vec<Century>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let next = AtomicU64::new(1);
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut runs: Vec<Century> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| {
                        let mut done = Vec::new();
                        loop {
                            let seed = next.fetch_add(1, Ordering::Relaxed);
                            if seed > CENTURY_SEEDS {
                                break done;
                            }
                            done.push(Century::run(seed));
                        }
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().expect("a century run panicked (see above)"))
                .collect()
        });
        runs.sort_by_key(|c| c.seed);
        print_table(&runs);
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
                "seed {}: {n} residents at {}, {} of 1200 month ends outside 50..=800 (min {}, median {}, max {})",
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
    let runs = centuries();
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
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
        matches!(
            root.kind,
            EventKind::WeatherTurned { .. } | EventKind::Command(_)
        ),
        "{what}: chain ends in {:?}",
        root.kind
    );
}

#[test]
fn g6_every_hunger_death_and_departure_traces_to_weather_or_command() {
    let mut explained = (0, 0);
    for seed in 1..=5 {
        let mut sim = Sim::new(seed);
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
    const SEED: u64 = 7;
    let split = 10 * YEAR;
    let end = 20 * YEAR;

    let mut never = Sim::new(SEED);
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
    dry.apply(Command::Drought { years: 3 });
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
    const SEED: u64 = 7;
    let split = 10 * YEAR;
    let mut sim = Sim::new(SEED);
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
fn find_returner() -> (u64, PersonId, Tick, Tick) {
    for seed in 1..=20 {
        let mut sim = Sim::new(seed);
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
    let (seed, id, left_at, back_at) = find_returner();

    // Determinism lets us go back and look at them just before they left.
    let mut sim = Sim::new(seed);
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
