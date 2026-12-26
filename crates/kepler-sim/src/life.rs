//! One life at a time that the player lives, as data: whose it is, and what they
//! chose there.
//!
//! A choice is kept as that person's will. The systems that own a decision ask for
//! it with [`will_of`] where they would else go by ties, and hold to it as they would
//! to the person's own mind. What each choice brings about is up to those systems and
//! `systems::life`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::customs::Form;
use crate::gods::God;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::people::Occupation;
use crate::tales::{Slot, TaleId};
use crate::works::WorkKind;
use crate::world::World;

/// What somebody can decide for themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Trade(Occupation),
    Court(PersonId),
    Refuse(PersonId),
    /// To feed a household in need, or not to.
    Give(HouseholdId),
    Deny(HouseholdId),
    Quarrel(PersonId),
    Forgive(PersonId),
    SpeakForWork(WorkKind),
    SpeakForCustom(Form),
    /// Tell a story as they know it, or with one slot changed.
    Tell {
        tale: TaleId,
        change: Option<Slot>,
    },
    Pray(God),
    TurnAway(God),
    Stay,
    Go,
    /// Lead others out to found a place of their own.
    LeadOut,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Trade(trade) => {
                f.write_str("trade ")?;
                f.write_str(trade_name(*trade))
            }
            Self::Court(who) => write!(f, "court {who}"),
            Self::Refuse(who) => write!(f, "refuse {who}"),
            Self::Give(home) => write!(f, "give {home}"),
            Self::Deny(home) => write!(f, "deny {home}"),
            Self::Quarrel(who) => write!(f, "quarrel {who}"),
            Self::Forgive(who) => write!(f, "forgive {who}"),
            Self::SpeakForWork(work) => write!(f, "speak-for {}", work.name()),
            Self::SpeakForCustom(form) => write!(f, "speak-for {}", form.kind().name()),
            Self::Tell { tale, change: None } => write!(f, "tell {tale}"),
            Self::Tell {
                tale,
                change: Some(slot),
            } => write!(f, "tell {tale} {}", slot.name()),
            Self::Pray(god) => write!(f, "pray {god}"),
            Self::TurnAway(god) => write!(f, "turn-away {god}"),
            Self::Stay => f.write_str("stay"),
            Self::Go => f.write_str("go"),
            Self::LeadOut => f.write_str("lead-out"),
        }
    }
}

fn trade_name(trade: Occupation) -> &'static str {
    match trade {
        Occupation::Child => "child",
        Occupation::Farmer => "farmer",
        Occupation::Woodcutter => "woodcutter",
        Occupation::Crafter => "crafter",
        Occupation::Elder => "elder",
        Occupation::Hunter => "hunter",
        Occupation::Fisher => "fisher",
        Occupation::Herder => "herder",
    }
}

/// Something somebody has made up their mind about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Will {
    pub choice: Choice,
    pub since: Tick,
    /// Their `Chosen`, which what follows from it cites.
    pub event: EventId,
}

/// Whose life the player lives now, and everything that was ever chosen in one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lives {
    pub lived: Option<PersonId>,
    /// Oldest first.
    pub wills: BTreeMap<PersonId, Vec<Will>>,
}

impl Lives {
    /// For loading: everybody named here and every event exists.
    pub(crate) fn is_possible(&self, world: &World) -> bool {
        let person = |p: &PersonId| p.index() < world.people.len();
        let event = |w: &Will| w.event.index() < world.events.len();
        self.lived.iter().all(person)
            && self.wills.keys().all(person)
            && self.wills.values().flatten().all(event)
    }
}

/// What this person has made up their mind about, oldest first. Nothing for whoever
/// was never lived in, and in a world without lives.
pub fn will_of(world: &World, person: PersonId) -> &[Will] {
    let lives = world.lives.as_ref();
    let will = lives.and_then(|l| l.wills.get(&person));
    will.map_or(&[], Vec::as_slice)
}
