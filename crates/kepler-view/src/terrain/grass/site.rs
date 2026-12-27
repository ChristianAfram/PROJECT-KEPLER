//! What may grow where: the meadow, the fringes of worn ground, the foot of
//! walls, the river's bank and the forest floor. A land with low shrubs has
//! them in its open ground; one that is bare away from the river has them as a
//! rim of thorn at the edge of the green, and nothing beyond.

use bevy::prelude::*;
use kepler_sim::valley::{Field, Valley};

use crate::scans::biome::{Biome, Flora};
use crate::settlement::plan::{self, Shape};
use crate::space;
use crate::terrain::{ground, river};
use crate::worn::{self, Worn};

/// Bare from here inside worn ground (0.5 is its edge); below it the sward
/// thins towards the bare, from this share of the way.
const BARE: f32 = 0.36;
const FIELD_BARE: f32 = 0.45;
const FRINGE: f32 = 0.15;
/// How thick the grass still is on the village square, where nothing else is.
const GREEN_THICK: f32 = 0.45;
/// Bare shore beside the water, its edge ragged by so much, then a belt of
/// reeds, metres.
const SHORE_M: f32 = 3.2;
const RAGGED_M: f32 = 1.4;
const REEDS_M: f32 = 7.0;
/// Weeds stand this far out from a wall, metres.
pub const WALL_BAND_M: f32 = 0.75;
/// Width of the rim of thorn on either side of the edge of the green, metres,
/// and of the patches in which low shrubs stand together.
const RIM_M: f32 = 110.0;
const CLUMP_M: f32 = 11.0;
/// Nothing grows this close to the barn and the grain column.
const STORE_CLEAR_M: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Growth {
    /// `thick` is 0..=1.
    Meadow {
        thick: f32,
    },
    /// Edge of a lane, field or yard: `thick` falls to 0 where it is trodden.
    Fringe {
        thick: f32,
    },
    Bank,
    Woodland,
    /// Low woody shrubs, `thick` the share of spots that have one.
    Scrub {
        thick: f32,
    },
}

/// The footprint of a building.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub at: Vec2,
    /// Unit vectors over the ground (valley axes): its width and its front.
    pub side: Vec2,
    pub front: Vec2,
    pub half: Vec2,
}

impl Block {
    fn facing_square(valley: &Valley, at: [f32; 2], half: Vec2) -> Self {
        let at = Vec2::from(at);
        let front = (Vec2::from(valley.square) - at).normalize_or(Vec2::Y);
        Self {
            at,
            side: Vec2::new(front.y, -front.x),
            front,
            half,
        }
    }

    pub fn point(&self, local: Vec2) -> [f32; 2] {
        (self.at + self.side * local.x + self.front * local.y).to_array()
    }

    /// Metres outside the walls; negative inside.
    pub fn outside(&self, p: [f32; 2]) -> f32 {
        let d = Vec2::from(p) - self.at;
        let q = Vec2::new(d.dot(self.side), d.dot(self.front)).abs() - self.half;
        q.max(Vec2::ZERO).length() + q.max_element().min(0.0)
    }
}

/// The houses that stand (their plots are trodden) and the workshops.
pub fn blocks(valley: &Valley, worn: &Worn) -> Vec<Block> {
    let homes = valley
        .homes
        .iter()
        .enumerate()
        .filter(|(_, at)| worn.at(**at)[worn::YARD] > 0.9)
        .map(|(plot, at)| {
            let half = Shape::of(plot, Some(0)).half() + 0.2;
            Block::facing_square(valley, *at, half)
        });
    let shops = valley
        .workshops
        .iter()
        .map(|at| Block::facing_square(valley, *at, plan::WORKSHOP_HALF + 0.2));
    homes.chain(shops).collect()
}

fn in_field(field: &Field, p: [f32; 2], margin: f32) -> bool {
    let turn = Vec2::from_angle(-field.angle);
    let at = turn.rotate(Vec2::from(p) - Vec2::from(field.centre)).abs();
    at.x < field.size[0] / 2.0 + margin && at.y < field.size[1] / 2.0 + margin
}

