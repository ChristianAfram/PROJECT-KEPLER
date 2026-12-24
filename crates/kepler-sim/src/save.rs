//! Versioned saves and timeline branches.
//!
//! A file holds one [`Archive`]: every branch of one world, each with its
//! complete history. Layout: 8-byte magic, `u32` LE version, blake3 of the
//! payload (32 bytes), postcard payload. A file that is not exactly that is
//! refused with a [`SaveError`]; no input makes loading panic.
//!
//! Branching at an earlier tick replays seed and commands. The replayed
//! commands, events and months must equal the parent's own record up to that
//! tick, otherwise the branch is refused rather than given a false history.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::clock::{Date, Tick};
use crate::customs::CustomKind;
use crate::ledger::{Account, Book};
use crate::sim::Sim;
use crate::world::World;

/// Bump whenever the layout of `World` changes. Old files are refused, never
/// misread. A change to how a system behaves keeps old files loadable, but
/// they can then no longer be branched at an earlier tick.
pub const VERSION: u32 = 4;
pub const TRUNK: &str = "main";

const MAGIC: [u8; 8] = *b"KEPLERSV";
const CHECKSUM_AT: usize = MAGIC.len() + 4;
const PAYLOAD_AT: usize = CHECKSUM_AT + 32;

#[derive(Debug)]
pub enum SaveError {
    Io(std::io::Error),
    NotASave,
    Version {
        found: u32,
    },
    /// Damaged bytes, or a history that contradicts itself.
    Corrupt,
    NoSuchBranch(String),
    BranchExists(String),
    /// A branch point must not lie in the branch's future or before the
    /// founding.
    BadBranchPoint {
        asked: Tick,
        head: Tick,
    },
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "the save file could not be read or written: {e}"),
            Self::NotASave => write!(f, "this file is not a KEPLER save"),
            Self::Version { found } => write!(
                f,
                "this save has format version {found}, but this program only reads version {VERSION}"
            ),
            Self::Corrupt => write!(
                f,
                "the saved history is damaged or does not match this version of the simulation, \
                 so it was not used"
            ),
            Self::NoSuchBranch(name) => write!(f, "there is no branch called '{name}'"),
            Self::BranchExists(name) => write!(f, "a branch called '{name}' already exists"),
            Self::BadBranchPoint { asked, .. } if *asked < 0 => {
                write!(f, "cannot branch before the founding")
            }
            Self::BadBranchPoint { asked, head } => write!(
                f,
                "cannot branch at {}: that timeline has only reached {}",
                Date::at(*asked),
                Date::at(*head)
            ),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for SaveError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// One timeline. Its history is self-contained, parent included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Branch {
    pub parent: Option<String>,
    pub branched_at: Tick,
    pub world: World,
}

/// Everything in one save file: every branch of one world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Archive {
    pub branches: BTreeMap<String, Branch>,
}

/// How two branches differ, month by month from the point where they split.
#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    pub split_at: Tick,
    pub rows: Vec<DiffRow>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffRow {
    pub tick: Tick,
    pub a: crate::world::MonthRow,
    pub b: crate::world::MonthRow,
}

impl Archive {
    /// A new archive whose trunk is this sim.
    pub fn new(sim: Sim) -> Self {
        let trunk = Branch {
            parent: None,
            branched_at: 0,
            world: sim.world().clone(),
        };
        Self {
            branches: BTreeMap::from([(TRUNK.to_string(), trunk)]),
        }
    }

    /// The head of a branch, ready to run on.
    pub fn sim(&self, branch: &str) -> Result<Sim, SaveError> {
        Ok(Sim::from_world(self.get(branch)?.world.clone()))
    }

    /// Store a branch's new head. It must continue the stored one: anything
    /// else would falsify what `diff` says about shared history, and is
    /// refused as `Corrupt`.
    pub fn put(&mut self, branch: &str, sim: Sim) -> Result<(), SaveError> {
        let stored = self
            .branches
            .get_mut(branch)
            .ok_or_else(|| SaveError::NoSuchBranch(branch.to_string()))?;
        if !continues(&stored.world, sim.world()) {
            return Err(SaveError::Corrupt);
        }
        stored.world = sim.world().clone();
        Ok(())
    }

