//! What a village builds, as data: which works stand, who had the idea, what
//! they change.
//!
//! What a work is worth is said in [`Gains`] and nowhere else. The systems read
//! the gains of the village and never ask which work gives them, just as they
//! read numbers of customs and not their forms. Who builds what, when and with
//! what is up to `systems::works`.

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::ids::{EventId, PersonId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WorkKind {
    /// Keeps the common store dry and free of mice.
    Storehouse,
    /// Leads river water to the fields.
    Channel,
    /// Grinds the grain by water power, or by oxen where the river gives none.
    Mill,
    /// Iron for ploughs, axes and hooks.
    Smithy,
    /// Woods, scrub or stones cleared for more fields and grazing.
    Clearing,
    /// Where the sick are nursed and children are born.
    Healer,
    /// Hay and shelter for the animals, smoke and salt for their meat.
    Barn,
    /// Where the village meets, learns and trades.
    Hall,
}

impl WorkKind {
    pub const ALL: [Self; 8] = [
        Self::Storehouse,
        Self::Channel,
        Self::Mill,
        Self::Smithy,
        Self::Clearing,
        Self::Healer,
        Self::Barn,
        Self::Hall,
    ];

    /// How many of them a village can have, one after the other.
    pub fn most(self) -> u32 {
        match self {
            Self::Clearing => 3,
            _ => 1,
        }
    }

    /// One word, as the command line takes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Storehouse => "storehouse",
            Self::Channel => "channel",
            Self::Mill => "mill",
            Self::Smithy => "smithy",
            Self::Clearing => "clearing",
            Self::Healer => "healer",
            Self::Barn => "barn",
            Self::Hall => "hall",
        }
    }

    /// To follow "the", or "a" where `article` says so.
    pub fn title(self) -> &'static str {
        match self {
            Self::Storehouse => "stone storehouse",
            Self::Channel => "water channel",
            Self::Mill => "mill",
            Self::Smithy => "smithy",
            Self::Clearing => "clearing",
            Self::Healer => "healer's house",
            Self::Barn => "great barn",
            Self::Hall => "village hall",
        }
    }
}

impl std::str::FromStr for WorkKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let found = Self::ALL.into_iter().find(|w| w.name() == s);
        found.ok_or_else(|| {
            let names = Self::ALL.map(Self::name).join(", ");
            format!("expected one of {names}")
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    Building,
    /// In use. Worn below [`SOUND`], when it gives only part of its gains.
    Standing,
    /// Given up or destroyed. Gives nothing; can be built again on its stones.
    Ruined,
}

/// A work is whole at this condition.
pub const WHOLE: i32 = 1000;
/// Below this it is worn, and gives less the worse it gets.
pub const SOUND: i32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub kind: WorkKind,
    /// Which of its kind, from 0. With `kind`, its place in [`crate::valley::Valley::sites`].
    pub nth: u32,
    pub stage: Stage,
    /// When the present stage began.
    pub since: Tick,
    /// 0..=[`WHOLE`]. Wear, fire and lightning take from it, upkeep gives back.
    pub condition: i32,
    /// Minutes of work done, and wanted in all, while it is being built.
    pub done: i64,
    pub wanted: i64,
    /// Whose idea it was.
    pub champion: Option<PersonId>,
    /// The latest `WorkBegun`.
    pub begun: EventId,
    /// The latest event that changed its stage, or its being sound.
    pub event: EventId,
}

impl Work {
    pub fn stands(&self) -> bool {
        self.stage == Stage::Standing
    }

    /// How far the building has got, 0..=1000.
    pub fn progress(&self) -> i32 {
        match self.stage {
            Stage::Building => {
                let done = self.done.clamp(0, self.wanted);
                (done * 1000 / self.wanted.max(1)) as i32
            }
            Stage::Standing => 1000,
            Stage::Ruined => 0,
        }
    }
}

/// What somebody wants the village to build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Idea {
    pub kind: WorkKind,
    pub person: PersonId,
    pub since: Tick,
    /// The `IdeaCame`.
    pub event: EventId,
}

/// A house that burned and is not rebuilt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Burnt {
    pub plot: u32,
    /// Minutes of work until it stands again.
    pub left: i64,
    /// The `HouseBurned`.
    pub event: EventId,
}

/// Empty in a world founded with `Tradition::Fixed`, where people do as the
/// founders did and build nothing but houses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Works {
    /// In the order in which they were first begun. A work never leaves the list,
    /// so its index names it for good.
    pub built: Vec<Work>,
    /// At most one at a time.
    pub idea: Option<Idea>,
    /// Entered by fires, rebuilt and struck off by the works system. No plot twice.
    pub burnt: Vec<Burnt>,
    /// Minutes worked at building sites since the works system last ran. Added to
    /// by people, spent on burnt houses first and then on the work under way.
    pub labour: i64,
}

/// How many permille of what they would be without any works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gains {
    /// Land under crops, and what the wild and the pastures can carry.
    pub land: i64,
    /// What a field gives for the same season.
    pub harvest: i64,
    /// What an hour of farm work gets done.
    pub toil: i64,
    /// Growth lost to a dry soil or a chilled season.
    pub drought_loss: i64,
    /// What spoils of the common store.
    pub spoiling: i64,
    /// What craft and timber sell for.
    pub craft: i64,
    /// The risk of dying of a birth, a fever or a mishap.
    pub risk: i64,
    /// Animals lost to winter and want.
    pub herd_loss: i64,
}

impl Gains {
    pub const NONE: Self = Self {
        land: 1000,
        harvest: 1000,
        toil: 1000,
        drought_loss: 1000,
        spoiling: 1000,
        craft: 1000,
        risk: 1000,
        herd_loss: 1000,
    };
}

impl Works {
    pub fn get(&self, kind: WorkKind, nth: u32) -> Option<&Work> {
        self.built.iter().find(|w| w.kind == kind && w.nth == nth)
    }

    /// What is being built now.
    pub fn under_way(&self) -> Option<&Work> {
        self.built.iter().find(|w| w.stage == Stage::Building)
    }

    pub fn standing(&self) -> impl Iterator<Item = &Work> {
        self.built.iter().filter(|w| w.stands())
    }

    pub fn is_burnt(&self, plot: u32) -> bool {
        self.burnt.iter().any(|b| b.plot == plot)
    }

    /// What the works that stand are worth to the village today.
    pub fn gains(&self) -> Gains {
        Gains::NONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_found_by_its_name() {
        for kind in WorkKind::ALL {
            assert_eq!(kind.name().parse(), Ok(kind));
            assert!(kind.most() >= 1);
        }
        assert!("tower".parse::<WorkKind>().is_err());
    }

    #[test]
    fn without_works_nothing_is_gained() {
        assert_eq!(Works::default().gains(), Gains::NONE);
    }
}