/// The stretches of river that may matter, each with its half width of water.
pub struct River(Vec<([f32; 2], [f32; 2], f32)>);

impl River {
    /// The parts of the river within `reach` of `centre`.
    pub fn around(valley: &Valley, level_mm: i32, centre: [f32; 2], reach: f32) -> Self {
        let line = river::reaches(valley, level_mm);
        let near = |a: [f32; 2], b: [f32; 2]| plan::off_segment(centre, a, b) < reach + 100.0;
        let parts = line
            .windows(2)
            .filter(|pair| near(pair[0].at, pair[1].at))
            .map(|pair| (pair[0].at, pair[1].at, pair[0].half));
        Self(parts.collect())
    }

    pub fn is_near(&self) -> bool {
        !self.0.is_empty()
    }

    /// Metres outside the water; large far from the river.
    pub fn outside(&self, p: [f32; 2]) -> f32 {
        self.0
            .iter()
            .map(|(a, b, half)| plan::off_segment(p, *a, *b) - half)
            .fold(f32::MAX, f32::min)
    }
}

/// Everything near one patch that decides what grows on it.
pub struct Site<'a> {
    pub valley: &'a Valley,
    pub worn: &'a Worn,
    pub river: River,
    pub blocks: Vec<Block>,
    fields: Vec<&'a Field>,
    keep_clear: [[f32; 2]; 2],
    flora: &'static Flora,
    /// How far from the river anything grows, and the river's points that can
    /// be that near to this patch.
    green: Option<(f32, Vec<[f32; 2]>)>,
}

impl<'a> Site<'a> {
    pub fn around(
        valley: &'a Valley,
        worn: &'a Worn,
        level_mm: i32,
        blocks: &[Block],
        store: [[f32; 2]; 2],
        centre: [f32; 2],
        reach: f32,
    ) -> Self {
        let near = |at: [f32; 2], size: f32| plan::distance(at, centre) < reach + size;
        Self {
            valley,
            worn,
            river: River::around(valley, level_mm, centre, reach),
            blocks: blocks
                .iter()
                .copied()
                .filter(|b| near(b.at.to_array(), 9.0))
                .collect(),
            fields: valley
                .fields
                .iter()
                .filter(|f| near(f.centre, Vec2::from(f.size).length()))
                .collect(),
            keep_clear: store,
            flora: &Biome::of(valley.homeland).flora,
            green: valley.homeland.profile().terrain.green_half.map(|half| {
                let points = valley.river.iter().copied();
                let near = |p: &[f32; 2]| plan::distance(*p, centre) < half + RIM_M + reach + 200.0;
                (half, points.filter(near).collect())
            }),
        }
    }

    /// What grows at a point, if anything.
    pub fn growth(&self, p: [f32; 2]) -> Option<Growth> {
        let shore = self.river.outside(p) + RAGGED_M * super::super::noise(p, 5.0, 43);
        if shore < SHORE_M
            || self
                .keep_clear
                .iter()
                .any(|c| plan::distance(p, *c) < STORE_CLEAR_M)
            || self.blocks.iter().any(|b| b.outside(p) < 0.1)
            || self.fields.iter().any(|f| in_field(f, p, 0.5))
        {
            return None;
        }
        let w = self.worn.at(p);
        if w[worn::LANE] > BARE
            || w[worn::COBBLES] > BARE
            || w[worn::YARD] > BARE
            || w[worn::FIELD] > FIELD_BARE
        {
            return None;
        }
        // What is left between the ways over the square is trodden short.
        if plan::distance(p, self.valley.square) < plan::SQUARE_R {
            return Some(Growth::Fringe { thick: GREEN_THICK });
        }
        // Beyond the watered ground there is only the thorn at its rim.
        if let Some(beyond) = self.beyond_green(p)
            && beyond > -0.5 * RIM_M
        {
            let thick = 1.0 - super::super::smooth(0.0, RIM_M, beyond.abs());
            return (thick > 0.0).then_some(Growth::Scrub {
                thick: self.flora.shrubs * thick,
            });
        }
        let (_, rock) = super::super::cover_shares(self.valley, p);
        if rock > 0.45 {
            return None;
        }
        if shore < SHORE_M + REEDS_M {
            return Some(Growth::Bank);
        }
        let forest = super::super::woodland(self.valley, p);
        if forest > 0.5 {
            return Some(Growth::Woodland);
        }
        let trodden = (w[worn::LANE].max(w[worn::COBBLES]).max(w[worn::YARD]) / BARE)
            .max(w[worn::FIELD] / FIELD_BARE);
        if trodden > FRINGE {
            let thick = 1.0 - super::super::smooth(FRINGE, 1.0, trodden);
            return Some(Growth::Fringe { thick });
        }
        Some(Growth::Meadow {
            thick: (1.0 - forest) * (1.0 - rock),
        })
    }