    /// Start `name` from `parent` as it was at `at` (its head if `None`),
    /// after any commands given at that very tick. Earlier points are reached
    /// by replaying seed and commands, which determinism makes exact. The
    /// parent is never modified.
    pub fn branch(&mut self, parent: &str, name: &str, at: Option<Tick>) -> Result<(), SaveError> {
        let origin = &self.get(parent)?.world;
        if self.branches.contains_key(name) {
            return Err(SaveError::BranchExists(name.to_string()));
        }
        let head = origin.tick;
        let at = at.unwrap_or(head);
        if !(0..=head).contains(&at) {
            return Err(SaveError::BadBranchPoint { asked: at, head });
        }
        let world = if at == head {
            origin.clone()
        } else {
            replay(origin, at)?
        };
        let branch = Branch {
            parent: Some(parent.to_string()),
            branched_at: at,
            world,
        };
        self.branches.insert(name.to_string(), branch);
        Ok(())
    }

    /// Compare two branches from the last tick at which their common ancestry
    /// proves them identical, up to the end of the shorter one.
    pub fn diff(&self, a: &str, b: &str) -> Result<Diff, SaveError> {
        let split_at = self.split(a, b)?;
        let of_b: BTreeMap<Tick, _> = self
            .get(b)?
            .world
            .months
            .iter()
            .map(|m| (m.tick, *m))
            .collect();
        let rows = self
            .get(a)?
            .world
            .months
            .iter()
            .filter(|m| m.tick > split_at)
            .filter_map(|m| {
                let other = of_b.get(&m.tick)?;
                Some(DiffRow {
                    tick: m.tick,
                    a: *m,
                    b: *other,
                })
            })
            .collect();
        Ok(Diff { split_at, rows })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut head = Vec::with_capacity(PAYLOAD_AT);
        head.extend_from_slice(&MAGIC);
        head.extend_from_slice(&VERSION.to_le_bytes());
        head.resize(PAYLOAD_AT, 0);
        let mut bytes = postcard::to_extend(self, head).expect("archives serialise");
        let checksum = blake3::hash(&bytes[PAYLOAD_AT..]);
        bytes[CHECKSUM_AT..PAYLOAD_AT].copy_from_slice(checksum.as_bytes());
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        let rest = bytes.strip_prefix(&MAGIC).ok_or(SaveError::NotASave)?;
        let (version, rest) = rest.split_first_chunk::<4>().ok_or(SaveError::Corrupt)?;
        let found = u32::from_le_bytes(*version);
        if found != VERSION {
            return Err(SaveError::Version { found });
        }
        let (checksum, payload) = rest.split_first_chunk::<32>().ok_or(SaveError::Corrupt)?;
        if blake3::hash(payload) != *checksum {
            return Err(SaveError::Corrupt);
        }
        let (mut archive, trailing): (Self, _) =
            postcard::take_from_bytes(payload).map_err(|_| SaveError::Corrupt)?;
        // The checksum only catches accidents, so the content is checked too.
        // This must come first: rebuilding the index trusts person ids.
        if !trailing.is_empty() || !archive.is_sound() {
            return Err(SaveError::Corrupt);
        }
        for branch in archive.branches.values_mut() {
            branch.world.events.rebuild_index();
        }
        Ok(archive)
    }

    /// Write atomically: a crash leaves the old file or the new one.
    pub fn write(&self, path: &Path) -> Result<(), SaveError> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path names no file"))?;
        let mut temp_name = std::ffi::OsString::from(".");
        temp_name.push(name);
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        temp_name.push(format!(".{}-{serial}.tmp", std::process::id()));
        // Same directory, because a rename is only atomic within a filesystem.
        let temp = path.with_file_name(temp_name);

