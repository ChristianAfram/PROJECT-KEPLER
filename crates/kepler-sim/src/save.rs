//! Versioned saves and timeline branches.
//!
//! A file holds one [`Archives`]: every branch of one world, each with its
//! complete history. The world is one land ([`Archive`]) or all four
//! ([`RealmArchive`]), and the magic says which. Layout: 8-byte magic, `u32` LE
//! version, blake3 of the payload (32 bytes), postcard payload. A file that is not exactly that is
//! refused with a [`SaveError`]; no input makes loading panic.
//!
//! Branching at an earlier tick replays seed and commands. The replayed
//! commands, events and months must equal the parent's own record up to that
//! tick, otherwise the branch is refused rather than given a false history.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::clock::{Date, MONTH, Tick};
use crate::commands::{LoggedCommand, MAX_FEVER, MAX_OPEN_MONTHS, Mark, Powers, Recent};
use crate::customs::{CustomKind, Customs};
use crate::events::{self, EventKind, EventLog};
use crate::gods::{self, Beliefs, Gods, WithGods};
use crate::homeland::Homeland;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Book, Census, Food, Money, Water};
use crate::locale::Locale;
use crate::people::{Household, Person, Place};
use crate::realm::{Realm, Registers};
use crate::road::{Identity, Journey, Load, Road, longest_way};
use crate::sim::Sim;
use crate::systems::fever::LONGEST_COURSE;
use crate::ties::Ties;
use crate::works::{Stage, WHOLE, Works};
use crate::world::{
    AgricultureState, EconomyState, HydrologyState, Land, LivingsState, MonthRow, MonthTally,
    WeatherState, World,
};

/// Bump whenever the layout of `World` changes. Old files are refused, never
/// misread. A change to how a system behaves keeps old files loadable, but
/// they can then no longer be branched at an earlier tick, unless the change
/// waits for a tick that the world remembers, like [`Works::since`].
///
/// Version 5 brought realms. A land alone is written as in version 4, with
/// accounts for the road added at the end of its books, so those files still load.
/// Version 6 brought [`World::powers`]: what older versions wrote is read as
/// [`Timeline::BeforePowers`], without them.
/// Version 7 brought [`World::works`]. A world of version 6 has none and begins to
/// build after the tick at which it is loaded.
/// Version 8 brought [`World::gods`]. Older worlds have none and get none.
/// Version 9 brought [`World::ties`], which no older world has, and weighs losses of
/// faith (`gods::read_old`).
/// Version 11 brought what other settlements do to one: new kinds of events, after all
/// older ones, and accounts that a book gets when it first uses them. What version 9
/// wrote is a file of version 11 as it stands, and nothing ever wrote a version 10.
pub const VERSION: u32 = 11;
const NEVER: u32 = 10;
const BEFORE_ROADS: u32 = 4;
const BEFORE_POWERS: u32 = 5;
const BEFORE_WORKS: u32 = 6;
const BEFORE_GODS: u32 = 7;
const BEFORE_TIES: u32 = 8;
const BEFORE_DUES: u32 = 9;
pub const TRUNK: &str = "main";

const MAGIC_LEN: usize = 8;
const CHECKSUM_AT: usize = MAGIC_LEN + 4;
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
    /// A world of many: see [`crate::continent::keep`].
    VersionOfMany {
        found: u32,
    },
    /// Its planet was made by other rules: this program would make another one.
    AnotherPlanet,
    /// Lived again from its founding the world came out differently: it was begun
    /// under the rules of an older version. It can only be continued.
    OlderRules,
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
            Self::VersionOfMany { found } => write!(
                f,
                "this world of many villages has format version {found}, but this program \
                 only reads up to version {}",
                crate::continent::keep::VERSION
            ),
            Self::AnotherPlanet => write!(
                f,
                "this world lies on a planet that this version of KEPLER would make \
                 differently, so it cannot be opened"
            ),
            Self::Corrupt => write!(
                f,
                "the saved history is damaged or does not match this version of the simulation, \
                 so it was not used"
            ),
            Self::OlderRules => write!(
                f,
                "this world was begun with an older version of KEPLER, and its past cannot be \
                 lived again in this one. It can still be continued"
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

/// What a save file can hold: a world with its complete history.
pub trait Timeline: Clone + Serialize + DeserializeOwned {
    /// The handle with which it is run on.
    type Sim;
    const MAGIC: [u8; MAGIC_LEN];
    /// The oldest version of this program whose files can be read.
    const OLDEST: u32;
    /// What versions up to 5 wrote.
    type BeforePowers: DeserializeOwned + Into<Self>;
    /// What version 6 wrote.
    type BeforeWorks: DeserializeOwned + Into<Self>;
    /// What version 7 wrote.
    type BeforeGods: DeserializeOwned + Into<Self>;
    /// What version 8 wrote.
    type BeforeTies: DeserializeOwned + Into<Self>;

    fn open(self) -> Self::Sim;
    fn close(sim: Self::Sim) -> Self;
    fn tick(&self) -> Tick;
    /// Whether both began as the same world.
    fn same_founding(&self, other: &Self) -> bool;
    /// Is `new` a later (or the same) state of the history that `self` records?
    fn continues_in(&self, new: &Self) -> bool;
    /// The world at an earlier tick, rebuilt from seed and commands and checked
    /// against everything recorded up to then.
    fn replay(&self, at: Tick) -> Result<Self, SaveError>;
    /// Bring what an older version wrote up to date.
    fn update(&mut self);
    /// See [`Works::since`].
    fn build_after(&mut self, tick: Tick);
    /// Whether every id and account the rest of the crate indexes with exists.
    fn is_sound(&self) -> bool;
    /// Restore what is not saved, once it is known to be sound.
    fn wake(&mut self);
}

/// One timeline. Its history is self-contained, parent included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Branch<W = World> {
    pub parent: Option<String>,
    pub branched_at: Tick,
    pub world: W,
}

/// Everything in one save file: every branch of one world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Archives<W> {
    pub branches: BTreeMap<String, Branch<W>>,
}

