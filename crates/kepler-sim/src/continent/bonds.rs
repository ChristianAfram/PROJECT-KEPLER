//! What binds one settlement to another, by the rule of bonds that is still on trial:
//! what the others did to it, whom it has put itself under for that, and who rules
//! those under it.
//!
//! All of it belongs to the settlement and not to its counts or its full world, so it
//! is the same whether somebody looks or not. What it rests on is cited, which holds
//! for good (see [`Cited`]).
//!
//! `approximate`: a settlement remembers and decides as one. Nobody defends or beats
//! another yet, and there are no laws.

use serde::{Deserialize, Serialize};

use crate::ids::SettlementId;
use crate::settlements::Cited;

/// What one settlement did to another. The number of a kind goes into the hash and
/// into saves, so whatever is added stands last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum What {
    // For it:
    /// Its loads came when the harvest did not do.
    Fed,
    /// Its people came when others raided. `planned`: nobody raids yet.
    Defended,
    /// It lives up the river and lets the water come down.
    Water,
    /// The greatest shrine of the god most believe in here stands there.
    God,
    /// People from there founded this place or live here, or the other way round.
    Kin,
    /// It was stronger in a war. `planned`: there are none yet.
    Beat,
    // Against it:
    /// It took its dues while people here went short.
    TookWhileShort,
    /// It had to give, and nothing came.
    LeftUsShort,
    /// He to whom it was promised is dead, and the heir is another.
    HeadDied,
    /// The way there is longer than anybody goes for a lord.
    TooFar,
}

impl What {
    pub const ALL: [Self; 10] = [
        Self::Fed,
        Self::Defended,
        Self::Water,
        Self::God,
        Self::Kin,
        Self::Beat,
        Self::TookWhileShort,
        Self::LeftUsShort,
        Self::HeadDied,
        Self::TooFar,
    ];
    /// Those from which a bond can come.
    pub const ORIGINS: usize = 6;

    pub fn speaks_for(self) -> bool {
        (self as usize) < Self::ORIGINS
    }

    /// After "the village knelt to v3, which" or "broke away from v3, which".
    pub(crate) fn told(self) -> &'static str {
        match self {
            Self::Fed => "had fed it in bad years",
            Self::Defended => "had defended it",
            Self::Water => "lets it have its water",
            Self::God => "keeps the great shrine of its god",
            Self::Kin => "is of its kin",
            Self::Beat => "had beaten it",
            Self::TookWhileShort => "had taken its dues while people went short",
            Self::LeftUsShort => "had sent nothing when people went short",
            Self::HeadDied => "had lost the head to whom it was promised",
            Self::TooFar => "was too far away to rule it",
        }
    }
}

/// Something that another settlement did to this one, as it is remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dealing {
    pub who: SettlementId,
    /// Where it is told, here or there.
    pub event: Cited,
    /// The last year in which it happened.
    pub year: u16,
    pub what: What,
    /// How much of it there was in that year, 255 being as much or more. In what it is
    /// counted depends on `what`.
    pub much: u8,
}

/// That a settlement has put itself under another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bond {
    pub to: SettlementId,
    /// Its own [`crate::coarse::log::Told::Knelt`].
    pub knelt: Cited,
    /// Kilograms of dues that it still owes.
    pub arrears: u32,
    pub since: u16,
    /// What weighed most.
    pub what: What,
}

/// How a settlement rules those that are bound to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// The number of the one who rules, as [`crate::settlements::Settlement::who`]
    /// knows it.
    pub head: u32,
    /// Those who eat from the dues and do not farm.
    pub guards: u32,
    pub since: u16,
}

/// Everything between a settlement and the others.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ties {
    /// At most [`Ties::MOST`], one of a kind with each settlement.
    dealings: Vec<Dealing>,
    pub bond: Option<Bond>,
    pub rule: Option<Rule>,
}

impl Ties {
    pub const MOST: usize = 16;

    pub fn dealings(&self) -> &[Dealing] {
        &self.dealings
    }

