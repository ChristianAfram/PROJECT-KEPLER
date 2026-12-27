//! What the years do to a building: rain splashes earth up its walls, moss comes
//! on the north side of its roof and straw greys, until the roof is laid anew.
//!
//! The sim does not say when a house was built, only since when its people are
//! there; that is taken for its age (`approximate`). The meshes are shared by all
//! houses of a shape, so the age goes to `scans/built.wesl` as the mesh's tag.

use bevy::mesh::MeshTag;
use bevy::prelude::*;
use kepler_sim::clock::YEAR;

use super::mesh::hash;
use crate::bridge::Timeline;

/// A roof lasts so long, and up to so much longer, years.
const ROOF_YEARS: i64 = 16;
const ROOF_LUCK: f32 = 12.0;

/// A building that ages, since a tick. `turn` tells one from the next.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aging {
    pub since: i64,
    pub turn: i32,
}

impl Aging {
    /// Whole years of the walls and of the roof.
    fn years(self, now: i64) -> (i64, i64) {
        let walls = ((now - self.since) / YEAR).max(0);
        let lasts = ROOF_YEARS + (ROOF_LUCK * hash(self.turn, 71)) as i64;
        (walls, walls % lasts)
    }

    /// As `scans/built.wesl` reads it: 1 for a building that ages at all, 7 bits
    /// of the roof's years, 7 of the walls'.
    fn tag(self, now: i64) -> u32 {
        let (walls, roof) = self.years(now);
        let bits = |years: i64| years.min(127) as u32;
        1 | bits(roof) << 1 | bits(walls) << 8
    }
}

/// Give every building the age it has by now.
pub fn age(
    mut commands: Commands,
    timeline: Res<Timeline>,
    mut buildings: Query<(Entity, &Aging, Option<&mut MeshTag>)>,
) {
    let now = timeline.world().tick;
    for (entity, aging, tag) in &mut buildings {
        let new = MeshTag::new(aging.tag(now));
        match tag {
            Some(mut tag) => {
                tag.set_if_neq(new);
            }
            None => {
                commands.entity(entity).insert(new);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_roof_is_new_with_its_house_and_again_when_it_is_laid_anew() {
        for turn in 0..40 {
            let house = Aging { since: YEAR, turn };
            assert_eq!(house.years(YEAR), (0, 0));
            assert_eq!(house.years(6 * YEAR), (5, 5));
            let oldest = (1..90).map(|y| house.years(y * YEAR).1).max();
            assert!(oldest.is_some_and(|y| (15..28).contains(&y)), "{oldest:?}");
            assert_eq!(house.years(90 * YEAR).0, 89, "walls stay");
        }
        let one = |turn| Aging { since: 0, turn }.years(40 * YEAR).1;
        assert!(
            (1..20).any(|t| one(t) != one(0)),
            "roofs all laid in a year"
        );
    }

    #[test]
    fn the_tag_keeps_both_ages_apart() {
        let house = Aging { since: 0, turn: 3 };
        let (walls, roof) = house.years(200 * YEAR);
        let tag = house.tag(200 * YEAR);
        assert_eq!(tag & 1, 1);
        assert_eq!(i64::from(tag >> 1 & 127), roof);
        assert_eq!(i64::from(tag >> 8 & 127), walls.min(127));
    }
}