    /// Metres beyond the edge of the watered ground, where the land has one.
    fn beyond_green(&self, p: [f32; 2]) -> Option<f32> {
        let (half, river) = self.green.as_ref()?;
        let near = river.iter().map(|r| plan::distance(*r, p));
        let edge = 45.0 * super::super::noise(p, 90.0, 47);
        Some(near.fold(*half + 2.0 * RIM_M, f32::min) - half + edge)
    }

    /// Rock, or a lane down to the water.
    pub fn too_bare_for_reeds(&self, p: [f32; 2]) -> bool {
        self.worn.at(p)[worn::LANE] > 0.02 || super::super::cover_shares(self.valley, p).1 > 0.6
    }

    /// The same growth as this land has it: thinner or thicker grass, and here
    /// and there a shrub or a fern.
    pub fn cultivated(&self, growth: Growth, p: [f32; 2]) -> Growth {
        let thick = match growth {
            Growth::Meadow { thick } => thick,
            // The groves of an oasis have no forest floor under them.
            Growth::Woodland if self.green.is_some() => 1.0,
            _ => return growth,
        };
        // Shrubs stand together. Where the green has an edge they keep to it.
        let clump = super::super::noise(p, CLUMP_M, 49);
        let spot = super::super::hash((p[0] * 8.0) as i32, (p[1] * 8.0) as i32, 50);
        if self.green.is_none() && clump > 0.15 && spot < 3.0 * self.flora.shrubs {
            return Growth::Scrub { thick: 1.0 };
        }
        if clump < -0.15 && spot < 3.0 * self.flora.ferns {
            return Growth::Woodland;
        }
        Growth::Meadow {
            thick: thick * self.flora.meadow,
        }
    }

    /// Whether weeds may stand at the foot of a wall here.
    pub fn at_wall(&self, p: [f32; 2]) -> bool {
        let w = self.worn.at(p);
        w[worn::LANE] < BARE
            && w[worn::COBBLES] < BARE
            && self.river.outside(p) > SHORE_M
            && self.blocks.iter().all(|b| b.outside(p) > 0.1)
    }

    /// Height of the drawn ground in render space, and its normal. The mesh is
    /// flat triangles 30 m wide, which is not quite [`Valley::height_at`].
    pub fn surface(&self, p: [f32; 2]) -> (f32, Vec3) {
        let valley = self.valley;
        let line = |centre: f32, m: f32| {
            let low = (centre - ground::NEAR_M).max(0.0);
            let high = (centre + ground::NEAR_M).min(kepler_sim::valley::SIZE_M);
            let cell = (high - low) / ((high - low) / ground::CELLS_M[0]).ceil();
            let k = ((m - low) / cell).floor();
            (low + k * cell, cell, (m - low) / cell - k)
        };
        let (x, wide, fx) = line(valley.square[0], p[0]);
        let (y, deep, fy) = line(valley.square[1], p[1]);
        let base = valley.height_at(valley.square);
        let h = |dx: f32, dy: f32| valley.height_at([x + dx, y + dy]) - base;
        let (h00, h11) = (h(0.0, 0.0), h(wide, deep));
        let (height, east, north) = if fx >= fy {
            let h10 = h(wide, 0.0);
            let (e, n) = (h10 - h00, h11 - h10);
            (h00 + e * fx + n * fy, e, n)
        } else {
            let h01 = h(0.0, deep);
            let (e, n) = (h11 - h01, h01 - h00);
            (h00 + e * fx + n * fy, e, n)
        };
        (
            height,
            Vec3::new(-east / wide, 1.0, north / deep).normalize(),
        )
    }

