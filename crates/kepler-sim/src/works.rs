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
    // Only villages of a planet that live by the rule of crafts have what follows:
    /// Burns clay to bricks, tiles and jars with lids.
    Kiln,
    /// Dung and straw, turned and carted to the fields.
    DungYard,
    /// Sea water dried to salt, which keeps meat and fish.
    SaltPans,
    /// Water for the fields from under the ground.
    Wells,
    /// Boats that go out beyond the shallows.
    Boatyard,
    /// Carts that take twice what the same beasts carry.
    CartShed,
    /// Stone or timber around the village.
    Walls,
    /// Notches and knots: who owes what to whom.
    TallyHouse,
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

    /// With those that only the villages of a planet can come to know.
    pub const EVERY: [Self; 16] = [
        Self::Storehouse,
        Self::Channel,
        Self::Mill,
        Self::Smithy,
        Self::Clearing,
        Self::Healer,
        Self::Barn,
        Self::Hall,
        Self::Kiln,
        Self::DungYard,
        Self::SaltPans,
        Self::Wells,
        Self::Boatyard,
        Self::CartShed,
        Self::Walls,
        Self::TallyHouse,
    ];

    /// Whether the four lands know it, too.
    pub fn is_of_all(self) -> bool {
        (self as usize) < Self::ALL.len()
    }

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
            Self::Kiln => "kiln",
            Self::DungYard => "dung-yard",
            Self::SaltPans => "salt-pans",
            Self::Wells => "wells",
            Self::Boatyard => "boatyard",
            Self::CartShed => "cart-shed",
            Self::Walls => "walls",
            Self::TallyHouse => "tally-house",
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
            Self::Kiln => "kiln",
            Self::DungYard => "dung yard",
            Self::SaltPans => "row of salt pans",
            Self::Wells => "ring of deep wells",
            Self::Boatyard => "boatyard",
            Self::CartShed => "cart shed",
            Self::Walls => "ring of walls",
            Self::TallyHouse => "tally house",
        }
    }
}

/// What a work takes to build in an easy land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    /// For stone, iron and what else is not found at home.
    pub pence: i64,
    pub minutes: i64,
}

impl WorkKind {
    pub(crate) fn cost(self) -> Cost {
        let (pounds, days) = match self {
            Self::Storehouse => (1_600, 5_000),
            Self::Channel => (900, 9_000),
            Self::Mill => (1_800, 6_000),
            Self::Smithy => (1_500, 3_500),
            Self::Clearing => (500, 9_000),
            Self::Healer => (1_000, 3_500),
            Self::Barn => (900, 5_500),
            Self::Hall => (1_600, 7_000),
            Self::Kiln => (700, 2_500),
            Self::DungYard => (300, 2_500),
            Self::SaltPans => (600, 4_000),
            Self::Wells => (600, 4_000),
            Self::Boatyard => (1_000, 4_500),
            Self::CartShed => (900, 3_000),
            Self::Walls => (2_400, 16_000),
            Self::TallyHouse => (1_400, 5_000),
        };
        Cost {
            pence: pounds * 100,
            minutes: days * WORKING_DAY,
        }
    }

    /// Days in which it loses a point of condition while nobody cares for it.
    pub(crate) fn lasts(self) -> i64 {
        match self {
            // Silt, thatch and timber.
            Self::Channel | Self::Barn | Self::Mill | Self::Healer => 1,
            Self::DungYard | Self::SaltPans | Self::Boatyard | Self::CartShed => 1,
            // Scrub comes back slowly, and stone stands long.
            Self::Clearing | Self::Smithy | Self::Hall | Self::Storehouse => 2,
            Self::Kiln | Self::Wells | Self::Walls | Self::TallyHouse => 2,
        }
    }

