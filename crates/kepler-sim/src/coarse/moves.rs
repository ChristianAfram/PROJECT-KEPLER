//! People who leave one village and live in another.
//!
//! Who leaves in need or without work is on the road until
//! [`crate::continent::moves`] finds them a place, or until they go home. They come
//! with their purse and what they are; the food they took is eaten on the way.
//!
//! `approximate`: what people know of a place is what its homes have in the mean.

use serde::{Deserialize, Serialize};

use super::belief::Creed;
use super::found::{Founder, Party};
use super::log::Told;
use super::look::Unwatched;
use super::numbers::{demography as d, migration as m};
use super::wed::Incomer;
use super::{Counts, Gone, Home, Soul, UNSEEN};
use crate::events::LeaveReason;
use crate::homeland::Homeland;
use crate::ids::{EventId, SettlementId, Who};
use crate::settlements::Cited;
use crate::world::{BASE_PRICE, StoreBand};

/// What spoke most for a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Draw {
    /// Work is better paid there.
    Work,
    /// Food costs less there.
    Food,
    /// Fewer go short there.
    Safety,
    /// People they knew at home have gone there.
    Kin,
}

impl Draw {
    pub const ALL: [Self; 4] = [Self::Work, Self::Food, Self::Safety, Self::Kin];

    pub fn because(self) -> &'static str {
        match self {
            Self::Work => "for work that pays",
            Self::Food => "for food they can pay",
            Self::Safety => "to be safe from hunger",
            Self::Kin => "to those who had gone there before",
        }
    }

    /// What was heard of both places, in the measure of each.
    pub(super) fn told(self, here: u32, there: u32) -> String {
        match self {
            Self::Work => {
                format!("a hand earns {there} pence a day there and {here} at home")
            }
            Self::Food => {
                format!("a kilogram costs {there} pence there and {here} at home")
            }
            Self::Safety => {
                format!("in twelve years {there} homes of 1000 were short there and {here} at home")
            }
            Self::Kin => format!("{there} had gone there"),
        }
    }
}

/// What whoever thinks of going there hears of a village.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Prospect {
    /// Pence a day that somebody who can work earns.
    pub pay: f64,
    pub price: f64,
    pub has_room: bool,
}

/// Why a band goes where it goes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reason {
    pub draw: Draw,
    /// As [`Draw::told`] has them.
    pub here: u32,
    pub there: u32,
    /// The event there, if there is one.
    pub called_by: Option<Cited>,
}

/// Months on the road after which people would rather go home.
const TIRED_AFTER: i32 = 6;

impl Counts {
    pub(crate) fn prospect(&self) -> Prospect {
        let hands: i64 = self.homes.iter().map(|h| i64::from(h.workers)).sum();
        let pay: i64 = self.homes.iter().map(|h| h.income).sum();
        Prospect {
            pay: pay as f64 / hands.max(1) as f64,
            price: self.market.price.max(BASE_PRICE / 2) as f64,
            has_room: self.free_plots() > 0,
        }
    }

    /// Homes that go short now, of a thousand.
    pub(crate) fn short_permille(&self) -> i64 {
        let short = self.homes.iter().filter(|h| h.short).count();
        (short * 1000 / self.homes.len().max(1)) as i64
    }

    /// Whether anybody is on the road who could settle somewhere.
    pub(crate) fn has_travellers(&self) -> bool {
        let now = self.months();
        self.away.iter().any(|g| g.is_grown(now))
    }

    /// Those on the road, by their place among all who are away.
    pub(crate) fn travellers(&self) -> Vec<usize> {
        let now = self.months();
        let settles = |n: &usize| self.away[*n].souls.iter().all(|s| s.may_settle(now));
        let grown = |n: &usize| self.away[*n].is_grown(now) && settles(n);
        (0..self.away.len()).filter(grown).collect()
    }

    /// Who found no better place goes home in the end, if there is room.
    pub(crate) fn come_back(&mut self) {
        let now = self.months();
        let mut heads = 0;
        while self.free_plots() > 0 {
            let tired = |g: &Gone| now - g.since >= TIRED_AFTER && g.is_grown(now);
            let Some(n) = self.away.iter().position(tired) else {
                break;
            };
            let gone = self.away.remove(n);
            let mut home = Home {
                house: gone.house,
                souls: gone.souls,
                purse: gone.purse,
                ..Home::default()
            };
            home.souls.iter_mut().for_each(Soul::come_home);
            heads += home.souls.len();
            self.homes.push(home);
        }
        if heads > 0 {
            self.census.returned += heads as i64;
            self.moves.come(heads as i64, true);
            let left = self.left_last().unwrap_or(self.origin);
            let told = Told::CameBack {
                heads: heads as u32,
            };
            self.tell(told, &[left]);
            self.recount(true);
        }
    }