        let written = write_synced(&temp, &self.to_bytes()).and_then(|()| fs::rename(&temp, path));
        if written.is_err() {
            // The first error is the one worth reporting.
            let _ = fs::remove_file(&temp);
        }
        Ok(written?)
    }

    pub fn read(path: &Path) -> Result<Self, SaveError> {
        Self::from_bytes(&fs::read(path)?)
    }

    fn get(&self, branch: &str) -> Result<&Branch, SaveError> {
        self.branches
            .get(branch)
            .ok_or_else(|| SaveError::NoSuchBranch(branch.to_string()))
    }

    /// `branch` and its ancestors, nearest first, each with the last tick up to
    /// which it is provably identical to `branch`. A branch may start before
    /// its parent did, so this is the smallest `branched_at` on the way, not
    /// the last one.
    fn lineage<'a>(&'a self, branch: &'a str) -> Result<Vec<(&'a str, Tick)>, SaveError> {
        let mut here = self.get(branch)?;
        let mut shared = here.world.tick;
        let mut line = vec![(branch, shared)];
        while let Some(parent) = &here.parent {
            if line.len() == self.branches.len() {
                return Err(SaveError::Corrupt); // parents form a circle
            }
            shared = shared.min(here.branched_at);
            line.push((parent, shared));
            here = self.get(parent)?;
        }
        Ok(line)
    }

    fn split(&self, a: &str, b: &str) -> Result<Tick, SaveError> {
        let of_b = self.lineage(b)?;
        self.lineage(a)?
            .iter()
            .find_map(|(name, with_a)| {
                let (_, with_b) = of_b.iter().find(|(other, _)| other == name)?;
                Some(*with_a.min(with_b))
            })
            .ok_or(SaveError::Corrupt)
    }

    /// One family tree of one world, in which every reference resolves.
    fn is_sound(&self) -> bool {
        let roots = self.branches.values().filter(|b| b.parent.is_none());
        roots.count() == 1
            && self.branches.iter().all(|(name, branch)| {
                let born_within = |head: Tick| (0..=head).contains(&branch.branched_at);
                let parent = branch.parent.as_ref().map(|p| self.branches.get(p));
                self.lineage(name).is_ok()
                    && born_within(branch.world.tick)
                    && parent.flatten().is_none_or(|p| {
                        born_within(p.world.tick)
                            && p.world.seed == branch.world.seed
                            && p.world.homeland == branch.world.homeland
                            && p.world.customs.tradition == branch.world.customs.tradition
                    })
                    && references_resolve(&branch.world)
            })
    }
}

/// The world at an earlier tick, rebuilt from seed and commands and checked
/// against everything `origin` recorded up to then.
fn replay(origin: &World, at: Tick) -> Result<World, SaveError> {
    let mut sim = Sim::found_with(origin.homeland, origin.seed, origin.customs.tradition);
    for logged in origin.commands.iter().take_while(|c| c.tick <= at) {
        sim.advance(logged.tick - sim.world().tick);
        sim.apply(logged.command);
    }
    sim.advance(at - sim.world().tick);

    let past = sim.world();
    let commands = origin.commands.iter().take_while(|c| c.tick <= at);
    let events = origin.events.iter().take_while(|e| e.tick <= at);
    let months = origin.months.iter().take_while(|m| m.tick <= at);
    let faithful = past.tick == at
        && commands.eq(&past.commands)
        && events.eq(past.events.iter())
        && months.eq(&past.months);
    if faithful {
        Ok(past.clone())
    } else {
        Err(SaveError::Corrupt)
    }
}

/// Is `new` a later (or the same) state of the history that `old` records?
fn continues(old: &World, new: &World) -> bool {
    new.seed == old.seed
        && new.homeland == old.homeland
        && new.customs.tradition == old.customs.tradition
        && new.tick >= old.tick
        && new.commands.starts_with(&old.commands)
        && new.months.starts_with(&old.months)
        && new.events.len() >= old.events.len()
        && old
            .events
            .iter()
            .zip(new.events.iter())
            .all(|(o, n)| o == n)
}

