//! A world of many in a file: what is read is what was written, and goes on as if it
//! had never been away.

mod common;

use std::path::PathBuf;
use std::sync::LazyLock;

use kepler_sim::clock::{DAY, HOUR, MONTH, YEAR};
use kepler_sim::commands::Command;
use kepler_sim::continent::Continent;
use kepler_sim::continent::keep::{Card, MAGIC, VERSION};
use kepler_sim::gods::WithGods;
use kepler_sim::ids::SettlementId;
use kepler_sim::planet::Planet;
use kepler_sim::rules::Rules;
use kepler_sim::save::{Archive, SaveError, Saved};
use kepler_sim::settlements::{Life, Order};
use kepler_sim::{Bonds, Sim, planet};
use proptest::prelude::*;

const NOTHING: Vec<String> = Vec::new();
const SEED: u64 = 7;
const PAYLOAD_AT: usize = 8 + 4 + 32;

static PLANET: LazyLock<Planet> = LazyLock::new(|| Planet::new(SEED));

/// The one founding of these gates, with ties between people as `KEPLER_TIES` says.
fn begun(gods: WithGods, rules: Rules) -> Continent {
    let begun = Continent::by(PLANET.clone(), gods, rules).expect("room for four villages");
    begun.with_ties(common::bonds())
}

/// By way of the bytes of a file, on so many threads.
fn read_back(now: &Continent, threads: usize) -> Continent {
    let bytes = now.to_bytes(threads).expect("it can be read again");
    read(&bytes, threads).expect("what was written")
}

fn read(bytes: &[u8], threads: usize) -> Result<Continent, SaveError> {
    Continent::on_planet(bytes, threads, |seed| {
        assert_eq!(seed, SEED);
        PLANET.clone()
    })
}

#[track_caller]
fn same(a: &Continent, b: &Continent) {
    assert_eq!(a.hash(), b.hash());
    // Also what is in no hash.
    assert!(a.villages() == b.villages());
    assert_eq!(a.orders(), b.orders());
    assert_eq!(a.trade(), b.trade());
    assert_eq!(a.moves(), b.moves());
    assert_eq!(a.goods(), b.goods());
    assert_eq!(a.realms(), b.realms());
    assert_eq!(a.silver(), b.silver());
    let names = |c: &Continent| {
        let ids = c.villages().iter().map(|v| c.name(v.id).to_string());
        ids.collect::<Vec<_>>()
    };
    assert_eq!(names(a), names(b));
    assert_eq!(b.audit(), NOTHING);
}

/// What a player does to a world in 60 years: looks, walks about within a month, uses
/// powers, leaves, comes back, and looks at another one. `at` is called at every stop.
fn a_life(first: &Continent, threads: usize, mut at: impl FnMut(&mut Continent)) -> Continent {
    let mut now = first.clone();
    at(&mut now);
    now.advance_months(5, threads);
    at(&mut now);
    assert!(now.apply(Order::Look(SettlementId(1))));
    at(&mut now);
    now.run_ahead(SettlementId(1), 11 * DAY + 13 * HOUR + 7);
    at(&mut now);
    assert!(now.apply(Order::Give(SettlementId(1), Command::Rain { mm: 20 })));
    now.run_ahead(SettlementId(1), 20 * DAY);
    at(&mut now);
    now.advance_months(3, threads);
    assert!(now.apply(Order::LookAway(SettlementId(1))));
    at(&mut now);
    now.advance_years(30, threads);
    at(&mut now);
    assert!(now.apply(Order::Look(SettlementId(1))));
    let youngest = SettlementId(now.villages().len() as u32 - 1);
    assert!(now.apply(Order::Look(youngest)));
    now.run_ahead(youngest, 3 * DAY);
    at(&mut now);
    now.advance_months(16, threads);
    assert!(now.apply(Order::LookAway(youngest)));
    at(&mut now);
    now.advance_years(28, threads);
    now
}

fn is_the_same_life(first: &Continent) -> Continent {
    let never = a_life(first, 4, |_| {});
    if !never.card().gods {
        assert!(never.villages().len() > 5, "nothing was founded");
    }
    let mut stops = 0;
    for threads in [1, 4] {
        let kept = a_life(first, threads, |now| {
            let again = read_back(now, threads);
            same(now, &again);
            *now = again;
            stops += 1;
        });
        same(&never, &kept);
    }
    assert_eq!(stops, 18);
    let open = |c: &Continent| c.villages().iter().any(|v| matches!(v.life, Life::Full(_)));
    assert!(open(&never), "somebody still looks at the end");
    never
}

