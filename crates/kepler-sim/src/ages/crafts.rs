//! What a village knows how to make, how it came to know it and why it forgot.
//!
//! **One rule.** What people lived through in the last twelve years, each thing once a
//! year, has a weight. When what speaks for a craft comes to its *usual need*, and the
//! things it is made of are at hand, a village that sees the craft elsewhere takes it up
//! ([`Told::CraftShown`]), as long as it has the hands to keep one more work. Where nobody shows it the need must weigh
//! [`UNSHOWN`] times as much, and then they find it by themselves
//! ([`Told::CraftFound`]). No dice, and no craft ever asks for another craft: only need,
//! things and neighbours decide, so the order is that of the place and its history.
//!
//! What they lived through before they had the things does not count towards a find: who
//! has no path does not wish for a cart. So it is always the need that decides, and never
//! a thing that turns up after years of need.
//!
//! *Shown* is a craft by a year in which loads went between the two villages, or
//! somebody came from there to live or to marry. *Brought* is what the mother village
//! uses when its founders go. *Lost* is it when none has stood for [`FORGOTTEN`] years:
//! then only the old could still say how, and it takes the need of years after that to
//! find it again.
//!
//! Who knows a craft builds by the rules of `coarse::ways`, as all works are built: one
//! idea at a time, for silver and work, one for every 36 people. So a small village has
//! to choose, and what it does without for a lifetime it forgets.
//!
//! Ore and salt can also come by road, from a neighbour who has them in the ground and
//! works them. If the loads stop, the smithy goes cold and falls down.
//!
//! `approximate`: a village knows or does not know, all of it at once. While somebody
//! looks at it, crafts the four lands do not have stand still. Walls and tally houses
//! are only numbers until there is war and there are dues: nothing speaks for walls
//! yet.
//!
//! [`Told::CraftShown`]: crate::coarse::log::Told::CraftShown
//! [`Told::CraftFound`]: crate::coarse::log::Told::CraftFound

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::coarse::{Lived, reasons_of_works};
use crate::customs::Lesson;
use crate::ids::EventId;
use crate::planet::lode::{Thing, Things};
use crate::works::WorkKind;

/// Times the usual need that it takes where nobody shows a craft.
pub const UNSHOWN: i64 = 3;
/// Years without any that stands after which a craft is lost.
pub const FORGOTTEN: u8 = 30;
/// Years that ore and salt from a neighbour last.
pub const SUPPLIED: u8 = 3;
/// Loads in a year that nobody forgets.
pub const MANY_LOADS: i64 = 4;
/// Of what is eaten, percent, so much must spoil to be a grievance.
pub const SPOILED_PERCENT: i64 = 18;

/// For a craft that wants a thing which is not there.
pub(crate) const NEVER: u16 = u16::MAX;

const KINDS: usize = WorkKind::EVERY.len();
/// How many kinds of [`Lived`] there are.
const LIVED: usize = Lesson::COUNT + 13;

/// Weight of one year of each.
pub type Speaks = &'static [(Lived, i64)];

/// What speaks for a craft.
pub fn speaks(craft: WorkKind) -> Speaks {
    use Lesson as L;
    use Lived::{
        AllSown, Drought, DuesDisputed, HouseBurned, Learnt, ManyLoads, PoorHarvest, Raided,
        StoreSpoiled, TradersCame,
    };
    match craft {
        WorkKind::Kiln => &[(HouseBurned, 2), (StoreSpoiled, 1)],
        WorkKind::DungYard => &[(AllSown, 1), (PoorHarvest, 2)],
        WorkKind::SaltPans => &[(Learnt(L::StoreEmpty), 1), (Learnt(L::Frost), 1)],
        WorkKind::Wells => &[(Drought, 1), (Learnt(L::Heat), 1)],
        WorkKind::Boatyard => &[(Learnt(L::StockScarce), 3), (Learnt(L::LeftHungry), 2)],
        WorkKind::CartShed => &[(ManyLoads, 2), (TradersCame, 1)],
        WorkKind::Walls => &[(Raided, 3)],
        WorkKind::TallyHouse => &[(DuesDisputed, 2), (Learnt(L::Glut), 1)],
        _ => reasons_of_works(craft),
    }
}

