//! The history of a far settlement: what still explains the present, by the month
//! or summed up by the year.
//!
//! `approximate`, all of it: an entry counts heads and names nobody. Births, deaths
//! of age and mishap, weddings and food are told once a year; what turns the life of
//! the settlement is told in the month it happens.

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::customs::{Form, Lesson};
use crate::events::{ArriveReason, FoodSource, LeaveReason};
use crate::ids::EventId;
use crate::works::WorkKind;
use crate::world::Regime;

/// Food in kilograms, money in pence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Told {
    /// The land itself, and that people settled it. The only root but the weather.
    Land,
    /// From here on the settlement is counted and not simulated person by person.
    TakenOver {
        residents: u32,
        homes: u32,
    },
    Weather {
        regime: Regime,
    },
    /// `permille` of a perfect season.
    Harvest {
        kg: u32,
        permille: u16,
    },
    /// A year of one of the other livings.
    Won {
        source: FoodSource,
        kg: u32,
    },
    Scarce {
        source: FoodSource,
        permille: u16,
    },
    Recovered {
        source: FoodSource,
    },
    /// A year of caravans.
    Traders {
        kg: u32,
        pence: u32,
    },
    StoreLow {
        days: u32,
    },
    StoreEmpty,
    StoreFilled {
        days: u32,
    },
    PriceRose {
        to: u32,
    },
    PriceFell {
        to: u32,
    },
    /// Eaten and spoiled in a year, and sold beyond the map.
    Kept {
        eaten: u32,
        spoiled: u32,
        sold: u32,
    },
    Born {
        heads: u16,
    },
    Wed {
        couples: u16,
    },
    /// Of age, a mishap or an illness, in a year.
    Died {
        heads: u16,
    },
    /// Of hunger or the weakness it left, in a month.
    Starved {
        heads: u16,
    },
    Left {
        heads: u16,
        reason: LeaveReason,
    },
    /// `back`: how many of them had lived here before.
    Came {
        heads: u16,
        back: u16,
        reason: ArriveReason,
    },
    /// Orphans and lone old people found another home.
    TakenIn {
        heads: u16,
    },
    Custom {
        from: Form,
        to: Form,
        lesson: Lesson,
        years: u8,
    },
    Idea {
        work: WorkKind,
    },
    Begun {
        work: WorkKind,
        nth: u8,
    },
    Finished {
        work: WorkKind,
        nth: u8,
    },
    Worn {
        work: WorkKind,
        nth: u8,
    },
    Mended {
        work: WorkKind,
        nth: u8,
    },
    Ruined {
        work: WorkKind,
        nth: u8,
    },
    HouseBurned,
    StoreBurned {
        kg: u32,
    },
}

const MAX_CAUSES: usize = 3;
const NONE: EventId = EventId(u32::MAX);
/// Room is made for so many entries at a time, so that a thousand long histories
/// do not hold twice what they need.
const ROOM: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Days since the founding, at whose end it was told.
    pub day: i32,
    causes: [EventId; MAX_CAUSES],
    pub told: Told,
}

impl Entry {
    /// Most important first.
    pub fn causes(&self) -> impl Iterator<Item = EventId> + '_ {
        self.causes.iter().copied().filter(|c| *c != NONE)
    }
}

/// Entries are numbered in order, so a cause is always older than what it caused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Log(Vec<Entry>);

impl Log {
    pub fn entries(&self) -> &[Entry] {
        &self.0
    }

    pub fn get(&self, id: EventId) -> Option<&Entry> {
        self.0.get(id.index())
    }

    /// Only the first causes are kept; the same one counts once.
    pub(super) fn push(&mut self, now: Tick, told: Told, because: &[EventId]) -> EventId {
        let id = EventId(self.0.len() as u32);
        let mut causes = [NONE; MAX_CAUSES];
        let mut kept = 0;
        for cause in because {
            assert!(
                *cause < id,
                "{told:?} caused by {cause}, which has not happened"
            );
            if kept < MAX_CAUSES && !causes.contains(cause) {
                causes[kept] = *cause;
                kept += 1;
            }
        }
        let root = matches!(told, Told::Land | Told::Weather { .. });
        assert!(kept > 0 || root, "{told:?} has no cause");
        if self.0.len() == self.0.capacity() {
            self.0.reserve_exact(ROOM);
        }
        self.0.push(Entry {
            day: (now / crate::clock::DAY) as i32,
            causes,
            told,
        });
        id
    }
}