#[test]
fn a_world_that_was_saved_goes_on_as_if_it_had_not_been() {
    is_the_same_life(&begun(WithGods::Off, Rules::default()));
}

#[test]
fn a_world_with_gods_that_was_saved_goes_on_as_if_it_had_not_been() {
    is_the_same_life(&begun(WithGods::On, Rules::default()));
}

#[test]
fn a_world_by_the_rules_on_trial_goes_on_as_if_it_had_not_been_saved() {
    let rules = Rules {
        moves: true,
        goods: true,
        bonds: false,
    };
    let lived = is_the_same_life(&begun(WithGods::Off, rules));
    assert!(!lived.moves().went.is_empty(), "nobody moved");
    assert!(!lived.goods().shops.is_empty(), "nothing was sold");
}

/// With what they did to each other, whom they knelt to and what silver there is.
#[test]
fn a_world_with_bonds_goes_on_as_if_it_had_not_been_saved() {
    let rules = Rules {
        bonds: true,
        ..Rules::default()
    };
    let lived = is_the_same_life(&begun(WithGods::On, rules));
    let again = read_back(&lived, 2);
    assert_eq!(again.rules(), lived.rules());
    assert_eq!(again.realms(), lived.realms());
    assert_eq!(again.silver(), lived.silver());
    assert!(!lived.silver().lodes.is_empty(), "there is no ore");
    let mut ties = lived.villages().iter().map(|v| &v.ties);
    assert!(ties.any(|t| t.bond.is_some()), "nobody knelt");
}

/// As people are founded in version 1.3.
#[test]
fn a_world_with_gods_and_ties_that_was_saved_goes_on_as_if_it_had_not_been() {
    let first = begun(WithGods::On, Rules::default()).with_ties(Bonds::On);
    let strangers = first.clone().with_ties(Bonds::Off);
    assert_ne!(first.hash(), strangers.hash());
    let now = is_the_same_life(&first);
    assert!(now.bonds() == Bonds::On && now.villages().len() > 4);
    for village in now.villages().iter().filter(|v| v.over.is_none()) {
        let mut seen = now.clone();
        seen.apply(Order::Look(village.id));
        let Life::Full(sim) = &seen.villages()[village.id.index()].life else {
            panic!("somebody looks");
        };
        let ties = sim.world().ties.as_ref().expect("they have ties");
        assert!(!ties.all().is_empty(), "{} are strangers", village.id);
    }
}

/// Hundreds of years on, with villages that fell empty.
#[test]
fn an_old_world_comes_back_with_its_dead() {
    let mut now = begun(WithGods::Off, Rules::default());
    while now.villages().iter().all(|v| v.over.is_none()) {
        now.advance_years(20, 4);
        assert!(now.tick() < 600 * YEAR, "none fell empty in 600 years");
    }
    let mut again = read_back(&now, 3);
    same(&now, &again);
    now.advance_months(30, 4);
    again.advance_months(30, 2);
    same(&now, &again);
}

static SAVED: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let mut now = begun(WithGods::On, Rules::default());
    now.advance_months(26, 2);
    assert!(now.apply(Order::Look(SettlementId(2))));
    now.run_ahead(SettlementId(2), 9 * DAY + 5);
    now.to_bytes(2).expect("it can be read again")
});

/// A card that does not fit what follows, and so on: with a checksum that is right.
fn sealed(mut bytes: Vec<u8>) -> Vec<u8> {
    let checksum = *blake3::hash(&bytes[PAYLOAD_AT..]).as_bytes();
    bytes[12..PAYLOAD_AT].copy_from_slice(&checksum);
    bytes
}

