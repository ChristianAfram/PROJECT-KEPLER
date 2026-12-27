//! A world of many in a file.
//!
//! Layout as in [`crate::save`]: 8-byte magic, `u32` LE version, blake3 of the payload
//! (32 bytes), payload. The magic and the version are its own. The payload is a row of
//! [`parts`](crate::parts): first a [`Card`], so that a list of worlds need not read
//! whole ones, then what cannot be made again. That is every settlement, counted or in
//! full, with its history, and the ways, the trade and the orders; there are no streams of
//! dice, since every throw comes of a seed and a date. The planet is not there: it
//! follows from its seed.
//!
//! Nothing is written that was not read back and found to be the same.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Continent;
use super::trade::Reach;
use crate::clock::Tick;
use crate::ids::SettlementId;
use crate::parts::{Parts, add_row, fill, on_threads, put, row};
use crate::planet::lode::Lodes;
use crate::planet::ways::History;
use crate::planet::{self, CellId, Planet, Ways};
use crate::rules::Rules;
use crate::save::{self, SaveError};
use crate::settlements::{Settlement, Settlements};

/// Goes up whenever a part is added or read in another way. Files of older versions go
/// on being read. A full world inside is written as [`save::VERSION`] says, which the
/// file has as well.
///
/// 1: before villages had names and annals. They get them when it is read.
/// 2: before there were rules on trial and ties. Nobody lives by them or has any.
/// 3: before there were crafts and lucks. Every village can build all, by the first luck.
/// 4 to 11: of branches that were written at the same time.
pub const VERSION: u32 = 12;
pub const MAGIC: [u8; 8] = *b"KEPLERPL";

const CHECKSUM_AT: usize = MAGIC.len() + 4;
const PAYLOAD_AT: usize = CHECKSUM_AT + 32;
/// No card is longer.
const CARD_WITHIN: u64 = 4096;

// Numbers of parts.
const CARD: u8 = 1;
const FRAME: u8 = 2;
const VILLAGES: u8 = 3;
const WAYS: u8 = 4;
const TRADE: u8 = 5;
/// Since version 3.
const TRIED: u8 = 6;
/// Since version 12: whether they live by the rule of crafts, and their luck.
const CRAFTS: u8 = 7;

/// What can be said of a world without reading all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub seed: u64,
    pub tick: Tick,
    pub gods: bool,
    /// Those where somebody lives, and all that ever were.
    pub living: u32,
    pub founded: u32,
    pub people: i64,
    /// By which rules the planet was made, and full worlds are written.
    planet: u32,
    worlds: u32,
}

impl Card {
    /// Of a file whose damage, if there is any, shows only when all of it is read.
    pub fn read(path: &Path) -> Result<Self, SaveError> {
        let mut head = Vec::new();
        let file = File::open(path)?;
        file.take(CARD_WITHIN).read_to_end(&mut head)?;
        version_of(&head)?;
        let payload = head.get(PAYLOAD_AT..).ok_or(SaveError::Corrupt)?;
        let (number, rest) = payload.split_first().ok_or(SaveError::Corrupt)?;
        let (length, rest) = rest.split_first_chunk().ok_or(SaveError::Corrupt)?;
        let length = usize::try_from(u64::from_le_bytes(*length)).unwrap_or(usize::MAX);
        let card = rest.get(..length).filter(|_| *number == CARD);
        card.ok_or(SaveError::Corrupt).and_then(crate::parts::read)
    }

    /// Whether this program would make the same planet again.
    pub fn can_be_opened(&self) -> Result<(), SaveError> {
        if self.planet == planet::VERSION {
            Ok(())
        } else {
            Err(SaveError::AnotherPlanet)
        }
    }
}

/// Whether all cells it tells of are there.
fn can_be(ways: &History, planet: &Planet) -> bool {
    let there = |c: &CellId| c.index() < planet.sphere.len();
    let links = ways.ways.keys();
    ways.routes
        .values()
        .all(|r| !r.cells.is_empty() && r.cells.iter().all(there))
        && links.into_iter().all(|(a, b)| there(a) && there(b))
}

fn version_of(bytes: &[u8]) -> Result<u32, SaveError> {
    let rest = bytes.strip_prefix(&MAGIC).ok_or(SaveError::NotASave)?;
    let version = rest.first_chunk().ok_or(SaveError::Corrupt)?;
    match u32::from_le_bytes(*version) {
        found @ (1..=3 | VERSION) => Ok(found),
        found => Err(SaveError::VersionOfMany { found }),
    }
}

impl Continent {
    pub fn card(&self) -> Card {
        let living = self.living();
        Card {
            seed: self.planet.seed,
            tick: self.tick(),
            gods: self.villages.has_gods(),
            living: living.count() as u32,
            founded: self.villages().len() as u32,
            people: self.living().map(|v| v.life.residents()).sum(),
            planet: planet::VERSION,
            worlds: save::VERSION,
        }
    }