/// Every id and account the rest of the crate indexes with exists.
fn references_resolve(world: &World) -> bool {
    let person = |p: &crate::ids::PersonId| p.index() < world.people.len();
    let house = |h: &crate::ids::HouseholdId| h.index() < world.households.len();
    let event = |e: crate::ids::EventId| e.index() < world.events.len();
    let customs = &world.customs;
    world.tick >= 0
        && world.livings.stocks.len() == world.homeland.profile().livings.len()
        && customs.held.iter().all(|c| event(c.event))
        && customs
            .held
            .iter()
            .zip(CustomKind::ALL)
            .all(|(c, k)| c.form.kind() == k)
        && customs
            .memories
            .iter()
            .all(|m| event(m.event) && m.with.is_none_or(event))
        && has_every_account(&world.food)
        && has_every_account(&world.water)
        && has_every_account(&world.money)
        && world.residents.iter().all(person)
        && world.people.iter().enumerate().all(|(i, p)| {
            p.id.index() == i
                && house(&p.household)
                && [p.mother, p.father, p.partner].iter().flatten().all(person)
        })
        && world
            .households
            .iter()
            .enumerate()
            .all(|(i, h)| h.id.index() == i && h.members.iter().all(person))
        && world.events.iter().enumerate().all(|(i, e)| {
            e.id.index() == i
                && e.causes.iter().all(|c| *c < e.id)
                && e.people.iter().all(person)
                && e.household.iter().all(house)
        })
}

