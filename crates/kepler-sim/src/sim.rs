//! The handle everything outside the crate holds. It can look at the world,
//! let time pass, and give commands. Nothing else.

use crate::clock::{DAY, Tick, YEAR};
use crate::commands::{self, Command};
use crate::customs::Tradition;
use crate::gods::WithGods;
use crate::homeland::Homeland;
use crate::ids::EventId;
use crate::tales::WithMyths;
use crate::ties::{Bonds, Ties};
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
        Self::found_among(homeland, seed, tradition, WithGods::Off)
    }

    /// The same, with or without gods who live on what people believe.
    pub fn found_among(
        homeland: Homeland,
        seed: u64,
        tradition: Tradition,
        gods: WithGods,
    ) -> Self {
        let valley = Valley::generate_in(homeland, seed);
        let world = World::found(seed, &valley, tradition);
        Self { world }.with_gods(gods)
    }

    /// The same founding, with gods if they are asked for. Only for a world in which
    /// no time has passed and that has none.
    pub fn with_gods(mut self, gods: WithGods) -> Self {
        assert_eq!(self.world.tick, 0, "gods come at the founding");
        assert!(self.world.gods.is_none(), "gods come once");
        if gods == WithGods::On {
            self.world.gods_come();
        }
        self
    }

    /// The same founding, with or without ties between people. Only for a world in
    /// which no time has passed.
    pub fn with_ties(mut self, bonds: Bonds) -> Self {
        assert_eq!(self.world.tick, 0, "ties are chosen at the founding");
        self.world.bind(bonds);
        self
    }

    /// The same founding, with or without stories that are told and lives that can be
    /// lived. Only for a world in which no time has passed.
    pub fn with_myths(mut self, myths: WithMyths) -> Self {
        assert_eq!(self.world.tick, 0, "myths are chosen at the founding");
        self.world.tell(myths);
        self
    }

    /// This world from here on, had everybody just met: no ties, no feuds and no
    /// tempers. For telling what they change.
    pub fn as_strangers(&self) -> Self {
        let mut world = self.world.clone();
        world.ties = world.ties.as_ref().map(Ties::of_strangers);
        Self { world }
    }

    /// This world from here on under other luck: the same land, the same people and all
    /// that has happened, but every die that is still to be thrown falls another way. For
    /// telling what a choice changed from what luck did. It cannot be saved as such: what
    /// is loaded has the luck of its seed again.
    pub fn with_other_luck(&self, luck: u64) -> Self {
        let mut world = self.world.clone();
        world.other_luck = luck;
        Self { world }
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
        self.world.advance(ticks);
    }

    pub fn advance_days(&mut self, days: i64) {
        self.advance(days * DAY);
    }

    pub fn advance_years(&mut self, years: i64) {
        self.advance(years * YEAR);
    }

    pub(crate) fn into_world(self) -> World {
        self.world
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