    /// `Corrupt` if what was written does not come back as it is.
    pub fn to_bytes(&self, threads: usize) -> Result<Vec<u8>, SaveError> {
        let Self {
            planet: _,
            ways,
            villages,
            at: _,
            trade,
            moves,
            goods,
            reach: _,
            lodes: _,
            luck,
        } = self;
        let written = on_threads(villages.all(), threads, |_, village| {
            let bytes = village.write();
            let again = Settlement::read(village.id, &bytes, VERSION, save::VERSION)?;
            let same = again == *village;
            same.then_some(bytes).ok_or(SaveError::Corrupt)
        });
        let written = written.into_iter().collect::<Result<Vec<_>, _>>()?;

        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.resize(PAYLOAD_AT, 0);
        put(&mut out, CARD, &self.card());
        put(&mut out, FRAME, &villages.frame());
        put(&mut out, WAYS, ways.history());
        put(&mut out, TRADE, trade);
        put(&mut out, TRIED, &(villages.rules, moves, goods));
        put(&mut out, CRAFTS, &(villages.rules.crafts, luck));
        fill(&mut out, VILLAGES, |out| add_row(out, &written));
        let checksum = blake3::hash(&out[PAYLOAD_AT..]);
        out[CHECKSUM_AT..PAYLOAD_AT].copy_from_slice(checksum.as_bytes());
        Ok(out)
    }

    pub fn from_bytes(bytes: &[u8], threads: usize) -> Result<Self, SaveError> {
        Self::on_planet(bytes, threads, Planet::new)
    }

    /// The same for whoever has the planet of that seed already.
    pub fn on_planet(
        bytes: &[u8],
        threads: usize,
        planet: impl FnOnce(u64) -> Planet,
    ) -> Result<Self, SaveError> {
        let version = version_of(bytes)?;
        let checksum = bytes.get(CHECKSUM_AT..PAYLOAD_AT);
        let (checksum, payload) = checksum
            .zip(bytes.get(PAYLOAD_AT..))
            .ok_or(SaveError::Corrupt)?;
        if blake3::hash(payload).as_bytes() != checksum {
            return Err(SaveError::Corrupt);
        }
        let mut parts = Parts::of(payload)?;
        let card: Card = parts.take(CARD)?;
        card.can_be_opened()?;
        let villages = row(parts.bytes(VILLAGES).ok_or(SaveError::Corrupt)?)?;
        let villages = on_threads(&villages, threads, |n, bytes| {
            Settlement::read(SettlementId(n as u32), bytes, version, card.worlds)
        });
        let villages = villages.into_iter().collect::<Result<Vec<_>, _>>()?;
        let frame = parts.bytes(FRAME).ok_or(SaveError::Corrupt)?;
        let (rules, moves, goods): (Rules, _, _) = match version {
            ..3 => <_>::default(),
            _ => parts.take(TRIED)?,
        };
        let (crafts, luck) = match version {
            ..12 => <_>::default(),
            _ => parts.take(CRAFTS)?,
        };
        let rules = Rules { crafts, ..rules };
        let villages = Settlements::from_frame(villages, frame, rules)?;
        let ways = parts.take(WAYS)?;
        let trade = parts.take(TRADE)?;
        parts.end()?;

        // Only now, for it takes longest.
        let planet = planet(card.seed);
        if !can_be(&ways, &planet) {
            return Err(SaveError::Corrupt);
        }
        let ways = Ways::from_history(&planet, ways).map_err(|_| SaveError::Corrupt)?;
        let living = villages.all().iter().filter(|v| v.over.is_none());
        let at = living.map(|v| (v.site, v.id)).collect();
        let mut continent = Self {
            ways,
            villages,
            at,
            trade,
            moves,
            goods,
            reach: Reach::default(),
            lodes: crafts.then(|| Lodes::new(&planet)),
            luck,
            planet,
        };
        let now = Card {
            worlds: card.worlds,
            ..continent.card()
        };
        let sound = now == card && continent.is_possible();
        if !sound {
            return Err(SaveError::Corrupt);
        }
        if version == 1 {
            continent.name_villages();
        }
        Ok(continent)
    }

    fn is_possible(&self) -> bool {
        let there = |id: SettlementId| id.index() < self.villages().len();
        let told = |cited| self.find(cited).is_some();
        let sites = self.villages().iter().map(|v| v.site);
        let settled = self.ways.history().settled.keys();
        sites.into_iter().all(|s| self.planet.site(s).is_some())
            && self.living().count() == self.at.len()
            && settled.eq(self.at.keys())
            && (self.trade.dealt.iter())
                .all(|((from, to), dealt)| there(*from) && there(*to) && told(dealt.last))
            && self
                .trade
                .turns
                .iter()
                .flat_map(|t| &t.by)
                .all(|c| told(*c))
            && self.trade.bridges.iter().flat_map(|b| b.by).all(told)
            && self.moves.villages().all(there)
            && self.goods.villages().all(there)
            && self.moves.cited().chain(self.goods.cited()).all(told)
    }

    /// Write atomically: a crash leaves the old file or the new one. How many bytes
    /// it has.
    pub fn write(&self, path: &Path, threads: usize) -> Result<u64, SaveError> {
        let bytes = self.to_bytes(threads)?;
        save::replace(path, &bytes)?;
        Ok(bytes.len() as u64)
    }

    pub fn read(path: &Path, threads: usize) -> Result<Self, SaveError> {
        Self::from_bytes(&fs::read(path)?, threads)
    }
}
