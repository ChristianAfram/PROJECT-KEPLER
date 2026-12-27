//! What a place has at hand to make something of: clay, stone, wood, ore, salt, water in
//! the ground, a stream, a harbour, grass for beasts.
//!
//! It follows from the planet alone, so it is the same whoever settles there and when,
//! and before and after a save. The rock comes by the seed, in belts: the hard and the
//! folded has stone and ore, low wet ground has clay.
//!
//! `approximate`: a place has a thing or has it not. No lode is ever dug empty.

use serde::{Deserialize, Serialize};

use super::grain::{Grain, smooth};
use super::{Flow, Planet, Plants, Reason, Site, SiteId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Thing {
    Clay,
    Stone,
    Wood,
    Ore,
    Salt,
    GroundWater,
    Stream,
    Harbour,
    /// Grass, and so oxen, cows, sheep or reindeer.
    Herd,
    // These no planet gives, they come with the years:
    /// A way that a laden beast can go.
    Path,
    /// Hands for a great work, and people enough to need a book.
    Crowd,
    Throng,
    /// Three ways that meet.
    Meeting,
}

impl Thing {
    pub const ALL: [Self; 13] = [
        Self::Clay,
        Self::Stone,
        Self::Wood,
        Self::Ore,
        Self::Salt,
        Self::GroundWater,
        Self::Stream,
        Self::Harbour,
        Self::Herd,
        Self::Path,
        Self::Crowd,
        Self::Throng,
        Self::Meeting,
    ];

    /// To follow "at hand:".
    pub fn title(self) -> &'static str {
        match self {
            Self::Clay => "clay in the ground",
            Self::Stone => "stone in the hills",
            Self::Wood => "timber",
            Self::Ore => "ore in the rock",
            Self::Salt => "salt water",
            Self::GroundWater => "water in the ground",
            Self::Stream => "a stream",
            Self::Harbour => "a safe shore",
            Self::Herd => "beasts on the grass",
            Self::Path => "a trodden way",
            Self::Crowd => "enough hands",
            Self::Throng => "more people than anybody knows by name",
            Self::Meeting => "three ways that meet",
        }
    }
}

/// Some of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Things(u16);

impl Things {
    pub const fn of(all: &[Thing]) -> Self {
        let (mut bits, mut n) = (0, 0);
        while n < all.len() {
            bits |= 1 << all[n] as u16;
            n += 1;
        }
        Self(bits)
    }

    pub fn has(self, thing: Thing) -> bool {
        self.0 & 1 << thing as u16 != 0
    }

    pub fn set(&mut self, thing: Thing, there: bool) {
        self.0 = self.0 & !(1 << thing as u16) | u16::from(there) << thing as u16;
    }

    /// The first of these that is there, too.
    pub fn first_of(self, others: Self) -> Option<Thing> {
        Thing::ALL
            .into_iter()
            .find(|t| self.has(*t) && others.has(*t))
    }

    pub fn iter(self) -> impl Iterator<Item = Thing> {
        Thing::ALL.into_iter().filter(move |t| self.has(*t))
    }
}

/// Waves of the rock per planet radius: a belt of it is some 300 km wide.
const BELTS: f64 = 11.0;

/// The rock under a planet. Made once, asked for every village.
#[derive(Clone, Debug)]
pub struct Lodes {
    ore: Grain,
    salt: Grain,
    clay: Grain,
}

impl Lodes {
    pub fn new(planet: &Planet) -> Self {
        Self {
            ore: Grain::new(planet.seed, "planet-ore"),
            salt: Grain::new(planet.seed, "planet-salt"),
            clay: Grain::new(planet.seed, "planet-clay"),
        }
    }

    pub fn at(&self, planet: &Planet, site: &Site) -> Things {
        let (c, p) = (site.cell, site.place);
        let i = c.index();
        let ring = || planet.sphere.neighbours(c).iter();
        let steep = planet.steep[i];
        let river = Flow::of(site.river_m3_s);
        let plants = planet.plants[i];
        // Folded land shows its rock.
        let bare = smooth(8.0, 45.0, steep);
        let ore = self.ore.rough(p, BELTS, 3) + 0.35 * bare;
        let clay = self.clay.rough(p, 2.0 * BELTS, 2) + if river.is_river() { 0.3 } else { 0.0 };
        let salt_lake =
            |c: usize| planet.lake[c].is_some_and(|l| planet.lakes[usize::from(l)].salt);
        let salty = ring().any(|m| planet.sea[m.index()] || salt_lake(m.index()));
        let rock_salt = self.salt.rough(p, BELTS, 2) > 0.55;
        let around = ring().map(|m| planet.wood[m.index()]).sum::<f64>() / ring().len() as f64;
        let wood = 0.7 * planet.wood[i] + 0.3 * around;
        let there = [
            (Thing::Clay, clay > 0.0 && steep < 40.0),
            (Thing::Stone, bare > 0.05 || planet.height[i] > 500.0),
            (Thing::Wood, wood > 0.12),
            (Thing::Ore, ore > 0.1),
            (Thing::Salt, salty || rock_salt),
            (Thing::GroundWater, planet.damp[i] > 0.3 || river.is_river()),
            (Thing::Stream, river.is_river()),
            (Thing::Harbour, site.reasons.get(Reason::Harbour) > 0),
            (Thing::Herd, plants != Plants::Desert && wood < 0.65),
        ];
        let mut things = Things::default();
        for (thing, there) in there {
            things.set(thing, there);
        }
        things
    }
}

impl Planet {
    /// For one place. Whoever asks for many keeps the [`Lodes`].
    pub fn things_at(&self, site: SiteId) -> Things {
        let site = self.site(site);
        site.map_or(Things::default(), |s| Lodes::new(self).at(self, s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_is_there_or_not() {
        let mut things = Things::of(&[Thing::Clay, Thing::Meeting]);
        assert!(things.has(Thing::Clay) && things.has(Thing::Meeting) && !things.has(Thing::Ore));
        things.set(Thing::Clay, false);
        things.set(Thing::Ore, true);
        assert_eq!(things, Things::of(&[Thing::Ore, Thing::Meeting]));
        assert_eq!(things.iter().count(), 2);
        let wanted = Things::of(&[Thing::Stone, Thing::Ore]);
        assert_eq!(things.first_of(wanted), Some(Thing::Ore));
    }
}