#[test]
fn foreign_and_damaged_files_are_told_apart() {
    let good = &*SAVED;
    assert!(read(good, 1).is_ok());
    assert!(good.starts_with(&MAGIC));
    assert!(matches!(read(b"", 1), Err(SaveError::NotASave)));
    assert!(matches!(read(&MAGIC, 1), Err(SaveError::Corrupt)));
    let valley = Archive::new(Sim::new(3)).to_bytes();
    assert!(matches!(read(&valley, 1), Err(SaveError::NotASave)));
    // Nor is it taken for a world of one land or of four.
    assert!(matches!(Saved::from_bytes(good), Err(SaveError::NotASave)));
    for version in [0, VERSION + 1] {
        let mut other = good.clone();
        other[8..12].copy_from_slice(&version.to_le_bytes());
        let found = read(&other, 1);
        assert!(matches!(found, Err(SaveError::VersionOfMany { found }) if found == version));
    }
    let longer = sealed([good.as_slice(), &[0]].concat());
    assert!(matches!(read(&longer, 1), Err(SaveError::Corrupt)));
    // A part that nobody knows.
    let mut more = good.clone();
    more.extend([200, 1, 0, 0, 0, 0, 0, 0, 0, 9]);
    assert!(matches!(read(&sealed(more), 1), Err(SaveError::Corrupt)));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn random_bytes_are_refused(noise in prop::collection::vec(any::<u8>(), 0..600)) {
        prop_assert!(read(&noise, 1).is_err());
        let bytes = [&SAVED[..PAYLOAD_AT], &noise].concat();
        prop_assert!(matches!(read(&sealed(bytes), 1), Err(SaveError::Corrupt)));
    }

    #[test]
    fn any_damaged_byte_is_noticed(at in any::<prop::sample::Index>(), flip in 1u8..) {
        let mut bytes = SAVED.clone();
        let at = at.index(bytes.len());
        bytes[at] ^= flip;
        prop_assert!(read(&bytes, 1).is_err());
    }

    #[test]
    fn any_truncation_is_noticed(len in any::<prop::sample::Index>()) {
        prop_assert!(read(&SAVED[..len.index(SAVED.len())], 1).is_err());
    }

    #[test]
    fn forged_payloads_never_panic(
        edits in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..4)
    ) {
        let mut bytes = SAVED.clone();
        for (at, value) in edits {
            let at = PAYLOAD_AT + at.index(bytes.len() - PAYLOAD_AT);
            bytes[at] = value;
        }
        let forged = Continent::on_planet(&sealed(bytes), 1, |_| PLANET.clone());
        if let Ok(now) = forged {
            now.hash();
        }
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("kepler-keep-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn entries(&self) -> Vec<String> {
        let all = std::fs::read_dir(&self.0).expect("a folder");
        all.map(|e| e.expect("an entry").file_name().to_string_lossy().into())
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn writing_replaces_the_file_and_leaves_nothing_else() {
    let folder = Folder::new("replace");
    let path = folder.0.join("far.many");
    let mut now = begun(WithGods::Off, Rules::default());
    now.write(&path, 2).expect("written");
    now.advance_months(14, 4);
    let bytes = now.write(&path, 2).expect("written again");
    assert_eq!(folder.entries(), ["far.many"]);
    assert_eq!(std::fs::metadata(&path).expect("a file").len(), bytes);
    assert_eq!(Continent::read(&path, 2).expect("read").hash(), now.hash());

    let card = Card::read(&path).expect("a card");
    assert_eq!(card, now.card());
    assert_eq!((card.seed, card.tick), (SEED, 14 * MONTH));
    assert_eq!((card.living, card.founded, card.gods), (4, 4, false));

    // Where nothing can be written the old file stays, and nothing half done.
    let taken = folder.0.join("taken");
    std::fs::create_dir(&taken).expect("a folder");
    std::fs::write(taken.join("inside"), b"x").expect("a file");
    assert!(matches!(now.write(&taken, 1), Err(SaveError::Io(_))));
    let mut entries = folder.entries();
    entries.sort();
    assert_eq!(entries, ["far.many", "taken"]);
}

/// Four villages with gods after 12 years and two villages looked at, one of them left
/// again and one on the tenth day of its month, written by the first build that could.
#[test]
fn a_world_of_version_1_still_loads() {
    let old = include_bytes!("data/many.v1");
    assert_eq!(old[8..12], 1u32.to_le_bytes());
    if planet::VERSION != 2 {
        // The planet it lies on can no longer be made.
        assert!(matches!(read(old, 2), Err(SaveError::AnotherPlanet)));
        return;
    }
    let mut now = read(old, 2).expect("an old file");
    assert_eq!(now.audit(), NOTHING);
    assert_eq!(now.tick(), 12 * YEAR + 4 * MONTH);
    assert_eq!(now.orders().len(), 5);
    // It is from before villages had names. They get them now, with the great events
    // that their histories still tell of; heads are counted from now on.
    for village in now.villages() {
        let annals = village.annals();
        assert!(!annals.name().is_empty());
        assert_eq!(annals.names()[0].since, 0);
        assert_eq!(annals.people().count(), 1);
    }
    let Life::Full(sim) = &now.villages()[3].life else {
        panic!("nobody looks at it");
    };
    assert_eq!(sim.world().tick, now.tick() + 9 * DAY + 5);
    let again = read_back(&now, 2);
    same(&now, &again);
    now.advance_years(3, 4);
    assert_eq!(now.audit(), NOTHING);
}
