//! Walking in one village of a world of many. The world itself lives on the map's
//! thread (`crate::globe::many`); the timeline holds that village's copy, which may
//! live on to the end of the month. What is done in it is told to the thread, and the
//! next month comes from there, with all that came from other villages.
//!
//! Such a copy is not a world of its own: it is saved with the world it belongs to, by
//! that thread, and there is no going back in it.

use std::sync::Arc;

use bevy::prelude::*;
use kepler_sim::clock::Tick;
use kepler_sim::growth::Growth;
use kepler_sim::valley::Valley;
use kepler_sim::{Command, EventId};

use super::{Held, Timeline};
use crate::bridge::worlds::Here;
use crate::globe::many::Guest;

/// What the timeline knows of the world its village belongs to.
pub(super) struct Walk {
    village: u32,
    /// The last minute it may live to alone.
    until: Tick,
    /// The minute somebody asked to skip to, if it lies beyond.
    wanted: Tick,
    /// Whether somebody is down there. Else no time passes in it.
    here: bool,
    told: Vec<(Tick, Command)>,
    growth: Arc<Growth>,
}

impl Walk {
    /// So many of these minutes it may live now.
    pub(super) fn may(&self, now: Tick, ticks: Tick) -> Tick {
        if self.here {
            ticks.min(self.until - now).max(0)
        } else {
            0
        }
    }

    pub(super) fn skip(&mut self, to: Tick) {
        self.wanted = self.wanted.max(to);
    }

    pub(super) fn tell(&mut self, now: Tick, command: Command) {
        self.told.push((now, command));
    }
}

impl Timeline {
    /// The number of the village that is walked in.
    pub fn village(&self) -> Option<u32> {
        self.walk.as_ref().map(|w| w.village)
    }

    /// How the village that is walked in has grown, as of the first of its month.
    pub fn growth(&self) -> Option<&Arc<Growth>> {
        self.walk.as_ref().map(|w| &w.growth)
    }

    /// Time passes in it only while somebody is there.
    pub(crate) fn be_there(&mut self, here: bool) {
        if let Some(walk) = &mut self.walk {
            walk.here = here;
        }
    }

    /// Whether the village has lived to the end of its month and waits for the others.
    pub(crate) fn wants_next_month(&self) -> bool {
        let now = self.world().tick;
        let waits = |w: &Walk| w.here && now >= w.until && (self.speed > 0 || w.wanted > now);
        self.walk.as_ref().is_some_and(waits)
    }

    /// What was done in it since this was last asked.
    pub(crate) fn told(&mut self) -> Vec<(Tick, Command)> {
        let walk = self.walk.as_mut();
        walk.map_or_else(Vec::new, |w| std::mem::take(&mut w.told))
    }

    /// Its next month, or itself again for somebody who comes back.
    pub(crate) fn go_on(&mut self, mut guest: Guest) {
        let Some(walk) = self.walk.as_mut().filter(|w| w.village == guest.village) else {
            return;
        };
        // Done while this month was on the way: the first thing that happens in it.
        for (minute, command) in &mut walk.told {
            *minute = guest.sim.world().tick;
            guest.sim.apply(*command);
        }
        walk.until = guest.until;
        walk.growth = guest.growth;
        let more = walk.wanted - guest.sim.world().tick;
        self.held = Held::Land(Box::new(guest.sim));
        if more > 0 {
            self.skip(more);
        }
    }

    /// It belongs to no other world any more.
    pub(crate) fn end_walk(&mut self) {
        self.walk = None;
    }

    pub(super) fn is_walk(&self) -> bool {
        self.walk.is_some()
    }

    /// As [`Self::command`], and told to the world it belongs to.
    pub(super) fn walk_command(&mut self, command: Command) -> Option<EventId> {
        let (now, land) = (self.world().tick, self.shown());
        self.walk.as_mut()?.tell(now, command);
        Some(self.held.apply(land, command))
    }
}

/// Put a village in place of the world on screen. Its scene is built by
/// [`crate::moving`], step by step.
pub(crate) fn walk_in(world: &mut World, guest: Guest, valley: Valley) {
    let old = world.resource::<Timeline>();
    let walk = Walk {
        village: guest.village,
        until: guest.until,
        wanted: 0,
        here: false,
        told: Vec::new(),
        growth: guest.growth,
    };
    let timeline = Timeline {
        held: Held::Land(Box::new(guest.sim)),
        shown: 0,
        visit: old.visit + 1,
        valley,
        speed: old.resume,
        resume: old.resume,
        carry: 0.0,
        kept: None,
        walk: Some(walk),
    };
    world.insert_resource(timeline);
    // Its own thread keeps the world of many, not the menu's saves.
    world.insert_resource(Here::default());
}