    /// What it is worth while it is sound.
    fn worth(self) -> Gains {
        let none = Gains::NONE;
        match self {
            Self::Storehouse => Gains {
                spoiling: 600,
                ..none
            },
            Self::Channel => Gains {
                drought_loss: 600,
                ..none
            },
            Self::Mill => Gains {
                harvest: 1_060,
                craft: 1_100,
                ..none
            },
            Self::Smithy => Gains {
                toil: 1_250,
                craft: 1_050,
                ..none
            },
            Self::Clearing => Gains {
                land: 1_180,
                ..none
            },
            Self::Healer => Gains { risk: 550, ..none },
            Self::Barn => Gains {
                herd_loss: 300,
                hay: 1_800,
                spoiling: 850,
                ..none
            },
            Self::Hall => Gains {
                craft: 1_200,
                caravans: 2,
                ..none
            },
            Self::Kiln => Gains {
                fire: 500,
                spoiling: 900,
                ..none
            },
            Self::DungYard => Gains {
                harvest: 1_080,
                ..none
            },
            Self::SaltPans => Gains {
                spoiling: 800,
                ..none
            },
            Self::Wells => Gains {
                drought_loss: 750,
                ..none
            },
            Self::Boatyard => Gains {
                boats: 4_000,
                ..none
            },
            Self::CartShed => Gains { carts: 2, ..none },
            Self::Walls => Gains {
                defence: 2_000,
                ..none
            },
            Self::TallyHouse => Gains { reach: 2, ..none },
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

/// What one person gets done in a day at a building site, minutes.
const WORKING_DAY: i64 = 540;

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

    /// Whether anything is left for it to give: all while it is sound, then less
    /// with every bit of wear. Permille.
    pub fn use_left(&self) -> i64 {
        if self.stands() {
            i64::from(self.condition.clamp(0, SOUND)) * 1000 / i64::from(SOUND)
        } else {
            0
        }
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

/// Why an idea is not begun yet, the first of what `systems::works` asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Burnt houses are rebuilt first.
    Homes,
    /// Another work is being built.
    Work { kind: WorkKind, nth: u32 },
    /// A shrine is being built.
    Shrine,
    /// The store is empty, or too many homes are short of food.
    Hunger,
    /// The village is too small to keep up one work more: how many are missing.
    Hands { people: usize },
    /// The treasury has to hold several times the price: how much is missing.
    Money { pence: i64 },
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
    /// by people, spent on burnt houses first, then on upkeep, and the rest on the
    /// work under way.
    pub labour: i64,
    /// After this tick the village builds and storms set fires. 0 but in a world
    /// that was begun in version 1.0, which knew neither: then the tick at which it
    /// was first read by a later one, at least 1, so that its past can be lived
    /// again. Its people keep to the names of that version.
    pub since: Tick,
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
    /// Feed won for tame herds: hay mown and kept dry.
    pub hay: i64,
    /// Not permille: how many caravans call at once, where any do.
    pub caravans: i64,
    /// Chance that a struck house burns.
    pub fire: i64,
    /// Not permille: minutes of a day for which there are places in the boats.
    pub boats: i64,
    /// Not permille: loads that a driver takes along where a cart can go.
    pub carts: i64,
    /// What a fighter behind walls counts for.
    pub defence: i64,
    /// Not permille: days of travel that a rule reaches further.
    pub reach: i64,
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
        hay: 1000,
        caravans: 1,
        fire: 1000,
        boats: 0,
        carts: 1,
        defence: 1000,
        reach: 0,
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
        let mut sum = Gains::NONE;
        for work in self.standing() {
            let worth = work.kind.worth();
            let left = work.use_left();
            let add = |sum: &mut i64, worth: i64| *sum += (worth - 1000) * left / 1000;
            add(&mut sum.land, worth.land);
            add(&mut sum.harvest, worth.harvest);
            add(&mut sum.toil, worth.toil);
            add(&mut sum.drought_loss, worth.drought_loss);
            add(&mut sum.spoiling, worth.spoiling);
            add(&mut sum.craft, worth.craft);
            add(&mut sum.risk, worth.risk);
            add(&mut sum.herd_loss, worth.herd_loss);
            add(&mut sum.hay, worth.hay);
            add(&mut sum.fire, worth.fire);
            add(&mut sum.defence, worth.defence);
            sum.boats += worth.boats * left / 1000;
            if left == 1000 {
                sum.caravans += worth.caravans - Gains::NONE.caravans;
                sum.carts += worth.carts - Gains::NONE.carts;
                sum.reach += worth.reach;
            }
        }
        sum
    }

    /// Whether there is anything to do at a building site.
    pub(crate) fn sites(&self) -> Sites {
        if !self.burnt.is_empty() {
            Sites::Homes
        } else if self.under_way().is_some() {
            Sites::Building
        } else if self.standing().any(|w| w.condition < WHOLE) {
            Sites::Upkeep
        } else {
            Sites::Quiet
        }
    }
}

/// What the village has to do beyond everyday work, the most urgent of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sites {
    Homes,
    Building,
    Upkeep,
    Quiet,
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
        for (n, kind) in WorkKind::EVERY.into_iter().enumerate() {
            assert_eq!((kind as usize, kind.is_of_all()), (n, n < 8));
        }
        assert!("tower".parse::<WorkKind>().is_err());
    }

    #[test]
    fn without_works_nothing_is_gained() {
        assert_eq!(Works::default().gains(), Gains::NONE);
    }

    #[test]
    fn all_works_together_leave_something_to_be_lost() {
        let of = |gain: fn(&Gains) -> i64| {
            let all = WorkKind::EVERY.iter().map(|k| gain(&k.worth()) - 1000);
            1000 + all.sum::<i64>()
        };
        assert!(of(|g| g.spoiling) > 0 && of(|g| g.drought_loss) > 0 && of(|g| g.fire) > 0);
    }
}