/// What must speak for it where it is shown. In all lands the same: the land itself
/// says how often it happens.
pub fn usual_need(craft: WorkKind) -> i64 {
    match craft {
        WorkKind::Storehouse => 4,
        WorkKind::Channel => 3,
        WorkKind::Mill => 10,
        WorkKind::Smithy => 7,
        WorkKind::Clearing => 5,
        WorkKind::Healer => 3,
        WorkKind::Barn => 5,
        WorkKind::Hall => 7,
        WorkKind::Kiln => 2,
        WorkKind::DungYard => 5,
        WorkKind::SaltPans => 2,
        WorkKind::Wells => 3,
        WorkKind::Boatyard => 2,
        WorkKind::CartShed => 2,
        WorkKind::Walls => 2,
        WorkKind::TallyHouse => 4,
    }
}

const fn any(all: &[Thing]) -> Things {
    Things::of(all)
}

const BUILT_OF: Things = any(&[Thing::Stone, Thing::Clay, Thing::Wood]);
const TIMBER: Things = any(&[Thing::Wood]);
const BEASTS: Things = any(&[Thing::Herd]);

/// What a craft is made of: of each of these one must be at hand.
pub fn made_of(craft: WorkKind) -> &'static [Things] {
    match craft {
        WorkKind::Storehouse => const { &[any(&[Thing::Stone, Thing::Clay])] },
        WorkKind::Channel => const { &[any(&[Thing::Stream])] },
        WorkKind::Mill => const { &[any(&[Thing::Stream, Thing::Herd])] },
        WorkKind::Smithy => const { &[any(&[Thing::Ore]), TIMBER] },
        WorkKind::Clearing => const { &[any(&[Thing::Wood, Thing::Stone])] },
        WorkKind::Healer => const { &[any(&[Thing::Stream, Thing::GroundWater])] },
        WorkKind::Barn | WorkKind::DungYard => const { &[BEASTS] },
        WorkKind::Hall => const { &[BUILT_OF] },
        WorkKind::Kiln => const { &[any(&[Thing::Clay]), TIMBER] },
        WorkKind::SaltPans => const { &[any(&[Thing::Salt])] },
        WorkKind::Wells => const { &[any(&[Thing::GroundWater])] },
        WorkKind::Boatyard => const { &[any(&[Thing::Harbour]), TIMBER] },
        WorkKind::CartShed => const { &[any(&[Thing::Path]), BEASTS] },
        WorkKind::Walls => const { &[any(&[Thing::Stone, Thing::Wood]), any(&[Thing::Crowd])] },
        WorkKind::TallyHouse => const { &[any(&[Thing::Throng, Thing::Meeting])] },
    }
}

/// Whether it can be made with these, and what for its sake is named first.
pub fn at_hand(craft: WorkKind, things: Things) -> Option<Thing> {
    let mut first = None;
    for one_of in made_of(craft) {
        first = first.or(Some(things.first_of(*one_of)?));
        things.first_of(*one_of)?;
    }
    first
}

/// The place of something lived through in a table.
fn slot(lived: Lived) -> usize {
    let after = |n: usize| Lesson::COUNT + n;
    match lived {
        Lived::Learnt(lesson) => lesson as usize,
        Lived::Drought => after(0),
        Lived::Cold => after(1),
        Lived::ChildDied => after(2),
        Lived::FeverKilled => after(3),
        Lived::WentShort => after(4),
        Lived::AllSown => after(5),
        Lived::TradersCame => after(6),
        Lived::HouseBurned => after(7),
        Lived::StoreSpoiled => after(8),
        Lived::PoorHarvest => after(9),
        Lived::ManyLoads => after(10),
        Lived::Raided => after(11),
        Lived::DuesDisputed => after(12),
    }
}

/// By what was lived through: for which crafts it speaks, and how much. The other way
/// round than [`speaks`], since memories are many and are read once.
pub(crate) struct Weights([Vec<(usize, i64)>; LIVED]);

impl Weights {
    pub(crate) fn get() -> &'static Self {
        static WEIGHTS: std::sync::OnceLock<Weights> = std::sync::OnceLock::new();
        WEIGHTS.get_or_init(|| {
            let mut all = [const { Vec::new() }; LIVED];
            for craft in WorkKind::EVERY {
                for (lived, weight) in speaks(craft) {
                    all[slot(*lived)].push((craft as usize, *weight));
                }
            }
            Self(all)
        })
    }

    pub(crate) fn of(&self, lived: Lived) -> &[(usize, i64)] {
        &self.0[slot(lived)]
    }
}

