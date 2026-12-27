//! One settlement in a file of a world of many. See [`crate::continent::keep`].

use std::collections::BTreeMap;
use std::sync::Arc;

use super::{Annals, Life, Place, Settlement, Settlements};
use crate::clock::{MONTH, Tick};
use crate::coarse::look::Unwatched;
use crate::ids::{EventId, SettlementId};
use crate::parts::{Parts, put};
use crate::rules::Rules;
use crate::save::{self, SaveError};
use crate::sim::Sim;
use crate::world::World;

/// Numbers of parts. From 16 on they belong to [`crate::coarse`].
const WHERE: u8 = 1;
const FOUNDING: u8 = 2;
const CITED: u8 = 3;
const LOCALE: u8 = 4;
/// Where somebody looks, or as it was left.
const FULL: u8 = 5;
const LEFT: u8 = 6;
/// Since version 2.
const ANNALS: u8 = 7;
/// Since version 12: crafts of a village that somebody looks at.
const ASIDE: u8 = 8;

impl Settlement {
    pub(crate) fn write(&self) -> Vec<u8> {
        let Self {
            id: _,
            site,
            founding,
            mother,
            founded,
            sent_by,
            life,
            over,
            numbered,
            came,
            cited,
            numbers: _,
            annals,
            aside,
        } = self;
        let mut out = Vec::new();
        let how = (site, founding, mother, sent_by, over, numbered);
        put(&mut out, WHERE, &how);
        if let Some(founding) = founded {
            put(&mut out, FOUNDING, founding.as_ref());
        }
        put(&mut out, CITED, &(came, cited));
        let locale = match life {
            Life::Full(sim) => {
                put(&mut out, FULL, sim.world());
                sim.world().locale
            }
            Life::Coarse(far) => {
                if let Some(world) = far.left() {
                    put(&mut out, LEFT, world);
                }
                far.write(&mut out);
                far.counts.locale()
            }
        };
        put(&mut out, LOCALE, &locale);
        put(&mut out, ANNALS, annals);
        if let Some(aside) = aside {
            put(&mut out, ASIDE, aside);
        }
        out
    }

    /// `version`: that of the file, and `worlds` that of [`save`] in which full worlds
    /// are written.
    pub(crate) fn read(
        id: SettlementId,
        bytes: &[u8],
        version: u32,
        worlds: u32,
    ) -> Result<Self, SaveError> {
        let mut parts = Parts::of(bytes)?;
        let (site, founding, mother, sent_by, over, numbered) = parts.take(WHERE)?;
        let founded = parts.find(FOUNDING)?.map(Arc::new);
        let (came, cited): (_, Vec<Place>) = parts.take(CITED)?;
        let locale = parts.take(LOCALE)?;
        let mut world = |part| -> Result<Option<World>, SaveError> {
            let Some(bytes) = parts.bytes(part) else {
                return Ok(None);
            };
            let mut world = save::read_world(bytes, worlds)?;
            world.locale = locale;
            if let Some(gods) = &mut world.gods {
                gods.one_of_many = true;
            }
            Ok(Some(world))
        };
        let (full, left) = (world(FULL)?, world(LEFT)?);
        let life = match full {
            Some(world) if left.is_none() => Life::Full(Box::new(Sim::from_world(world))),
            Some(_) => return Err(SaveError::Corrupt),
            None => {
                let far = Unwatched::read(&mut parts, left, founded.as_ref(), locale)?;
                Life::Coarse(Box::new(far))
            }
        };
        let annals = match version {
            // Whoever reads it begins them.
            1 => Annals::default(),
            _ => parts.take(ANNALS)?,
        };
        let aside = parts.find(ASIDE)?;
        parts.end()?;
        let numbers: BTreeMap<Place, u32> = cited.iter().copied().zip(0..).collect();
        let settlement = Self {
            id,
            site,
            founding,
            mother,
            founded,
            sent_by,
            life,
            over,
            numbered,
            came,
            cited,
            numbers,
            annals,
            aside,
        };
        let sound = settlement.founding == EventId(0)
            && settlement.founded.as_ref().map(|f| f.mother) == settlement.mother
            && settlement.mother.is_none_or(|m| m < id)
            && settlement.sent_by.map(|c| c.home) == settlement.mother
            && (settlement.aside.is_none() || matches!(settlement.life, Life::Full(_)))
            && (version == 1 || settlement.has_possible_annals())
            && settlement
                .cited
                .iter()
                .all(|p| settlement.tale(*p).is_some());
        sound.then_some(settlement).ok_or(SaveError::Corrupt)
    }

    /// Whether it lives by the rule of crafts.
    fn knows_crafts(&self) -> bool {
        let counts = self.counted().is_some_and(|c| c.crafts().is_some());
        counts || self.aside.is_some()
    }

    /// Whether it is as far as others are at `now`.
    fn is_at(&self, now: Tick) -> bool {
        match (&self.life, self.over) {
            (Life::Full(sim), None) => (now..now + MONTH).contains(&sim.world().tick),
            (Life::Full(_), Some(_)) => false,
            (Life::Coarse(far), over) => {
                far.counts.tick == over.unwrap_or(now) && far.counts.tick <= now
            }
        }
    }
}

impl Settlements {
    /// All but the settlements themselves and the rules.
    pub(crate) fn frame(&self) -> impl serde::Serialize {
        let Self {
            tick,
            all: _,
            orders,
            pot,
            rules: _,
        } = self;
        (tick, orders, pot)
    }

    pub(crate) fn from_frame(
        all: Vec<Settlement>,
        frame: &[u8],
        rules: Rules,
    ) -> Result<Self, SaveError> {
        let (tick, orders, pot) = crate::parts::read(frame)?;
        let whole = Self {
            tick,
            all,
            orders,
            pot,
            rules,
        };
        let sound = whole.tick >= 0
            && whole.tick % MONTH == 0
            && whole.all.iter().all(|s| {
                let gods = match &s.life {
                    Life::Full(sim) => sim.world().gods.is_some(),
                    Life::Coarse(far) => far.counts.belief().is_some(),
                };
                s.is_at(whole.tick)
                    && s.bonds() == whole.bonds()
                    && s.knows_crafts() == rules.crafts
                    && gods == whole.pot.is_some()
                    && s.sent_by.is_none_or(|c| whole.told(c).is_some())
            });
        sound.then_some(whole).ok_or(SaveError::Corrupt)
    }
}