    /// It takes the place of what is remembered of the same kind with the same
    /// settlement. If there is no room, what lies back furthest is forgotten, and kin
    /// and what bound it to its lord only if there is nothing else.
    pub fn remember(&mut self, new: Dealing) {
        let same = |d: &Dealing| (d.who, d.what) == (new.who, new.what);
        if let Some(old) = self.dealings.iter_mut().find(|d| same(d)) {
            *old = new;
            return;
        }
        if self.dealings.len() == Self::MOST {
            let bound = self.bond.map(|b| (b.to, b.what));
            let stays = |d: &Dealing| d.what == What::Kin || bound == Some((d.who, d.what));
            let oldest = (0..Self::MOST).min_by_key(|n| {
                let dealing = &self.dealings[*n];
                (stays(dealing), dealing.year)
            });
            self.dealings.remove(oldest.unwrap_or(0));
        }
        self.dealings.push(new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dealing(who: u32, what: What, year: u16) -> Dealing {
        let who = SettlementId(who);
        Dealing {
            who,
            event: Cited { home: who, nth: 0 },
            year,
            what,
            much: 7,
        }
    }

    fn bond(to: u32, what: What) -> Bond {
        let (home, nth) = (SettlementId(99), 4);
        Bond {
            to: SettlementId(to),
            knelt: Cited { home, nth },
            arrears: 0,
            since: 12,
            what,
        }
    }

    #[test]
    fn what_is_remembered_takes_little_room() {
        assert!(Ties::MOST * size_of::<Dealing>() <= 256);
        assert!(size_of::<Option<Bond>>() + size_of::<Option<Rule>>() <= 48);
    }

    #[test]
    fn a_dealing_is_renewed_and_the_oldest_forgotten() {
        let mut ties = Ties::default();
        for n in 0..Ties::MOST as u32 {
            ties.remember(dealing(n, What::Fed, 100 + n as u16));
        }
        ties.remember(dealing(0, What::Fed, 200));
        assert_eq!(ties.dealings().len(), Ties::MOST);
        ties.remember(dealing(0, What::Kin, 201));
        assert_eq!(ties.dealings().len(), Ties::MOST);
        // That with the second was the oldest once that with the first was renewed.
        let forgotten = |d: &&Dealing| d.who == SettlementId(1);
        assert_eq!(ties.dealings().iter().find(forgotten), None);
        assert_eq!(ties.dealings()[0], dealing(0, What::Fed, 200));
    }

    #[test]
    fn a_kind_keeps_its_number_and_ties_can_be_saved() {
        for (n, what) in What::ALL.into_iter().enumerate() {
            assert_eq!(postcard::to_stdvec(&what).expect("saves"), [n as u8]);
        }
        let mut ties = Ties::default();
        ties.remember(dealing(3, What::God, 12));
        ties.bond = Some(Bond {
            to: SettlementId(3),
            knelt: Cited {
                home: SettlementId(9),
                nth: 4,
            },
            arrears: 0,
            since: 12,
            what: What::God,
        });
        ties.rule = Some(Rule {
            head: 4,
            guards: 2,
            since: 9,
        });
        let bytes = postcard::to_stdvec(&ties).expect("saves");
        assert_eq!(postcard::from_bytes::<Ties>(&bytes).expect("loads"), ties);
    }

    #[test]
    fn kin_and_what_bound_it_are_not_forgotten_for_chance_loads() {
        let mut ties = Ties {
            bond: Some(bond(1, What::Water)),
            ..Ties::default()
        };
        let old = [dealing(0, What::Kin, 1), dealing(1, What::Water, 2)];
        old.into_iter().for_each(|d| ties.remember(d));
        for n in 0..100 {
            ties.remember(dealing(2 + n, What::Fed, 100 + n as u16));
        }
        assert_eq!(ties.dealings().len(), Ties::MOST);
        assert_eq!(ties.dealings()[..2], old);
    }
}
