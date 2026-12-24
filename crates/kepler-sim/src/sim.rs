//! The handle everything outside the crate holds. It can look at the world,
//! let time pass, and give commands. Nothing else.

use crate::clock::{DAY, HOUR, MONTH, Tick, YEAR, is_due, next_due};
use crate::commands::{self, Command};
use crate::customs::Tradition;
use crate::homeland::Homeland;
use crate::ids::EventId;
use crate::systems;
use crate::valley::Valley;
use crate::world::{StateHash, World};

#[derive(Clone, Debug, PartialEq)]
pub struct Sim {
    world: World,
}

impl Sim {
    /// A world founded in the valley.
    pub fn new(seed: u64) -> Self {
        Self::found(Homeland::Valley, seed)
    }

    /// A world whose people change their customs as they learn.
    pub fn found(homeland: Homeland, seed: u64) -> Self {
        Self::found_with(homeland, seed, Tradition::Living)
    }

    pub fn found_with(homeland: Homeland, seed: u64, tradition: Tradition) -> Self {
        let valley = Valley::generate_in(homeland, seed);
        Self {
            world: World::found(seed, &valley, tradition),
        }
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn hash(&self) -> StateHash {
        self.world.hash()
    }

    pub fn apply(&mut self, command: Command) -> EventId {
        commands::apply(&mut self.world, command)
    }

    /// Let `ticks` sim minutes pass. How a span is cut up never matters:
    /// `advance(a + b)` equals `advance(a); advance(b)`.
    pub fn advance(&mut self, ticks: Tick) {
        let end = self.world.tick + ticks.max(0);
        while self.world.tick < end {
            // HOUR divides every period, so nothing can be due in between.
            self.world.tick = next_due(self.world.tick, HOUR).min(end);
            let now = self.world.tick;
            for system in systems::ORDER {
                if is_due(now, system.period) {
                    (system.run)(&mut self.world);
                }
            }
            if is_due(now, MONTH) {
                self.world.close_month();
            }
        }
    }

    pub fn advance_days(&mut self, days: i64) {
        self.advance(days * DAY);
    }

    pub fn advance_years(&mut self, years: i64) {
        self.advance(years * YEAR);
    }

    pub(crate) fn from_world(mut world: World) -> Self {
        world.events.rebuild_index();
        Self { world }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_founding_is_sound() {
        for seed in 0..50 {
            let sim = Sim::new(seed);
            let w = sim.world();
            assert_eq!(w.audit(), Vec::<String>::new());
            assert_eq!(w.households.len(), 50);
            assert!(
                (160..=240).contains(&w.people.len()),
                "{} people",
                w.people.len()
            );
        }
    }

    #[test]
    fn cutting_time_differently_changes_nothing() {
        let mut whole = Sim::new(3);
        whole.advance(3 * DAY);
        let mut pieces = Sim::new(3);
        for n in [1, 59, 7, 1000] {
            pieces.advance(n);
        }
        pieces.advance(3 * DAY - 1067);
        assert_eq!(whole.hash(), pieces.hash());
    }
}