/// How somebody saw what others make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Via {
    Loads,
    Newcomers,
    Marriage,
}

impl Via {
    pub fn how(self) -> &'static str {
        match self {
            Self::Loads => "drivers saw it at",
            Self::Newcomers => "newcomers knew it from",
            Self::Marriage => "somebody who came to marry knew it from",
        }
    }
}

/// Some of the sixteen, by number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known(u16);

impl Known {
    pub fn has(self, craft: WorkKind) -> bool {
        self.0 & 1 << craft as u16 != 0
    }

    pub fn add(&mut self, craft: WorkKind) {
        self.0 |= 1 << craft as u16;
    }

    pub fn remove(&mut self, craft: WorkKind) {
        self.0 &= !(1 << craft as u16);
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = WorkKind> {
        WorkKind::EVERY.into_iter().filter(move |c| self.has(*c))
    }
}

/// The crafts of one village.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crafts {
    pub known: Known,
    /// How it knows a craft, or how it lost it. The beginning for what it never knew.
    pub(crate) events: [EventId; KINDS],
    /// Years in which none has stood, by craft.
    pub(crate) idle: [u8; KINDS],
    /// The year since which it could be made with what is at hand, [`NEVER`] if it cannot.
    pub(crate) able: [u16; KINDS],
    /// What the planet gave it.
    pub(crate) lode: Things,
    /// That, and what else it has this year.
    pub(crate) things: Things,
    /// The last loads of ore and of salt, and how many years ago they came.
    pub(crate) supply: [Option<(EventId, u8)>; 2],
    /// When each of the new kinds of works was last thought of, -1 for never.
    pub(crate) thought_of: [Tick; KINDS - WorkKind::ALL.len()],
    /// Entries of its history that were read for whom it met.
    pub(crate) read: u32,
    /// Grams that boats brought home this year.
    pub(crate) fished: i64,
    /// Only for a test of the rule: what does not count.
    #[serde(skip)]
    pub(crate) forgotten: Vec<EventId>,
}

impl Crafts {
    pub(crate) fn new(lode: Things, known: Known) -> Self {
        Self {
            known,
            events: [EventId(0); KINDS],
            idle: [0; KINDS],
            able: [NEVER; KINDS],
            lode,
            things: lode,
            supply: [None; 2],
            thought_of: [-1; KINDS - WorkKind::ALL.len()],
            read: 0,
            fished: 0,
            forgotten: Vec::new(),
        }
    }

    /// What it has to make something of.
    pub fn things(&self) -> Things {
        self.things
    }

    /// Everything it names.
    pub(crate) fn cites(&self) -> impl Iterator<Item = EventId> {
        let loads = self.supply.into_iter().flatten().map(|(event, _)| event);
        self.events.into_iter().chain(loads)
    }

    pub fn can_make(&self, craft: WorkKind) -> bool {
        self.known.has(craft) && at_hand(craft, self.things).is_some()
    }
}

/// What others can see of a village at the turn of a year.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Board {
    /// Of which crafts a work stands there.
    pub uses: Known,
    /// Ore and salt that it digs and can send along.
    pub digs: Things,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_craft_has_a_need_that_years_can_reach() {
        for craft in WorkKind::EVERY {
            let a_year: i64 = speaks(craft).iter().map(|(_, w)| w).sum();
            assert!(
                12 * a_year >= UNSHOWN * usual_need(craft),
                "{craft:?} can never be found"
            );
            assert!(!made_of(craft).is_empty());
        }
    }

    #[test]
    fn what_speaks_is_the_same_read_either_way() {
        for craft in WorkKind::EVERY {
            for (lived, weight) in speaks(craft) {
                let of = Weights::get().of(*lived);
                assert!(of.contains(&(craft as usize, *weight)), "{craft:?}");
            }
        }
    }

    #[test]
    fn a_smithy_wants_ore_and_wood() {
        let has = |things: &[Thing]| at_hand(WorkKind::Smithy, Things::of(things));
        assert_eq!(has(&[Thing::Ore, Thing::Wood]), Some(Thing::Ore));
        assert_eq!(has(&[Thing::Ore]), None);
        assert_eq!(has(&[Thing::Wood, Thing::Clay]), None);
    }
}