/// The branches of a world of one land.
pub type Archive = Archives<World>;
/// The branches of a world of all four lands.
pub type RealmArchive = Archives<Realm>;

/// A save file of either kind.
#[derive(Clone, Debug, PartialEq)]
pub enum Saved {
    Land(Archive),
    Realm(RealmArchive),
}

impl Saved {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        if bytes.starts_with(&Realm::MAGIC) {
            RealmArchive::from_bytes(bytes).map(Self::Realm)
        } else {
            Archive::from_bytes(bytes).map(Self::Land)
        }
    }

    pub fn read(path: &Path) -> Result<Self, SaveError> {
        Self::from_bytes(&fs::read(path)?)
    }

    pub fn write(&self, path: &Path) -> Result<(), SaveError> {
        match self {
            Self::Land(archive) => archive.write(path),
            Self::Realm(archive) => archive.write(path),
        }
    }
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

/// A world of one land, and all four, as an older version wrote them. The parts
/// that came later are left empty.
macro_rules! written_by {
    ($module:ident [$beliefs:meta] { $($missing:ident: $kind:ty),* } { $($(#[$how:meta])? $there:ident: $has:ty),* }) => {
        mod $module {
            use super::*;

            #[derive(Deserialize)]
            #[serde(remote = "World")]
            struct Then {
                seed: u64,
                homeland: Homeland,
                tick: Tick,
                land: Land,
                weather: WeatherState,
                hydrology: HydrologyState,
                agriculture: AgricultureState,
                livings: LivingsState,
                economy: EconomyState,
                customs: Customs,
                people: Vec<Person>,
                households: Vec<Household>,
                holders: BTreeMap<u32, HouseholdId>,
                residents: Vec<PersonId>,
                food: Book<Food>,
                water: Book<Water>,
                money: Book<Money>,
                census: Census,
                commands: Vec<LoggedCommand>,
                months: Vec<MonthRow>,
                tally: MonthTally,
                #[serde(deserialize_with = "events::old::read")]
                events: EventLog,
                $($(#[$how])? $there: $has,)*
                $(#[serde(skip)] $missing: $kind,)*
                #[serde(skip)]
                on_a_road: bool,
                #[serde(skip)]
                locale: Option<Locale>,
            }

            #[derive(Deserialize)]
            pub struct OldWorld(#[serde(with = "Then")] World);

            impl From<OldWorld> for World {
                fn from(old: OldWorld) -> Self {
                    old.0
                }
            }

            #[derive(Deserialize)]
            pub struct OldRealm {
                seed: u64,
                lands: Vec<OldWorld>,
                road: Road,
                registers: Registers,
                #[$beliefs]
                beliefs: BTreeMap<Identity, Beliefs>,
            }

            impl From<OldRealm> for Realm {
                fn from(old: OldRealm) -> Self {
                    Self {
                        seed: old.seed,
                        lands: old.lands.into_iter().map(World::from).collect(),
                        road: old.road,
                        registers: old.registers,
                        beliefs: old.beliefs,
                    }
                }
            }
        }
    };
}

written_by!(before_powers [serde(skip)] { powers: Powers, works: Works, gods: Option<Gods>, ties: Option<Ties> } {});
written_by!(before_works [serde(skip)] { works: Works, gods: Option<Gods>, ties: Option<Ties> } { powers: Powers });
written_by!(before_gods [serde(skip)] { gods: Option<Gods>, ties: Option<Ties> } { powers: Powers, works: Works });
written_by!(before_ties [serde(deserialize_with = "gods::read_old_beliefs")] { ties: Option<Ties> } {
    powers: Powers,
    works: Works,
    #[serde(deserialize_with = "gods::read_old")]
    gods: Option<Gods>
});

/// Read an archive in which every world is still an `Old`. One from before there
/// were works begins to build from now on.
fn read_old<Old, W>(payload: &[u8], works: bool) -> postcard::Result<(Archives<W>, &[u8])>
where
    Old: DeserializeOwned + Into<W>,
    W: Timeline,
{
    let (old, rest) = postcard::take_from_bytes::<Archives<Old>>(payload)?;
    let branches = old.branches.into_iter().map(|(name, old)| {
        let mut world: W = old.world.into();
        world.update();
        if !works {
            let now = world.tick();
            world.build_after(now.max(1));
        }
        let branch = Branch {
            parent: old.parent,
            branched_at: old.branched_at,
            world,
        };
        (name, branch)
    });
    let branches = branches.collect();
    Ok((Archives { branches }, rest))
}

impl Archive {
    /// Compare two branches from the last tick at which their common ancestry
    /// proves them identical, up to the end of the shorter one.
    pub fn diff(&self, a: &str, b: &str) -> Result<Diff, SaveError> {
        self.compare(a, b, |world| world)
    }
}

impl RealmArchive {
    /// The same for one land.
    pub fn diff(&self, a: &str, b: &str, land: Homeland) -> Result<Diff, SaveError> {
        self.compare(a, b, |realm| realm.land(land))
    }
}

impl<W: Timeline> Archives<W> {
    /// A new archive whose trunk is this sim.
    pub fn new(sim: W::Sim) -> Self {
        let trunk = Branch {
            parent: None,
            branched_at: 0,
            world: W::close(sim),
        };
        Self {
            branches: BTreeMap::from([(TRUNK.to_string(), trunk)]),
        }
    }

    /// The head of a branch, ready to run on.
    pub fn sim(&self, branch: &str) -> Result<W::Sim, SaveError> {
        Ok(self.get(branch)?.world.clone().open())
    }

    /// Store a branch's new head. It must continue the stored one: anything
    /// else would falsify what `diff` says about shared history, and is
    /// refused as `Corrupt`.
    pub fn put(&mut self, branch: &str, sim: W::Sim) -> Result<(), SaveError> {
        let stored = self
            .branches
            .get_mut(branch)
            .ok_or_else(|| SaveError::NoSuchBranch(branch.to_string()))?;
        let world = W::close(sim);
        if !stored.world.continues_in(&world) {
            return Err(SaveError::Corrupt);
        }
        stored.world = world;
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
        let head = origin.tick();
        let at = at.unwrap_or(head);
        if !(0..=head).contains(&at) {
            return Err(SaveError::BadBranchPoint { asked: at, head });
        }
        let world = if at == head {
            origin.clone()
        } else {
            origin.replay(at)?
        };
        let branch = Branch {
            parent: Some(parent.to_string()),
            branched_at: at,
            world,
        };
        self.branches.insert(name.to_string(), branch);
        Ok(())
    }

    fn compare(&self, a: &str, b: &str, land: impl Fn(&W) -> &World) -> Result<Diff, SaveError> {
        let split_at = self.split(a, b)?;
        let months = |branch| Ok::<_, SaveError>(&land(&self.get(branch)?.world).months);
        let of_b: BTreeMap<Tick, _> = months(b)?.iter().map(|m| (m.tick, *m)).collect();
        let rows = months(a)?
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
        head.extend_from_slice(&W::MAGIC);
        head.extend_from_slice(&VERSION.to_le_bytes());
        head.resize(PAYLOAD_AT, 0);
        let mut bytes = postcard::to_extend(self, head).expect("archives serialise");
        let checksum = blake3::hash(&bytes[PAYLOAD_AT..]);
        bytes[CHECKSUM_AT..PAYLOAD_AT].copy_from_slice(checksum.as_bytes());
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        let rest = bytes.strip_prefix(&W::MAGIC).ok_or(SaveError::NotASave)?;
        let (version, rest) = rest.split_first_chunk::<4>().ok_or(SaveError::Corrupt)?;
        let found = u32::from_le_bytes(*version);
        if !(W::OLDEST..=VERSION).contains(&found) || found == NEVER {
            return Err(SaveError::Version { found });
        }
        let (checksum, payload) = rest.split_first_chunk::<32>().ok_or(SaveError::Corrupt)?;
        if blake3::hash(payload) != *checksum {
            return Err(SaveError::Corrupt);
        }
        let read = match found {
            ..=BEFORE_POWERS => read_old::<W::BeforePowers, W>(payload, false),
            BEFORE_WORKS => read_old::<W::BeforeWorks, W>(payload, false),
            BEFORE_GODS => read_old::<W::BeforeGods, W>(payload, true),
            BEFORE_TIES => read_old::<W::BeforeTies, W>(payload, true),
            _ => postcard::take_from_bytes(payload),
        };
        let (mut archive, trailing): (Self, _) = read.map_err(|_| SaveError::Corrupt)?;
        // The checksum only catches accidents, so the content is checked too.
        // This must come first: rebuilding the index trusts person ids.
        if !trailing.is_empty() || !archive.is_sound() {
            return Err(SaveError::Corrupt);
        }
        for branch in archive.branches.values_mut() {
            branch.world.wake();
        }
        Ok(archive)
    }

    /// Write atomically: a crash leaves the old file or the new one. What could
    /// not be read again never replaces a file that can.
    pub fn write(&self, path: &Path) -> Result<(), SaveError> {
        let bytes = self.to_bytes();
        Self::from_bytes(&bytes)?;
        replace(path, &bytes)
    }

    pub fn read(path: &Path) -> Result<Self, SaveError> {
        Self::from_bytes(&fs::read(path)?)
    }

    fn get(&self, branch: &str) -> Result<&Branch<W>, SaveError> {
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
        let mut shared = here.world.tick();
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
                    && born_within(branch.world.tick())
                    && parent.flatten().is_none_or(|p| {
                        born_within(p.world.tick()) && p.world.same_founding(&branch.world)
                    })
                    && branch.world.is_sound()
            })
    }
}

impl Timeline for World {
    type Sim = Sim;
    const MAGIC: [u8; MAGIC_LEN] = *b"KEPLERSV";
    const OLDEST: u32 = BEFORE_ROADS;
    type BeforePowers = before_powers::OldWorld;
    type BeforeWorks = before_works::OldWorld;
    type BeforeGods = before_gods::OldWorld;
    type BeforeTies = before_ties::OldWorld;

    fn open(self) -> Sim {
        Sim::from_world(self)
    }

    fn close(sim: Sim) -> Self {
        sim.into_world()
    }

    fn tick(&self) -> Tick {
        self.tick
    }

    fn same_founding(&self, other: &Self) -> bool {
        self.seed == other.seed
            && self.homeland == other.homeland
            && self.customs.tradition == other.customs.tradition
            && self.gods.is_some() == other.gods.is_some()
            && self.ties.is_some() == other.ties.is_some()
    }

    fn continues_in(&self, new: &Self) -> bool {
        self.same_founding(new)
            && new.tick >= self.tick
            && new.commands.starts_with(&self.commands)
            && new.months.starts_with(&self.months)
            && new.events.len() >= self.events.len()
            && self
                .events
                .iter()
                .zip(new.events.iter())
                .all(|(o, n)| o == n)
    }

    fn replay(&self, at: Tick) -> Result<Self, SaveError> {
        let (tradition, gods) = (self.customs.tradition, with_gods(self));
        let sim = Sim::found_among(self.homeland, self.seed, tradition, gods);
        let mut world = sim.into_world();
        world.bind(self.bonds());
        world.build_after(self.works.since);
        let mut sim = Sim::from_world(world);
        for logged in self.commands.iter().take_while(|c| c.tick <= at) {
            sim.advance(logged.tick - sim.world().tick);
            sim.apply(logged.command);
        }
        sim.advance(at - sim.world().tick);
        let mut past = sim.into_world();
        if !recorded(self, &past, at) {
            return Err(SaveError::OlderRules);
        }
        // From here on it is another world, and builds like any other.
        past.build_after(self.works.since.min(at.max(1)));
        Ok(past)
    }

    fn update(&mut self) {
        self.food.add_new_accounts();
        self.money.add_new_accounts();
    }

    fn build_after(&mut self, tick: Tick) {
        if tick > 0 {
            self.begun_before_works(tick);
        }
    }

    fn is_sound(&self) -> bool {
        references_resolve(self)
    }

    fn wake(&mut self) {
        self.events.rebuild_index();
    }
}

fn with_gods(world: &World) -> WithGods {
    match world.gods {
        Some(_) => WithGods::On,
        None => WithGods::Off,
    }
}

/// Whether `past` is what `origin` recorded of itself up to `at`.
fn recorded(origin: &World, past: &World, at: Tick) -> bool {
    let commands = origin.commands.iter().take_while(|c| c.tick <= at);
    let events = origin.events.iter().take_while(|e| e.tick <= at);
    let months = origin.months.iter().take_while(|m| m.tick <= at);
    past.tick == at
        && commands.eq(&past.commands)
        && events.eq(past.events.iter())
        && months.eq(&past.months)
}

impl Timeline for Realm {
    type Sim = Self;
    const MAGIC: [u8; MAGIC_LEN] = *b"KEPLERRM";
    const OLDEST: u32 = BEFORE_POWERS;
    type BeforePowers = before_powers::OldRealm;
    type BeforeWorks = before_works::OldRealm;
    type BeforeGods = before_gods::OldRealm;
    type BeforeTies = before_ties::OldRealm;

    fn open(self) -> Self {
        self
    }

    fn close(sim: Self) -> Self {
        sim
    }

    fn tick(&self) -> Tick {
        Realm::tick(self)
    }

    fn same_founding(&self, other: &Self) -> bool {
        let lands = self.lands.iter().zip(&other.lands);
        self.seed == other.seed
            && self.road.roads == other.road.roads
            && lands.into_iter().all(|(a, b)| a.same_founding(b))
    }

    fn continues_in(&self, new: &Self) -> bool {
        let lands = self.lands.iter().zip(&new.lands);
        self.same_founding(new) && lands.into_iter().all(|(old, new)| old.continues_in(new))
    }

    fn replay(&self, at: Tick) -> Result<Self, SaveError> {
        let tradition = self.lands[0].customs.tradition;
        let (gods, ties) = (with_gods(&self.lands[0]), self.lands[0].bonds());
        let past = Realm::found_among(self.seed, tradition, self.road.roads, gods);
        let mut past = past.with_ties(ties);
        let since = self.lands[0].works.since;
        past.build_after(since);
        // Commands to different lands at one tick do not touch each other.
        let given = self.lands.iter().flat_map(|w| {
            let logged = w.commands.iter().take_while(|c| c.tick <= at);
            logged.map(|c| (c.tick, w.homeland, c.command))
        });
        let mut given: Vec<_> = given.collect();
        given.sort_by_key(|(tick, ..)| *tick);
        for (tick, land, command) in given {
            past.advance(tick - Realm::tick(&past));
            past.apply(land, command);
        }
        past.advance(at - Realm::tick(&past));
        let mut lands = self.lands.iter().zip(&past.lands);
        if !lands.all(|(origin, past)| recorded(origin, past, at)) {
            return Err(SaveError::OlderRules);
        }
        past.build_after(since.min(at.max(1)));
        Ok(past)
    }

    fn update(&mut self) {
        self.lands.iter_mut().for_each(Timeline::update);
    }

    fn build_after(&mut self, tick: Tick) {
        let lands = self.lands.iter_mut();
        lands.for_each(|w| w.build_after(tick));
    }

    fn is_sound(&self) -> bool {
        self.lands.iter().map(|w| w.homeland).eq(Homeland::ALL)
            && self.lands.iter().all(|w| {
                w.is_sound()
                    && w.tick == self.lands[0].tick
                    && w.customs.tradition == self.lands[0].customs.tradition
                    && w.works.since == self.lands[0].works.since
                    && w.gods.is_some() == self.has_gods()
                    && w.ties.is_some() == self.lands[0].ties.is_some()
                    && w.events.iter().all(|e| {
                        e.kind
                            .far_cause()
                            .is_none_or(|far| self.event(far).is_some())
                    })
            })
            && self.road.food.is_possible()
            && self.road.money.is_possible()
            && self.road.under_way.iter().all(|j| self.is_possible(j))
            && self.registers_resolve()
            && self.beliefs_are_possible()
    }

    fn wake(&mut self) {
        self.lands.iter_mut().for_each(Timeline::wake);
        Realm::wake(self);
    }
}

impl Realm {
    /// Every reason for a belief is in the log of some land, and those on the road
    /// have theirs with them.
    fn beliefs_are_possible(&self) -> bool {
        let at_home = self.lands.iter().filter_map(|w| w.gods.as_ref());
        let at_home = at_home.flat_map(|g| g.faith.values());
        let mut every = at_home.chain(self.beliefs.values()).flatten();
        let travellers: BTreeSet<_> = self.road.people().map(|t| t.who).collect();
        let travellers = travellers.into_iter().filter(|_| self.has_gods());
        every.all(|f| {
            let there = |why| self.event(why).is_some();
            f.reasons().all(there)
        }) && self.beliefs.keys().copied().eq(travellers)
    }

    fn is_possible(&self, journey: &Journey) -> bool {
        let days = longest_way(journey.from, journey.to);
        journey.from != journey.to
            && journey.food >= 0
            && journey.money >= 0
            && (self.lands[0].tick..=journey.set_out + days * crate::clock::DAY)
                .contains(&journey.arrives)
            && self.land(journey.from).events.get(journey.event).is_some()
            && journey.people().iter().all(|t| {
                let kin = [Some(t.who), t.mother, t.father, t.partner];
                kin.into_iter().flatten().all(|k| self.find(k).is_some())
            })
            && journey.family().is_none_or(|f| {
                // Whoever was turned away is on the way back to their own land.
                let own = match journey.load {
                    Load::FamilyHome(_) => journey.to,
                    _ => journey.from,
                };
                !f.people.is_empty()
                    && f.customs
                        .iter()
                        .all(|c| self.land(own).events.get(c.event).is_some())
                    && f.drawn_by
                        .is_none_or(|e| self.land(journey.to).events.get(e).is_some())
            })
    }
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
        && powers_are_possible(&world.powers, world)
        && memories_are_possible(world)
        && works_are_possible(world)
        && gods_are_possible(world)
        && world.ties.as_ref().is_none_or(|t| t.is_possible(world))
        && world.food.is_possible()
        && world.water.is_possible()
        && world.money.is_possible()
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

fn powers_are_possible(powers: &Powers, world: &World) -> bool {
    let event = |e: EventId| e.index() < world.events.len();
    let severe = |s: u32| (1..=MAX_FEVER).contains(&s);
    // Each order opens the stores from the end of the one before it at the latest.
    let longest_open = powers.open_stores.len() as Tick * Tick::from(MAX_OPEN_MONTHS) * MONTH;
    let to_come = |until: Tick, most: Tick| until >= 0 && until - world.tick <= most;
    powers
        .open_stores
        .iter()
        .all(|o| event(o.event) && to_come(o.until, longest_open))
        && powers
            .fevers
            .iter()
            .all(|f| event(f.event) && severe(f.severity) && (0..=world.tick).contains(&f.since))
        && powers.ill.iter().all(|i| {
            let person = world.people.get(i.person.index());
            event(i.event)
                && severe(i.severity)
                && to_come(i.until, LONGEST_COURSE)
                && person.is_some_and(Person::is_resident)
        })
}

fn works_are_possible(world: &World) -> bool {
    let works = &world.works;
    let event = |e: EventId| e.index() < world.events.len();
    let person = |p: PersonId| p.index() < world.people.len();
    let past = |t: Tick| (0..=world.tick).contains(&t);
    let plot = |p: u32| p < world.land.home_plots;
    if works.labour < 0 || !(0..=world.tick.max(1)).contains(&works.since) {
        return false;
    }
    works.built.iter().enumerate().all(|(i, w)| {
        w.nth < w.kind.most()
            && works.built[..i]
                .iter()
                .all(|o| (o.kind, o.nth) != (w.kind, w.nth))
            && past(w.since)
            && (0..=WHOLE).contains(&w.condition)
            && w.done >= 0
            && w.wanted >= 0
            && event(w.begun)
            && event(w.event)
            && w.champion.is_none_or(person)
    }) && works
        .built
        .iter()
        .filter(|w| w.stage == Stage::Building)
        .count()
        <= 1
        && works
            .idea
            .is_none_or(|i| person(i.person) && event(i.event) && past(i.since))
        && works.burnt.iter().enumerate().all(|(i, b)| {
            let burned = world.events.get(b.event);
            plot(b.plot)
                && b.left >= 0
                && burned.is_some_and(|e| e.kind == EventKind::HouseBurned)
                && works.burnt[..i].iter().all(|o| o.plot != b.plot)
        })
        && world.events.iter().all(|e| match e.kind {
            EventKind::WorkBegun { work, nth, .. }
            | EventKind::WorkFinished { work, nth, .. }
            | EventKind::WorkWorn { work, nth }
            | EventKind::WorkMended { work, nth }
            | EventKind::WorkRuined { work, nth } => nth < work.most(),
            // A work never leaves the list, so what was struck is still there.
            EventKind::LightningStruck { mark } => match mark {
                Mark::Home(struck) => plot(struck),
                Mark::Work(index) => (index as usize) < works.built.len(),
                Mark::Store => true,
            },
            EventKind::StoreBurned { grams } => grams > 0,
            EventKind::FeudBegan { with }
            | EventKind::FeudTakenUp { with }
            | EventKind::FeudEnded { with, .. } => with.index() < world.households.len(),
            _ => true,
        })
}

fn gods_are_possible(world: &World) -> bool {
    let shrines = world.gods.as_ref().map_or(0, |g| g.shrines.len());
    let shrine = |s: u32| (s as usize) < shrines;
    world.gods.as_ref().is_none_or(|g| g.is_possible(world))
        && world.events.iter().all(|e| match e.kind {
            EventKind::Credited { what, .. } => what < e.id,
            EventKind::ShrineBegun { shrine: s, .. }
            | EventKind::ShrineFinished { shrine: s, .. }
            | EventKind::ShrineWorn { shrine: s, .. }
            | EventKind::ShrineRuined { shrine: s, .. }
            | EventKind::FeastHeld {
                shrine: Some(s), ..
            } => shrine(s),
            _ => true,
        })
        && world.people.iter().all(|p| match p.place {
            Place::Shrine(s) => shrine(s),
            _ => true,
        })
}

/// What is remembered because it may still be felt happened, and not later than now.
fn memories_are_possible(world: &World) -> bool {
    let economy = &world.economy;
    let lists = [
        &world.powers.silver,
        &world.weather.rain_commands,
        &world.livings.hauls,
        &economy.gifts,
        &economy.mouths_gone,
        &economy.mouths_come,
    ];
    lists.into_iter().flatten().all(|r: &Recent| {
        r.event.index() < world.events.len() && (0..=world.tick).contains(&r.tick)
    })
}

/// Write beside the old file, then put the new one in its place.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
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
    let written = write_synced(&temp, bytes).and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        // The first error is the one worth reporting.
        let _ = fs::remove_file(&temp);
    }
    Ok(written?)
}

/// A world that stands in a file of many, written by that version of this module.
/// Whoever raises [`VERSION`] reads the older ones here as [`Archives::from_bytes`]
/// does. The first file of many had worlds of version 8.
pub(crate) fn read_world(bytes: &[u8], version: u32) -> Result<World, SaveError> {
    let mut world: World = match version {
        BEFORE_TIES => crate::parts::read::<before_ties::OldWorld>(bytes)?.into(),
        BEFORE_DUES | VERSION => crate::parts::read(bytes)?,
        found => return Err(SaveError::Version { found }),
    };
    // This must come first: rebuilding the index trusts person ids.
    if !world.is_sound() {
        return Err(SaveError::Corrupt);
    }
    world.wake();
    Ok(world)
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
    use crate::coarse::log::{Due, Told};
    use crate::commands::{Command, Fever, OpenStores};
    use crate::events::EventKind;
    use crate::ids::SettlementId;
    use crate::works::Burnt;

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

    /// The same world, had it been taken up today from an older version's file.
    fn begun_before_works(sim: Sim) -> Sim {
        let mut world = sim.into_world();
        world.build_after(world.tick);
        Sim::from_world(world)
    }

    #[test]
    fn a_land_saved_before_there_were_roads_still_loads() {
        // `new --seed 3 --land desert` and `run --days 40` by the last build that
        // wrote version 4.
        let old = include_bytes!("../tests/data/desert.v4");
        assert_eq!(old[MAGIC_LEN..CHECKSUM_AT], BEFORE_ROADS.to_le_bytes());
        let Ok(Saved::Land(archive)) = Saved::from_bytes(old) else {
            panic!("not read as one land");
        };
        let mut then = Sim::found(Homeland::Desert, 3);
        then.advance(40 * DAY);
        let mut then = begun_before_works(then);
        let mut loaded = archive.sim(TRUNK).unwrap();
        assert_eq!(loaded, then);
        assert_eq!(loaded.world().audit(), Vec::<String>::new());
        loaded.advance(20 * DAY);
        then.advance(20 * DAY);
        assert_eq!(loaded.hash(), then.hash());
        // Written again it is a file of today.
        let bytes = archive.to_bytes();
        assert_eq!(bytes[MAGIC_LEN..CHECKSUM_AT], VERSION.to_le_bytes());
        assert_eq!(Archive::from_bytes(&bytes).unwrap(), archive);
    }

    /// `new --seed 3 --land woods`, `run --days 40`, `do cold 1`, `run --days 25`
    /// by the last build that wrote version 5.
    #[test]
    fn a_land_saved_before_the_later_powers_still_loads() {
        let old = include_bytes!("../tests/data/woods.v5");
        assert_eq!(old[MAGIC_LEN..CHECKSUM_AT], BEFORE_POWERS.to_le_bytes());
        let Ok(Saved::Land(mut archive)) = Saved::from_bytes(old) else {
            panic!("not read as one land");
        };
        let mut then = Sim::found(Homeland::Woods, 3);
        then.advance(40 * DAY);
        then.apply(Command::Cold { years: 1 });
        then.advance(10 * DAY);
        let split = begun_before_works(then.clone());
        then.advance(15 * DAY);
        let mut then = begun_before_works(then);
        let mut loaded = archive.sim(TRUNK).unwrap();
        assert_eq!(loaded, then);
        assert_eq!(loaded.world().audit(), Vec::<String>::new());
        for sim in [&mut loaded, &mut then] {
            sim.apply(Command::Fever { severity: 2 });
            sim.advance(200 * DAY);
        }
        assert_eq!(loaded.hash(), then.hash());
        // Its past can still be lived again.
        archive.branch(TRUNK, "past", Some(50 * DAY)).unwrap();
        assert_eq!(archive.sim("past").unwrap().hash(), split.hash());
        let bytes = archive.to_bytes();
        assert_eq!(bytes[MAGIC_LEN..CHECKSUM_AT], VERSION.to_le_bytes());
        assert_eq!(Archive::from_bytes(&bytes).unwrap(), archive);
    }

    /// `new --seed 4 --land all`, `do drought 1 --land desert`,
    /// `do gift-grain 60 --land valley`, `run --days 6` by the same build. A
    /// caravan is on the road.
    #[test]
    fn a_realm_saved_before_the_later_powers_still_loads() {
        let old = include_bytes!("../tests/data/realm.v5");
        assert_eq!(old[MAGIC_LEN..CHECKSUM_AT], BEFORE_POWERS.to_le_bytes());
        let Ok(Saved::Realm(archive)) = Saved::from_bytes(old) else {
            panic!("not read as a realm");
        };
        let mut then = Realm::found(4, crate::Tradition::Living, crate::Roads::Open);
        then.apply(Homeland::Desert, Command::Drought { years: 1 });
        then.apply(Homeland::Valley, Command::GiftGrain { tons: 60 });
        then.advance(6 * DAY);
        then.build_after(6 * DAY);
        let mut loaded = archive.sim(TRUNK).unwrap();
        assert!(!loaded.road().under_way.is_empty());
        assert!(loaded == then);
        assert_eq!(loaded.audit(), Vec::<String>::new());
        for realm in [&mut loaded, &mut then] {
            realm.apply(Homeland::Snow, Command::OpenStores { months: 3 });
            realm.advance(200 * DAY);
        }
        assert_eq!(loaded.hash(), then.hash());
        let bytes = archive.to_bytes();
        assert_eq!(bytes[MAGIC_LEN..CHECKSUM_AT], VERSION.to_le_bytes());
        assert!(RealmArchive::from_bytes(&bytes).unwrap() == archive);
    }

    /// `new --seed 4 --land all`, `do drought 1 --land desert`,
    /// `do fever 1 --land valley`, `run --days 6` by version 1.0.
    #[test]
    fn a_realm_of_version_1_0_still_loads() {
        let old = include_bytes!("../tests/data/realm.v6");
        assert_eq!(old[MAGIC_LEN..CHECKSUM_AT], BEFORE_WORKS.to_le_bytes());
        let Ok(Saved::Realm(archive)) = Saved::from_bytes(old) else {
            panic!("not read as a realm");
        };
        let mut then = Realm::found(4, crate::Tradition::Living, crate::Roads::Open);
        then.apply(Homeland::Desert, Command::Drought { years: 1 });
        then.apply(Homeland::Valley, Command::Fever { severity: 1 });
        then.advance(6 * DAY);
        // It knew no works, and they begin where it is taken up.
        then.build_after(6 * DAY);
        let mut loaded = archive.sim(TRUNK).unwrap();
        assert!(loaded == then);
        assert!(!loaded.land(Homeland::Valley).powers.fevers.is_empty());
        assert_eq!(loaded.audit(), Vec::<String>::new());
        for realm in [&mut loaded, &mut then] {
            realm.advance(200 * DAY);
        }
        assert_eq!(loaded.hash(), then.hash());
        let bytes = archive.to_bytes();
        assert_eq!(bytes[MAGIC_LEN..CHECKSUM_AT], VERSION.to_le_bytes());
        assert!(RealmArchive::from_bytes(&bytes).unwrap() == archive);
    }

    /// `new --seed 3 --land woods`, `run --days 40`, `do gift-grain 5`, `run --days 25`
    /// by version 1.1.
    #[test]
    fn a_land_of_version_1_1_still_loads_and_has_no_gods() {
        let old = include_bytes!("../tests/data/woods.v7");
        assert_eq!(old[MAGIC_LEN..CHECKSUM_AT], BEFORE_GODS.to_le_bytes());
        let mut archive = Archive::from_bytes(old).unwrap();
        let loaded = archive.sim(TRUNK).unwrap();
        // What that version said of it.
        assert_eq!(loaded.hash().to_string(), "2956365977ed285a");
        assert!(loaded.world().gods.is_none());
        let mut then = Sim::found(Homeland::Woods, 3);
        extend(&mut then, &[(40 * DAY, GIFT)], 65 * DAY);
        assert_eq!(loaded, then);
        archive.branch(TRUNK, "past", Some(50 * DAY)).unwrap();
        let bytes = archive.to_bytes();
        assert_eq!(bytes[MAGIC_LEN..CHECKSUM_AT], VERSION.to_le_bytes());
        assert_eq!(Archive::from_bytes(&bytes).unwrap(), archive);
    }

    #[test]
    fn dues_and_what_is_told_of_them_are_saved() {
        let mut world = run(5, &[], 10 * DAY).world().clone();
        let before = world.hash();
        let grams = world.food.transfer(Food::Granary, Food::Dues, 7000);
        let pence = world.money.transfer(Money::Treasury, Money::Dues, 9);
        let to = SettlementId(4);
        let paid = Told::DuesPaid {
            to,
            due: Due::Head,
            kg: 7,
            pence: 9,
        };
        world.emit(EventKind::Counted(paid), &[EventId(0)]);
        assert_eq!((grams, pence, world.audit()), (7000, 9, Vec::new()));
        assert_ne!(world.hash(), before);
        let archive = Archive::new(Sim::from_world(world.clone()));
        let loaded = Archive::from_bytes(&archive.to_bytes()).unwrap();
        assert_eq!(*loaded.sim(TRUNK).unwrap().world(), world);
    }

    /// `new --seed 4 --land all`, `do drought 1 --land desert`,
    /// `do fever 1 --land valley`, `run --days 6` by version 1.1.
    #[test]
    fn a_realm_of_version_1_1_still_loads_and_has_no_gods() {
        let old = include_bytes!("../tests/data/realm.v7");
        assert_eq!(old[MAGIC_LEN..CHECKSUM_AT], BEFORE_GODS.to_le_bytes());
        let archive = RealmArchive::from_bytes(old).unwrap();
        let loaded = archive.sim(TRUNK).unwrap();
        assert_eq!(loaded.hash().to_string(), "5d8fb150e8200ae2");
        assert!(!loaded.has_gods());
        assert_eq!(loaded.audit(), Vec::<String>::new());
        let mut then = Realm::found(4, crate::Tradition::Living, crate::Roads::Open);
        then.apply(Homeland::Desert, Command::Drought { years: 1 });
        then.apply(Homeland::Valley, Command::Fever { severity: 1 });
        then.advance(6 * DAY);
        assert!(loaded == then);
        let bytes = archive.to_bytes();
        assert!(RealmArchive::from_bytes(&bytes).unwrap() == archive);
    }

    /// Everybody of `past` is called as in the world that remembers them.
    fn same_names(past: &World, now: &World) -> bool {
        let names = |w: &World| -> Vec<_> { w.people.iter().map(|p| p.name()).collect() };
        now.people.len() >= past.people.len() && names(now).starts_with(&names(past))
    }

    /// Whether anything of version 1.1 happened in these years.
    fn builds_in(world: &World, years: std::ops::Range<Tick>) -> bool {
        let years = years.start * YEAR + 1..years.end * YEAR + 1;
        let mut events = world.events.iter().filter(|e| years.contains(&e.tick));
        events.any(|e| {
            matches!(
                e.kind,
                EventKind::IdeaCame { .. } | EventKind::LightningStruck { .. }
            )
        })
    }

    /// `new --seed 5 --land snow`, `run --years 7`, `do fever 2`, `run --years 23`
    /// by version 1.0.
    #[test]
    fn the_past_of_a_land_of_version_1_0_can_be_lived_again() {
        let old = include_bytes!("../tests/data/snow_30_years.v6");
        let mut archive = Archive::from_bytes(old).unwrap();
        let now = archive.sim(TRUNK).unwrap();
        for year in [0, 1, 8, 22, 29] {
            let name = year.to_string();
            archive.branch(TRUNK, &name, Some(year * YEAR)).unwrap();
            let past = archive.sim(&name).unwrap();
            assert!(!builds_in(past.world(), 0..year));
            assert!(same_names(past.world(), now.world()), "year {year}");
        }
        // From there on it builds, and so does the trunk from where it was read.
        let mut early = archive.sim("8").unwrap();
        early.advance_years(22);
        assert!(builds_in(early.world(), 8..30));
        archive.put("8", early).unwrap();
        let mut late = archive.sim(TRUNK).unwrap();
        late.advance_years(20);
        assert!(!builds_in(late.world(), 0..30) && builds_in(late.world(), 30..50));
        archive.put(TRUNK, late).unwrap();
        // The past of both can be lived again, before and after they began to.
        let mut archive = Archive::from_bytes(&archive.to_bytes()).unwrap();
        for (of, year) in [("8", 5), ("8", 25), (TRUNK, 25), (TRUNK, 45)] {
            let name = format!("{of} at {year}");
            archive.branch(of, &name, Some(year * YEAR)).unwrap();
        }
    }

    /// `new --seed 4 --land all`, `run --years 12` by version 1.0.
    #[test]
    fn the_past_of_a_realm_of_version_1_0_can_be_lived_again() {
        let old = include_bytes!("../tests/data/realm_12_years.v6");
        let mut archive = RealmArchive::from_bytes(old).unwrap();
        let mut trunk = archive.sim(TRUNK).unwrap();
        trunk.advance(3 * YEAR);
        archive.put(TRUNK, trunk.clone()).unwrap();
        for year in [5, 11, 14] {
            let name = year.to_string();
            archive.branch(TRUNK, &name, Some(year * YEAR)).unwrap();
            let past = archive.sim(&name).unwrap();
            for (past, now) in past.lands().iter().zip(trunk.lands()) {
                assert!(same_names(past, now), "{} {year}", now.homeland);
            }
        }
    }

    #[test]
    fn a_realm_and_a_land_are_not_taken_for_each_other() {
        let realm = Realm::found(1, crate::Tradition::Living, crate::Roads::Open);
        let bytes = RealmArchive::new(realm).to_bytes();
        assert!(matches!(
            Archive::from_bytes(&bytes),
            Err(SaveError::NotASave)
        ));
        assert!(matches!(
            RealmArchive::from_bytes(&SAVED),
            Err(SaveError::NotASave)
        ));
        assert!(matches!(Saved::from_bytes(&bytes), Ok(Saved::Realm(_))));
        assert!(matches!(Saved::from_bytes(&SAVED), Ok(Saved::Land(_))));
        // There were no realms before version 5.
        let mut old = bytes;
        old[MAGIC_LEN..CHECKSUM_AT].copy_from_slice(&BEFORE_ROADS.to_le_bytes());
        assert!(matches!(
            RealmArchive::from_bytes(&old),
            Err(SaveError::Version {
                found: BEFORE_ROADS
            })
        ));
    }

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
        assert!(matches!(refused, Err(SaveError::OlderRules)));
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
        newer[8..12].copy_from_slice(&NEVER.to_le_bytes());
        assert!(matches!(
            Archive::from_bytes(&newer),
            Err(SaveError::Version { found }) if found == NEVER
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
        let forgeries: [Forgery; 8] = [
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
            |a| {
                let world = &mut a.branches.get_mut(TRUNK).unwrap().world;
                world.food.overdraw(Food::Granary, Food::Eaten);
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
    fn a_fire_that_cannot_have_been_is_refused() {
        type Forgery = fn(&mut World);
        let forgeries: [Forgery; 4] = [
            |w| {
                w.works.burnt.push(Burnt {
                    plot: 0,
                    left: 1,
                    // The founding is no fire.
                    event: EventId(0),
                })
            },
            |w| {
                forged(
                    w,
                    EventKind::LightningStruck {
                        mark: Mark::Home(9_999),
                    },
                )
            },
            |w| {
                forged(
                    w,
                    EventKind::LightningStruck {
                        mark: Mark::Work(0),
                    },
                )
            },
            |w| forged(w, EventKind::StoreBurned { grams: -1 }),
        ];
        for (i, forge) in forgeries.iter().enumerate() {
            let mut archive = Archive::new(busy());
            forge(&mut archive.branches.get_mut(TRUNK).unwrap().world);
            let read = Archive::from_bytes(&archive.to_bytes());
            assert!(matches!(read, Err(SaveError::Corrupt)), "forgery {i}");
        }
    }

    fn forged(world: &mut World, kind: EventKind) {
        world
            .events
            .push(world.tick, kind, &[EventId(0)], &[], None, false);
    }

    /// A world with everything at work whose time a save keeps.
    fn busy() -> Sim {
        let commands = [
            (DAY, Command::OpenStores { months: 24 }),
            (DAY, Command::OpenStores { months: 24 }),
            (40 * DAY, Command::Fever { severity: 3 }),
            (40 * DAY, Command::GiftMoney { pounds: 9 }),
            (40 * DAY, GIFT),
            (40 * DAY, RAIN),
        ];
        run(7, &commands, 50 * DAY)
    }

    #[test]
    fn times_that_cannot_be_are_refused() {
        let remembered = |tick| Recent {
            tick,
            amount: 1,
            event: EventId(0),
        };
        type Forgery = Box<dyn Fn(&mut World)>;
        let mut forgeries: Vec<Forgery> = Vec::new();
        for tick in [Tick::MIN, -1, busy().world().tick + 1, Tick::MAX] {
            let since = Fever {
                since: tick,
                severity: 1,
                event: EventId(0),
            };
            forgeries.push(Box::new(move |w| w.powers.fevers.push(since)));
            let old = remembered(tick);
            forgeries.push(Box::new(move |w| w.powers.silver.push(old)));
            forgeries.push(Box::new(move |w| w.economy.gifts.push(old)));
            forgeries.push(Box::new(move |w| w.economy.mouths_gone.push(old)));
            forgeries.push(Box::new(move |w| w.economy.mouths_come.push(old)));
            forgeries.push(Box::new(move |w| w.livings.hauls.push(old)));
            forgeries.push(Box::new(move |w| w.weather.rain_commands.push(old)));
        }
        for until in [Tick::MIN, -1, 100 * YEAR, Tick::MAX] {
            let stores = OpenStores {
                until,
                given: 0,
                event: EventId(0),
            };
            forgeries.push(Box::new(move |w| w.powers.open_stores.push(stores)));
            forgeries.push(Box::new(move |w| w.powers.ill[0].until = until));
        }
        for (i, forge) in forgeries.iter().enumerate() {
            let mut archive = Archive::new(busy());
            forge(&mut archive.branches.get_mut(TRUNK).unwrap().world);
            let read = Archive::from_bytes(&archive.to_bytes());
            assert!(matches!(read, Err(SaveError::Corrupt)), "forgery {i}");
        }
    }

    #[test]
    fn whatever_the_player_did_can_be_saved_at_any_time() {
        let mut sim = busy();
        for day in 0..900 {
            let archive = Archive::new(sim.clone());
            let read = Archive::from_bytes(&archive.to_bytes());
            assert!(read.is_ok_and(|r| r == archive), "day {day}");
            if day % 60 == 0 {
                sim.apply(Command::OpenStores { months: 24 });
                sim.apply(Command::Fever { severity: 2 });
                sim.apply(Command::GiftMoney { pounds: 1 });
                let archive = Archive::new(sim.clone());
                assert!(Archive::from_bytes(&archive.to_bytes()).is_ok(), "{day}");
            }
            sim.advance(DAY + HOUR);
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
