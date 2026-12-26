//! Many settlements side by side, each with its place on the land. Whoever looks at
//! one makes it a full world, and whoever looks away lets it be counted again.
//!
//! Looking changes what will happen: the luck of people simulated one by one is not
//! that of people who are counted. So it is a command like any other, given at the end
//! of a month, logged, and the same seed and commands give the same settlements. They
//! do not touch each other, so it does not matter which thread lives which.
//!
//! `approximate`: no trade, no roads and no gods between or over them yet, and none
//! founds another.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::clock::{MONTH, Tick};
use crate::coarse::Hearths;
use crate::coarse::look::Unwatched;
use crate::commands::Command;
use crate::homeland::Homeland;
use crate::ids::{EventId, SettlementId};
use crate::sim::Sim;
use crate::world::StateHash;

/// A place on the land where a settlement can stand. Only the geography knows more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SiteId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    Look(SettlementId),
    LookAway(SettlementId),
    /// A power, where somebody looks.
    Give(SettlementId, Command),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedOrder {
    pub tick: Tick,
    pub order: Order,
}

/// How closely a settlement is simulated.
#[derive(Clone, Debug, PartialEq)]
pub enum Life {
    /// Person by person.
    Full(Box<Sim>),
    /// `approximate`: counted by household.
    Coarse(Box<Unwatched>),
}

impl Life {
    pub fn residents(&self) -> i64 {
        match self {
            Self::Full(sim) => sim.world().residents.len() as i64,
            Self::Coarse(far) => far.counts.heads(),
        }
    }

    pub fn audit(&self) -> Vec<String> {
        match self {
            Self::Full(sim) => sim.world().audit(),
            Self::Coarse(far) => far.counts.audit(),
        }
    }

    pub fn hash(&self) -> StateHash {
        match self {
            Self::Full(sim) => sim.hash(),
            Self::Coarse(far) => far.hash(),
        }
    }

    fn pass(&mut self, months: u32, room: &mut Hearths) {
        match self {
            Self::Full(sim) => sim.advance(Tick::from(months) * MONTH),
            Self::Coarse(far) => far.counts.step_months(i64::from(months), room),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settlement {
    pub id: SettlementId,
    pub site: SiteId,
    /// In its own history, where it is the same event however closely one looks.
    pub founding: EventId,
    /// Where its founders came from. The first ones came from beyond the land.
    pub mother: Option<SettlementId>,
    pub life: Life,
}

impl Settlement {
    /// Of itself and how it came to be where it is.
    pub fn hash(&self) -> StateHash {
        let who = (self.id, self.site, self.founding, self.mother);
        let mut all = blake3::Hasher::new();
        all.update(&postcard::to_stdvec(&who).expect("state serialises"));
        all.update(&self.life.hash().0);
        StateHash(*all.finalize().as_bytes())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settlements {
    tick: Tick,
    /// By id.
    all: Vec<Settlement>,
    orders: Vec<LoggedOrder>,
}

impl Settlements {
    /// The first ones, on these sites. Nobody looks at any of them yet. Those in the
    /// same kind of land have different luck.
    pub fn found(seed: u64, sites: &[(SiteId, Homeland)]) -> Self {
        let first = |(n, (site, land)): (usize, &(SiteId, Homeland))| {
            let alike = sites[..n].iter().filter(|(_, other)| other == land);
            let far = Unwatched::founded(*land, seed + alike.count() as u64);
            Settlement {
                id: SettlementId(n as u32),
                site: *site,
                founding: EventId(0),
                mother: None,
                life: Life::Coarse(Box::new(far)),
            }
        };
        Self {
            tick: 0,
            all: sites.iter().enumerate().map(first).collect(),
            orders: Vec::new(),
        }
    }

    pub fn all(&self) -> &[Settlement] {
        &self.all
    }

    pub fn get(&self, id: SettlementId) -> Option<&Settlement> {
        self.all.get(id.index())
    }

    pub fn orders(&self) -> &[LoggedOrder] {
        &self.orders
    }

    pub fn tick(&self) -> Tick {
        self.tick
    }

    /// `false`, and nothing is logged, for an order that has no effect: to look where
    /// somebody looks already, or to use a power where nobody does.
    pub fn apply(&mut self, order: Order) -> bool {
        let (Order::Look(id) | Order::LookAway(id) | Order::Give(id, _)) = order;
        let Some(settlement) = self.all.get_mut(id.index()) else {
            return false;
        };
        let life = &mut settlement.life;
        match (order, &mut *life) {
            (Order::Look(_), Life::Coarse(far)) => {
                *life = Life::Full(Box::new(far.as_ref().clone().look()));
            }
            (Order::LookAway(_), Life::Full(sim)) => {
                *life = Life::Coarse(Box::new(Unwatched::leave(sim.as_ref().clone())));
            }
            (Order::Give(_, command), Life::Full(sim)) => {
                sim.apply(command);
            }
            _ => return false,
        }
        let tick = self.tick;
        self.orders.push(LoggedOrder { tick, order });
        true
    }

    /// Let so many months pass, on so many threads. Each takes the next settlement
    /// that nobody has lived yet, and has its own room to work in.
    pub fn advance_months(&mut self, months: u32, threads: usize) {
        let waiting = Mutex::new(self.all.iter_mut());
        let next = || {
            waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .next()
        };
        std::thread::scope(|scope| {
            for _ in 0..threads.max(1) {
                scope.spawn(|| {
                    let mut room = Hearths::default();
                    while let Some(settlement) = next() {
                        settlement.life.pass(months, &mut room);
                    }
                });
            }
        });
        self.tick += Tick::from(months) * MONTH;
    }

    /// What these orders made of settlements just founded, at the end of the month of
    /// `until`.
    pub fn replay(mut self, orders: &[LoggedOrder], until: Tick, threads: usize) -> Self {
        for logged in orders {
            self.advance_to(logged.tick, threads);
            self.apply(logged.order);
        }
        self.advance_to(until, threads);
        self
    }

    fn advance_to(&mut self, tick: Tick, threads: usize) {
        let months = (tick - self.tick).max(0) / MONTH;
        if months > 0 {
            self.advance_months(months as u32, threads);
        }
    }

    /// Hash of the complete state, history and orders included.
    pub fn hash(&self) -> StateHash {
        let head = (self.tick, &self.orders);
        let bytes = postcard::to_stdvec(&head).expect("state serialises");
        let mut all = blake3::Hasher::new();
        all.update(&bytes);
        for settlement in &self.all {
            all.update(&settlement.hash().0);
        }
        StateHash(*all.finalize().as_bytes())
    }
}