/// A book's balances are private, so its account list is read back from its
/// serialised form.
fn has_every_account<A: Account>(book: &Book<A>) -> bool
where
    Book<A>: Serialize,
{
    postcard::to_stdvec(book)
        .and_then(|bytes| postcard::take_from_bytes::<Vec<i64>>(&bytes).map(|(fixed, _)| fixed))
        .is_ok_and(|fixed| fixed.len() == A::FIXED.len())
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::LazyLock;

    use proptest::prelude::*;

    use super::*;
    use crate::clock::{DAY, HOUR, MONTH, YEAR};
    use crate::commands::Command;
    use crate::events::EventKind;
    use crate::ids::{EventId, PersonId};

    const GIFT: Command = Command::GiftGrain { tons: 5 };
    const RAIN: Command = Command::Rain { mm: 30 };
    const DROUGHT: Command = Command::Drought { years: 1 };

    /// Run to `end`, giving each command at its tick.
    fn run(seed: u64, commands: &[(Tick, Command)], end: Tick) -> Sim {
        let mut sim = Sim::new(seed);
        extend(&mut sim, commands, end);
        sim
    }

    fn extend(sim: &mut Sim, commands: &[(Tick, Command)], end: Tick) {
        for (tick, command) in commands {
            sim.advance(tick - sim.world().tick);
            sim.apply(*command);
        }
        sim.advance(end - sim.world().tick);
    }

    fn advance_branch(archive: &mut Archive, name: &str, ticks: Tick) {
        let mut sim = archive.sim(name).unwrap();
        sim.advance(ticks);
        archive.put(name, sim).unwrap();
    }

    /// A world in which something happened to someone, whatever the systems do.
    fn eventful() -> Sim {
        let mut world = run(7, &[(DAY, GIFT)], 40 * DAY).world().clone();
        world.emit_person(EventKind::WentHungry, &[EventId(0)], PersonId(3));
        Sim::from_world(world)
    }

    fn reseal(bytes: &mut [u8]) {
        let checksum = *blake3::hash(&bytes[PAYLOAD_AT..]).as_bytes();
        bytes[CHECKSUM_AT..PAYLOAD_AT].copy_from_slice(&checksum);
    }

    static SAVED: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut archive = Archive::new(eventful());
        archive.branch(TRUNK, "other", None).unwrap();
        archive.to_bytes()
    });

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("kepler-{name}-{}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn entries(&self) -> Vec<String> {
            let names = fs::read_dir(&self.0).unwrap();
            names
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_loaded_world_is_the_same_and_goes_on_the_same() {
        let before = [(3 * DAY + 17, GIFT), (90 * DAY, DROUGHT)];
        let after = [(YEAR + 5, RAIN), (YEAR + MONTH, GIFT)];
        let mut original = run(7, &before, YEAR);
        let bytes = Archive::new(original.clone()).to_bytes();
        let mut loaded = Archive::from_bytes(&bytes).unwrap().sim(TRUNK).unwrap();
        assert_eq!(loaded, original);
        assert_eq!(loaded.hash(), original.hash());

        extend(&mut original, &after, 2 * YEAR);
        extend(&mut loaded, &after, 2 * YEAR);
        assert_eq!(loaded.hash(), original.hash());
        assert_eq!(loaded, original);
    }

    #[test]
    fn personal_histories_are_readable_from_a_loaded_archive() {
        let archive = Archive::from_bytes(&SAVED).unwrap();
        let expected = eventful();
        let expected = expected.world().events.history(PersonId(3));
        assert!(!expected.is_empty());
        for branch in archive.branches.values() {
            assert_eq!(branch.world.events.history(PersonId(3)), expected);
        }
        let sim = archive.sim("other").unwrap();
        assert_eq!(sim.world().events.history(PersonId(3)), expected);
    }

    #[test]
    fn branching_in_the_past_restores_that_moment_exactly() {
        let at = 100 * DAY + 25;
        let commands = [
            (0, RAIN),
            (50 * DAY + 7, GIFT),
            (at, DROUGHT),
            (at, GIFT),
            (at + 1, RAIN),
            (200 * DAY, GIFT),
        ];
        let parent = run(11, &commands, YEAR);
        let mut archive = Archive::new(parent.clone());
        archive.branch(TRUNK, "past", Some(at)).unwrap();

        let mut past = archive.sim("past").unwrap();
        assert_eq!(past, run(11, &commands[..4], at));
        assert_eq!(archive.branches["past"].branched_at, at);
        assert_eq!(archive.sim(TRUNK).unwrap(), parent, "parent was modified");
        // The remaining commands lead to the parent's present.
        extend(&mut past, &commands[4..], YEAR);
        assert_eq!(past, parent);
    }

    #[test]
    fn branching_at_the_head_clones_it() {
        // This history cannot be replayed, so only a clone can succeed.
        let sim = eventful();
        let head = sim.world().tick;
        let mut archive = Archive::new(sim.clone());
        archive.branch(TRUNK, "a", None).unwrap();
        archive.branch(TRUNK, "b", Some(head)).unwrap();
        assert_eq!(archive.sim("a").unwrap(), sim);
        assert_eq!(archive.branches["a"], archive.branches["b"]);
    }

    #[test]
    fn a_past_that_replay_cannot_confirm_is_refused() {
        let mut archive = Archive::new(eventful());
        advance_branch(&mut archive, TRUNK, 10 * DAY);
        let before = archive.clone();
        // Day 39 precedes the event no replay can produce; day 40 contains it.
        archive.branch(TRUNK, "good", Some(39 * DAY)).unwrap();
        let refused = archive.branch(TRUNK, "false", Some(40 * DAY));
        assert!(matches!(refused, Err(SaveError::Corrupt)));
        archive.branches.remove("good");
        assert_eq!(archive, before);
    }

    #[test]
    fn impossible_requests_are_refused() {
        let mut archive = Archive::new(run(1, &[], DAY));
        for asked in [-1, DAY + 1] {
            assert!(matches!(
                archive.branch(TRUNK, "x", Some(asked)),
                Err(SaveError::BadBranchPoint { asked: a, head: DAY }) if a == asked
            ));
        }
        assert!(matches!(
            archive.branch(TRUNK, TRUNK, None),
            Err(SaveError::BranchExists(_))
        ));
        let missing = |r: Result<(), SaveError>| matches!(r, Err(SaveError::NoSuchBranch(_)));
        assert!(missing(archive.branch("nope", "x", None)));
        assert!(missing(archive.put("nope", Sim::new(1))));
        assert!(missing(archive.sim("nope").map(drop)));
        assert!(missing(archive.diff(TRUNK, "nope").map(drop)));
        assert_eq!(archive.branches.len(), 1);
    }

    #[test]
    fn put_only_accepts_a_continuation() {
        let mut archive = Archive::new(run(1, &[(HOUR, GIFT)], DAY));
        for stranger in [
            run(2, &[(HOUR, GIFT)], 2 * DAY),
            run(1, &[(HOUR, GIFT)], HOUR),
            run(1, &[(HOUR, RAIN)], 2 * DAY),
        ] {
            assert!(matches!(
                archive.put(TRUNK, stranger),
                Err(SaveError::Corrupt)
            ));
        }
        let next = run(1, &[(HOUR, GIFT)], 2 * DAY);
        archive.put(TRUNK, next.clone()).unwrap();
        assert_eq!(archive.sim(TRUNK).unwrap(), next);
    }

    #[test]
    fn diff_starts_where_shared_history_ends() {
        let mut archive = Archive::new(run(5, &[], 12 * MONTH));
        let m = MONTH;
        archive.branch(TRUNK, "child", Some(6 * m)).unwrap();
        archive.branch(TRUNK, "sibling", Some(4 * m)).unwrap();
        advance_branch(&mut archive, "child", 4 * m); // to month 10
        archive.branch("child", "grandchild", Some(8 * m)).unwrap();
        // Branches from before its own parent existed.
        archive.branch("child", "early", Some(2 * m)).unwrap();
        for name in ["sibling", "grandchild", "early"] {
            advance_branch(&mut archive, name, 7 * m); // to 11, 15 and 9
        }

        for (a, b, split, end) in [
            (TRUNK, "child", 6, 10),
            ("child", "sibling", 4, 10),
            ("child", "grandchild", 8, 10),
            (TRUNK, "grandchild", 6, 12),
            ("sibling", "grandchild", 4, 11),
            ("child", "early", 2, 9),
            (TRUNK, "early", 2, 9),
            ("grandchild", "early", 2, 9),
            ("child", "child", 10, 10),
        ] {
            for (a, b) in [(a, b), (b, a)] {
                let diff = archive.diff(a, b).unwrap();
                assert_eq!(diff.split_at, split * m, "{a} {b}");
                let ticks: Vec<_> = diff.rows.iter().map(|r| r.tick).collect();
                let expected: Vec<_> = (split + 1..=end).map(|n| n * m).collect();
                assert_eq!(ticks, expected, "{a} {b}");
                assert!(diff.rows.iter().all(|r| r.a.tick == r.b.tick));
            }
        }
    }

    #[test]
    fn diff_pairs_each_side_with_its_own_months() {
        let mut archive = Archive::new(run(5, &[], MONTH));
        archive.branch(TRUNK, "fed", None).unwrap();
        let mut fed = archive.sim("fed").unwrap();
        fed.apply(Command::GiftGrain { tons: 500 });
        fed.advance(MONTH);
        archive.put("fed", fed).unwrap();
        advance_branch(&mut archive, TRUNK, MONTH);
        let diff = archive.diff("fed", TRUNK).unwrap();
        assert_eq!(diff.rows.len(), 1);
        assert!(diff.rows[0].a.granary_grams > diff.rows[0].b.granary_grams);
    }

    #[test]
    fn foreign_and_versioned_files_are_told_apart() {
        assert!(matches!(Archive::from_bytes(b""), Err(SaveError::NotASave)));
        assert!(matches!(
            Archive::from_bytes(b"PK\x03\x04 a zip file"),
            Err(SaveError::NotASave)
        ));
        let mut newer = SAVED.clone();
        newer[8..12].copy_from_slice(&(VERSION + 1).to_le_bytes());
        assert!(matches!(
            Archive::from_bytes(&newer),
            Err(SaveError::Version { found }) if found == VERSION + 1
        ));
    }

    #[test]
    fn trailing_bytes_are_corrupt_even_with_a_matching_checksum() {
        let mut longer = SAVED.clone();
        longer.push(0);
        reseal(&mut longer);
        assert!(matches!(
            Archive::from_bytes(&longer),
            Err(SaveError::Corrupt)
        ));
    }

    #[test]
    fn well_formed_files_with_impossible_content_are_corrupt() {
        type Forgery = fn(&mut Archive);
        let forgeries: [Forgery; 7] = [
            |a| {
                let world = &mut a.branches.get_mut("other").unwrap().world;
                let nobody = PersonId(world.people.len() as u32);
                world
                    .events
                    .push(world.tick, EventKind::Founding, &[], &[nobody], None, false);
            },
            |a| a.branches.get_mut("other").unwrap().parent = Some("other".into()),
            |a| a.branches.get_mut("other").unwrap().parent = Some("gone".into()),
            |a| a.branches.get_mut("other").unwrap().parent = None,
            |a| a.branches.get_mut("other").unwrap().branched_at = -1,
            |a| a.branches.get_mut("other").unwrap().world.seed += 1,
            |a| {
                let world = &mut a.branches.get_mut(TRUNK).unwrap().world;
                world.residents.push(PersonId(u32::MAX));
            },
        ];
        for (i, forge) in forgeries.iter().enumerate() {
            let mut archive = Archive::from_bytes(&SAVED).unwrap();
            forge(&mut archive);
            let read = Archive::from_bytes(&archive.to_bytes());
            assert!(matches!(read, Err(SaveError::Corrupt)), "forgery {i}");
        }
    }

    #[test]
    fn writing_replaces_the_file_and_leaves_nothing_else() {
        let dir = TempDir::new("write");
        let path = dir.0.join("world.kepler");
        let mut archive = Archive::new(eventful());
        archive.write(&path).unwrap();
        advance_branch(&mut archive, TRUNK, DAY);
        archive.write(&path).unwrap();
        assert_eq!(Archive::read(&path).unwrap(), archive);
        assert_eq!(dir.entries(), ["world.kepler"]);
    }

    #[test]
    fn a_failed_write_cleans_up() {
        let dir = TempDir::new("fail");
        let path = dir.0.join("taken");
        fs::create_dir_all(path.join("inside")).unwrap();
        let archive = Archive::new(Sim::new(1));
        assert!(matches!(archive.write(&path), Err(SaveError::Io(_))));
        assert_eq!(dir.entries(), ["taken"]);
        assert!(matches!(
            archive.write(Path::new("..")),
            Err(SaveError::Io(_))
        ));
    }

    proptest! {
        #[test]
        fn random_bytes_are_refused(noise in prop::collection::vec(any::<u8>(), 0..600)) {
            prop_assert!(Archive::from_bytes(&noise).is_err());
            // The same noise as a payload with a valid header and checksum.
            let mut sealed = SAVED[..PAYLOAD_AT].to_vec();
            sealed.extend(&noise);
            reseal(&mut sealed);
            prop_assert!(matches!(Archive::from_bytes(&sealed), Err(SaveError::Corrupt)));
        }

        #[test]
        fn any_damaged_byte_is_noticed(at in any::<prop::sample::Index>(), flip in 1u8..) {
            let mut bytes = SAVED.clone();
            let at = at.index(bytes.len());
            bytes[at] ^= flip;
            prop_assert!(Archive::from_bytes(&bytes).is_err());
        }

        #[test]
        fn any_truncation_is_noticed(len in any::<prop::sample::Index>()) {
            prop_assert!(Archive::from_bytes(&SAVED[..len.index(SAVED.len())]).is_err());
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
            reseal(&mut bytes);
            if let Ok(archive) = Archive::from_bytes(&bytes) {
                for name in archive.branches.keys() {
                    let sim = archive.sim(name).unwrap();
                    sim.hash();
                    archive.diff(TRUNK, name).unwrap();
                }
            }
        }
    }
}