    /// The same point in render space, on the drawn ground.
    pub fn stand(&self, p: [f32; 2]) -> (Vec3, Vec3) {
        let (height, normal) = self.surface(p);
        (space::flat(self.valley, p) + Vec3::Y * height, normal)
    }
}

/// The worn map of a world with `built` plots, as the settlement would draw it.
#[cfg(test)]
pub(super) fn trodden(valley: &Valley, built: usize) -> Worn {
    use bevy::image::Image;

    let mut app = App::new();
    app.insert_resource(crate::bridge::Timeline::of(kepler_sim::Sim::new(
        valley.seed,
    )));
    app.init_resource::<Assets<Image>>();
    app.add_systems(Update, worn::load);
    app.update();
    let mut worn = app.world_mut().remove_resource::<Worn>().expect("loaded");
    let mut images = app.world_mut().resource_mut::<Assets<Image>>();
    worn.follow(valley, built, &mut images);
    worn
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settlement::plan::Square;

    #[test]
    fn nothing_grows_on_lanes_fields_houses_the_square_or_water() {
        for seed in [1, 7] {
            let valley = Valley::generate(seed);
            let worn = trodden(&valley, 30);
            let blocks = blocks(&valley, &worn);
            assert_eq!(blocks.len(), 30 + valley.workshops.len());
            let store = Square::new(&valley);
            let site = Site::around(
                &valley,
                &worn,
                800,
                &blocks,
                [store.barn, store.silo],
                valley.square,
                3_000.0,
            );
            assert_eq!(site.growth(valley.square), None);
            let wet = valley
                .river
                .iter()
                .min_by(|a, b| {
                    plan::distance(**a, valley.square)
                        .total_cmp(&plan::distance(**b, valley.square))
                })
                .expect("a river");
            assert_eq!(site.growth(*wet), None);
            for plot in 0..30 {
                assert_eq!(site.growth(valley.homes[plot]), None);
                assert_eq!(site.growth(plan::doorstep(&valley, plot)), None);
            }
            for field in &valley.fields {
                assert_eq!(site.growth(field.centre), None);
            }
            let green = (0..2_000)
                .map(|i| plan::polar(valley.square, 40.0 + i as f32 * 0.2, i as f32 * 2.4))
                .filter(|p| site.growth(*p).is_some())
                .count();
            assert!(green > 600, "{green}");
        }
    }

    #[test]
    fn the_surface_is_the_height_of_the_sim_at_the_mesh_corners() {
        let valley = Valley::generate(7);
        let worn = trodden(&valley, 0);
        let site = Site::around(
            &valley,
            &worn,
            800,
            &[],
            [[0.0; 2]; 2],
            valley.square,
            100.0,
        );
        for k in 0..40 {
            let p = plan::polar(valley.square, k as f32 * 37.0, k as f32);
            let true_height = valley.height_at(p) - valley.height_at(valley.square);
            assert!((site.surface(p).0 - true_height).abs() < 1.0);
        }
    }

    #[test]
    fn beyond_the_green_there_is_only_the_thorn_at_its_rim() {
        let valley = Valley::generate_in(kepler_sim::Homeland::Desert, 7);
        let worn = trodden(&valley, 30);
        let green = 950.0;
        let off = |p: [f32; 2]| {
            let near = valley.river.iter().map(|r| plan::distance(*r, p));
            near.fold(f32::MAX, f32::min)
        };
        let site = Site::around(
            &valley,
            &worn,
            800,
            &[],
            [[0.0; 2]; 2],
            valley.square,
            3_000.0,
        );
        let (mut thorn, mut far) = (0, 0);
        for i in 0..20_000 {
            let p = plan::polar(valley.square, (i % 2_000) as f32, i as f32 * 2.4);
            match site.growth(p) {
                Some(Growth::Scrub { .. }) => thorn += 1,
                Some(_) if off(p) > green + RIM_M => far += 1,
                _ => {}
            }
        }
        assert!(thorn > 0 && far == 0, "{thorn} {far}");
    }
}
