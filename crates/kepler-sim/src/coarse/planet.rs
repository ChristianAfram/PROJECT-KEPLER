//! Many settlements side by side. Whoever looks at one makes it a full world, and
//! whoever looks away lets it be counted again.
//!
//! Looking changes what will happen: the luck of people simulated one by one is not
//! that of people who are counted. So it is a command like any other, given at the end
//! of a month, logged, and the same seed and commands give the same planet. The
//! settlements do not touch each other, so it does not matter which thread lives which.
//!
//! `approximate`: no trade, no roads and no gods between or over them yet.

use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::look::Unwatched;
use crate::clock::{MONTH, Tick};
use crate::commands::Command;
use crate::homeland::Homeland;
use crate::sim::Sim;
use crate::world::StateHash;

/// `place` is the index in [`Planet::places`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    Look {
        place: u32,
    },
    LookAway {
        place: u32,
    },
    /// A power, where somebody looks.
    Give {
        place: u32,
        command: Command,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedOrder {
    pub tick: Tick,
    pub order: Order,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Settlement {
    Watched(Box<Sim>),
    Unwatched(Box<Unwatched>),
}

impl Settlement {
    pub fn residents(&self) -> i64 {
        match self {
            Self::Watched(sim) => sim.world().residents.len() as i64,
            Self::Unwatched(far) => far.counts.heads(),
        }
    }

    pub fn audit(&self) -> Vec<String> {
        match self {
            Self::Watched(sim) => sim.world().audit(),
            Self::Unwatched(far) => far.counts.audit(),
        }
    }

    pub fn hash(&self) -> StateHash {
        match self {
            Self::Watched(sim) => sim.hash(),
            Self::Unwatched(far) => far.hash(),
        }
    }

    fn live(&mut self, months: u32) {
        match self {
            Self::Watched(sim) => sim.advance(Tick::from(months) * MONTH),
            Self::Unwatched(far) => (0..months).for_each(|_| far.counts.step()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Planet {
    seed: u64,
    tick: Tick,
    places: Vec<Settlement>,
    orders: Vec<LoggedOrder>,
}

impl Planet {
    /// Nobody looks at any of them yet. The lands take turns.
    pub fn new(seed: u64, places: u32) -> Self {
        let lands = Homeland::ALL.len() as u64;
        let found = |n: u64| {
            let land = Homeland::ALL[(n % lands) as usize];
            Settlement::Unwatched(Box::new(Unwatched::founded(land, seed + n / lands)))
        };
        Self {
            seed,
            tick: 0,
            places: (0..u64::from(places)).map(found).collect(),
            orders: Vec::new(),
        }
    }

    pub fn places(&self) -> &[Settlement] {
        &self.places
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
        let (Order::Look { place } | Order::LookAway { place } | Order::Give { place, .. }) = order;
        let Some(settlement) = self.places.get_mut(place as usize) else {
            return false;
        };
        match (order, &mut *settlement) {
            (Order::Look { .. }, Settlement::Unwatched(far)) => {
                let sim = far.as_ref().clone().look();
                *settlement = Settlement::Watched(Box::new(sim));
            }
            (Order::LookAway { .. }, Settlement::Watched(sim)) => {
                let far = Unwatched::leave(sim.as_ref().clone());
                *settlement = Settlement::Unwatched(Box::new(far));
            }
            (Order::Give { command, .. }, Settlement::Watched(sim)) => {
                sim.apply(command);
            }
            _ => return false,
        }
        let tick = self.tick;
        self.orders.push(LoggedOrder { tick, order });
        true
    }

    /// Let so many months pass, on so many threads. Each takes the next settlement
    /// that nobody has lived yet.
    pub fn advance_months(&mut self, months: u32, threads: usize) {
        let waiting = Mutex::new(self.places.iter_mut());
        let next = || {
            waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .next()
        };
        std::thread::scope(|scope| {
            for _ in 0..threads.max(1) {
                scope.spawn(|| {
                    while let Some(settlement) = next() {
                        settlement.live(months);
                    }
                });
            }
        });
        self.tick += Tick::from(months) * MONTH;
    }

    /// The planet that these orders made, at the end of the month of `until`.
    pub fn replay(
        seed: u64,
        places: u32,
        orders: &[LoggedOrder],
        until: Tick,
        threads: usize,
    ) -> Self {
        let mut planet = Self::new(seed, places);
        for logged in orders {
            planet.advance_to(logged.tick, threads);
            planet.apply(logged.order);
        }
        planet.advance_to(until, threads);
        planet
    }

    fn advance_to(&mut self, tick: Tick, threads: usize) {
        let months = (tick - self.tick).max(0) / MONTH;
        if months > 0 {
            self.advance_months(months as u32, threads);
        }
    }

    /// Hash of the complete state, history and orders included.
    pub fn hash(&self) -> StateHash {
        let head = (self.seed, self.tick, &self.orders);
        let bytes = postcard::to_stdvec(&head).expect("state serialises");
        let mut all = blake3::Hasher::new();
        all.update(&bytes);
        for settlement in &self.places {
            all.update(&settlement.hash().0);
        }
        StateHash(*all.finalize().as_bytes())
    }
}