    fn left_last(&self) -> Option<EventId> {
        self.latest(|told| matches!(told, Told::Left { .. }))
    }

    /// The one thing here that speaks for coming, if there is one: that nobody starved
    /// is no event, and what kin wrote is found where they came.
    pub(crate) fn why_come(&self, draw: Draw) -> Option<EventId> {
        let full = self.market.band == StoreBand::Ample;
        match draw {
            Draw::Work => Some(self.shop_opened().unwrap_or(self.market.haul)),
            Draw::Food | Draw::Safety => full.then_some(self.market.band_event),
            Draw::Kin => None,
        }
    }

    /// What at home speaks for going there and not staying, besides why they left.
    fn why_go(&self, draw: Draw) -> Option<EventId> {
        let hunger = |t: &Told| {
            let left = |reason| reason == LeaveReason::Hunger;
            matches!(t, Told::Starved { .. })
                || matches!(t, Told::Left { reason, .. } if left(*reason))
        };
        match draw {
            Draw::Work | Draw::Kin => None,
            Draw::Food => self.market.dear,
            Draw::Safety => self.latest(hunger),
        }
    }

    /// A band from another village lives here from now on.
    pub(crate) fn take_in_band(
        &mut self,
        party: Party,
        creed: Option<&Creed>,
        sent: Cited,
        draw: Draw,
    ) -> EventId {
        self.money.received += party.money;
        let first = self.numbered;
        let mut home = Home {
            purse: party.money,
            ..Home::default()
        };
        for (person, elders) in party.people.into_iter().zip(party.elders) {
            let id = self.number();
            home.souls.push(person.soul(id, self.homeland));
            self.kin.miss(id, elders);
            let Founder {
                who,
                given,
                surname,
                ..
            } = person;
            let incomer = Incomer {
                who,
                given,
                surname,
            };
            self.incomers.insert(id, incomer);
        }
        let heads = home.souls.len();
        self.homes.push(home);
        self.census.received += heads as i64;
        self.moves.come(heads as i64, true);
        if let Some(creed) = creed {
            self.listen_to(creed, heads);
        }
        let told = Told::CameFrom {
            sent,
            heads: heads as u32,
            first,
            draw,
        };
        let event = self.tell(told, self.why_come(draw).as_slice());
        self.moves.arrival = Some((event, self.tick));
        self.recount(true);
        event
    }

    /// By the rule of moves a chance is less for those who have no work that feeds them.
    pub(super) fn dares(&self, homes: [usize; 2]) -> f64 {
        if self.rules.moves && homes.iter().any(|h| self.homes[*h].workless) {
            d::SHORT_STORE_FACTOR
        } else {
            1.0
        }
    }
}

impl Gone {
    fn is_grown(&self, now: i32) -> bool {
        self.souls.iter().any(|s| s.age(now) >= m::ADULT_AGE)
    }
}

impl Unwatched {
    /// The band at this place among those away goes to live in `village`, in a land of
    /// this kind. Also returns what tells of it here.
    pub(crate) fn send_on(
        &mut self,
        band: usize,
        (village, land): (SettlementId, Homeland),
        why: &Reason,
        who: &dyn Fn(&Counts, u32) -> Who,
    ) -> (Party, Option<Creed>, EventId) {
        let souls: Vec<&Soul> = self.counts.away[band].souls.iter().collect();
        let names = self.names_of(&souls);
        let counts = &mut self.counts;
        let mut gone = counts.away.remove(band);
        counts.fates.end(gone.house, counts.tick);
        for soul in &mut gone.souls {
            soul.come_home();
            if soul.id < UNSEEN {
                counts.fates.moved.push((soul.id, counts.tick, land));
            }
        }
        let people = gone
            .souls
            .iter()
            .map(|s| Founder::of(s, &names, &|n| who(counts, n)));
        let elders = gone.souls.iter().map(|s| counts.elders(s, who)).collect();
        let party = Party {
            elders,
            people: people.collect(),
            food: 0,
            money: gone.purse,
        };
        let heads = gone.souls.len();
        counts.census.returned += heads as i64;
        counts.census.sent += heads as i64;
        counts.money.sent += gone.purse;
        let left = counts.left_last().unwrap_or(counts.origin);
        let told = Told::WentTo {
            village,
            called_by: why.called_by,
            heads: heads as u32,
            draw: why.draw,
            here: why.here,
            there: why.there,
        };
        let mut because = vec![left];
        because.extend(counts.why_go(why.draw));
        let event = counts.tell(told, &because);
        (party, counts.creed(), event)
    }
}
