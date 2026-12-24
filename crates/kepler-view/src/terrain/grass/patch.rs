//! One patch of plants as one mesh, in three tiers: blades and everything small
//! close by, tufts further out, broad clumps far off. Every plant carries the
//! distance from the eye at which the shader lets it sink away, so a patch
//! appears and goes with nothing of it visible.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::super::{hash, noise};
use super::site::{Growth, Site, WALL_BAND_M};
use crate::space;

/// The tiles of the atlas, in the order of `scripts/grass.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tile {
    Tuft,
    Bunch,
    Short,
    Sward,
    Tall,
    Reedy,
    Clumps,
    Dandelion,
    Nettle,
    Weed,
    Celandine,
    Daisy,
    Periwinkle,
    Fern,
    Thistle,
    White,
}

impl Tile {
    /// Its top left corner in the atlas, in uv.
    fn corner(self) -> Vec2 {
        let t = self as usize;
        Vec2::new((t % 4) as f32, (t / 4) as f32) * 0.25
    }

    /// Width over height of what was photographed, as `scripts/grass.py` says.
    fn aspect(self) -> f32 {
        [
            0.96, 1.23, 1.53, 1.63, 1.65, 1.72, 1.3, 3.3, 1.5, 1.93, 3.9, 2.8, 1.17, 2.4, 1.2, 1.0,
        ][self as usize]
    }
}

/// How the shader treats a plant through the year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Grass,
    Flower,
    /// Seed heads and dry stems: they stand through snow.
    Stalk,
    Weed,
    Fern,
    /// Thorn, bilberry or heather: woody, the same all year.
    Shrub,
    /// The belt at the water's edge that is seen from far off.
    Reed,
}

/// One mesh per cell per tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tier {
    Near,
    Middle,
    Far,
}

pub const TIERS: [Tier; 3] = [Tier::Near, Tier::Middle, Tier::Far];

impl Tier {
    pub fn cell_m(self) -> f32 {
        [12.0, 32.0, 48.0][self as usize]
    }

    /// Where the last plant of the tier has sunk away, metres from the eye.
    pub fn reach_m(self) -> f32 {
        [46.0, 170.0, 320.0][self as usize]
    }

    /// Spacing of the clumps, metres.
    fn step_m(self) -> f32 {
        [0.35, 0.6, 1.4][self as usize]
    }

    /// Each plant picks its own end in this range, so no edge shows.
    pub fn end_m(self, reach_share: f32, r: f32) -> f32 {
        self.reach_m() * reach_share * (0.7 + 0.3 * r)
    }
}

/// How far from the middle of the white tile the uv of a blade's edge lies.
const EDGE_U: f32 = 0.05;

#[derive(Default)]
struct Plants {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    /// Height above the root; `1000 * kind + end`.
    lives: Vec<[f32; 2]>,
    /// Offset from the root over the ground, share of the height, tone.
    roots: Vec<[f32; 4]>,
    indices: Vec<u32>,
    low: Vec3,
    high: Vec3,
}

/// A plant being put down.
#[derive(Clone, Copy)]
struct Plant {
    /// Relative to the patch.
    root: Vec3,
    normal: Vec3,
    end: f32,
    tone: f32,
    kind: Kind,
}

impl Plants {
    fn vertex(&mut self, plant: &Plant, offset: Vec3, share: f32, uv: Vec2) -> u32 {
        let at = plant.root + offset;
        self.low = self.low.min(at);
        self.high = self.high.max(at);
        self.positions.push(at.to_array());
        self.normals.push(plant.normal.to_array());
        self.uvs.push(uv.to_array());
        let kind = 1_000.0 * f32::from(plant.kind as u8);
        self.lives.push([offset.y, kind + plant.end]);
        self.roots.push([offset.x, offset.z, share, plant.tone]);
        self.positions.len() as u32 - 1
    }

    /// An upright photograph, turned by `yaw` and leaning.
    fn card(&mut self, plant: &Plant, tile: Tile, height: f32, yaw: f32, lean: Vec2) {
        let across = Vec3::new(yaw.cos(), 0.0, yaw.sin()) * (height * tile.aspect() * 0.5);
        let corner = tile.corner();
        let top = Vec3::new(lean.x, 1.0, lean.y) * height;
        let foot = Vec3::Y * -0.04;
        let [a, b, c, d] = [
            (foot - across, 0.0, Vec2::new(0.004, 0.248)),
            (foot + across, 0.0, Vec2::new(0.246, 0.248)),
            (top + across, 1.0, Vec2::new(0.246, 0.004)),
            (top - across, 1.0, Vec2::new(0.004, 0.004)),
        ]
        .map(|(offset, share, uv)| self.vertex(plant, offset, share, corner + uv));
        self.indices.extend([a, b, c, a, c, d]);
    }

    /// Two cards across each other, for plants looked at from all sides.
    fn cross(&mut self, plant: &Plant, tile: Tile, height: f32, yaw: f32, lean: Vec2) {
        self.card(plant, tile, height, yaw, lean);
        self.card(plant, tile, height, yaw + TAU / 4.0, lean);
    }

    /// A single blade: narrow at both ends, bending over towards `lean`. Its
    /// uv says which edge a vertex is on, so that the shader can give it its
    /// few millimetres, or more where those would fall between pixels.
    fn blade(&mut self, plant: &Plant, foot: Vec2, lean: Vec2, height: f32) {
        let at = |t: f32| {
            let out = foot + lean * t * t * height;
            Vec3::new(out.x, height * (t - 0.18 * t * t * lean.length()), out.y)
        };
        let white = Tile::White.corner() + 0.125;
        let edge = Vec2::X * EDGE_U;
        let mid = at(0.45);
        let [a, b, c, d] = [
            (at(0.0), 0.0, white),
            (mid, 0.5, white + edge),
            (at(1.0), 1.0, white),
            (mid, 0.5, white - edge),
        ]
        .map(|(offset, share, uv)| self.vertex(plant, offset, share, uv));
        self.indices.extend([a, b, c, a, c, d]);
    }

    /// A stem with a head of seed.
    fn stalk(&mut self, plant: &Plant, lean: Vec2, height: f32) {
        let white = Tile::White.corner() + 0.125;
        let across = Vec3::new(-lean.y, 0.0, lean.x).normalize_or(Vec3::X);
        let top = Vec3::new(lean.x * height, height, lean.y * height);
        let up = top.normalize();
        let [a, b, c] = [(-across * 0.004, 0.0), (across * 0.004, 0.0), (top, 0.85)]
            .map(|(offset, share)| self.vertex(plant, offset, share, white));
        self.indices.extend([a, b, c]);
        let [d, e, f, g] = [
            (top - up * 0.07, 0.9),
            (top + across * 0.012, 0.95),
            (top + up * 0.07, 1.0),
            (top - across * 0.012, 0.95),
        ]
        .map(|(offset, share)| self.vertex(plant, offset, share, white));
        self.indices.extend([d, e, f, d, f, g]);
    }

    fn mesh(self) -> Option<(Mesh, Aabb)> {
        if self.indices.is_empty() {
            return None;
        }
        // Room for the wind.
        let slack = Vec3::splat(0.5);
        let bounds = Aabb::from_min_max(self.low - slack, self.high + slack);
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.lives)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.roots)
        .with_inserted_indices(Indices::U32(self.indices));
        Some((mesh, bounds))
    }
}

/// Repeatable numbers for one spot of the lattice.
struct Dice {
    i: i32,
    j: i32,
    salt: u32,
}

impl Dice {
    fn roll(&mut self) -> f32 {
        self.salt += 1;
        hash(self.i, self.j, self.salt)
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.roll()
    }

    fn pick<const N: usize>(&mut self, of: [Tile; N]) -> Tile {
        of[((self.roll() * N as f32) as usize).min(N - 1)]
    }

    fn lean(&mut self, most: f32) -> Vec2 {
        Vec2::from_angle(self.between(0.0, TAU)) * self.between(0.0, most)
    }
}

/// Which flower fills the drift a point lies in, if it lies in one.
fn drift(p: [f32; 2]) -> Option<Tile> {
    if noise(p, 13.0, 201) + 0.4 * noise(p, 47.0, 202) < 0.42 {
        return None;
    }
    let which = noise(p, 38.0, 203);
    Some(if which < -0.22 {
        Tile::Periwinkle
    } else if which < 0.05 {
        Tile::Daisy
    } else if which < 0.34 {
        Tile::Dandelion
    } else {
        Tile::Celandine
    })
}

/// Tall growth: rank patches in the meadow that nobody grazes short.
fn rank(p: [f32; 2]) -> f32 {
    (0.5 + 0.8 * noise(p, 9.0, 204) + 0.45 * noise(p, 31.0, 205)).clamp(0.0, 1.0)
}

/// A low woody shrub: a few crossed tufts leaning apart, `height` tall.
fn shrub(out: &mut Plants, plant: Plant, height: f32, dice: &mut Dice) {
    let plant = Plant {
        kind: Kind::Shrub,
        ..plant
    };
    let yaw = dice.between(0.0, TAU);
    let tile = dice.pick([Tile::Thistle, Tile::Clumps, Tile::Bunch]);
    out.cross(&plant, tile, height, yaw, dice.lean(0.3));
    out.card(&plant, Tile::Tall, height * 0.8, yaw + 0.8, dice.lean(0.6));
}

/// Grass as thick as the sward is here: a tuft and, close by, single blades.
fn sward(out: &mut Plants, plant: &Plant, tier: Tier, p: [f32; 2], thick: f32, dice: &mut Dice) {
    let tall = rank(p);
    // Trodden grass is short as well as thin.
    let height = (0.15 + 0.22 * tall * tall) * dice.between(0.8, 1.25) * (0.35 + 0.65 * thick);
    let yaw = dice.between(0.0, TAU);
    if tier == Tier::Near {
        for _ in 0..5 {
            let foot = dice.lean(0.19);
            let lean = dice.lean(0.35);
            out.blade(plant, foot, lean, height * dice.between(0.7, 1.45));
        }
    }
    let tile = dice.pick([Tile::Tuft, Tile::Short, Tile::Sward, Tile::Clumps]);
    out.card(plant, tile, height * 1.15, yaw, dice.lean(0.2));
    if tier == Tier::Near {
        // A second, lower tuft beside it closes the sward seen from above.
        let beside = dice.lean(0.24);
        let under = Plant {
            root: plant.root + Vec3::new(beside.x, 0.0, beside.y),
            ..*plant
        };
        let tile = dice.pick([Tile::Tuft, Tile::Short]);
        out.card(&under, tile, height * 0.95, yaw + 1.9, dice.lean(0.45));
    }
}

fn near(out: &mut Plants, plant: Plant, growth: Growth, p: [f32; 2], dice: &mut Dice) {
    let tall = rank(p);
    let yaw = dice.between(0.0, TAU);
    match growth {
        Growth::Meadow { thick } => {
            if dice.roll() > 0.25 + 0.75 * thick {
                return;
            }
            sward(out, &plant, Tier::Near, p, 1.0, dice);
            if dice.roll() < 0.02 + 0.09 * tall {
                let stem = Plant {
                    kind: Kind::Stalk,
                    ..plant
                };
                out.stalk(&stem, dice.lean(0.2), dice.between(0.3, 0.6));
            }
            if let Some(flower) = drift(p)
                && dice.roll() < 0.13
            {
                let bloom = Plant {
                    kind: Kind::Flower,
                    ..plant
                };
                out.cross(
                    &bloom,
                    flower,
                    dice.between(0.14, 0.27),
                    yaw,
                    dice.lean(0.2),
                );
            }
        }
        Growth::Fringe { thick } => {
            if dice.roll() < thick {
                sward(out, &plant, Tier::Near, p, thick, dice);
            }
            if dice.roll() < 0.07 {
                let weed = Plant {
                    kind: Kind::Weed,
                    ..plant
                };
                let tile = dice.pick([Tile::Weed, Tile::Dandelion, Tile::Bunch, Tile::Thistle]);
                out.cross(&weed, tile, dice.between(0.12, 0.3), yaw, dice.lean(0.2));
            }
        }
        Growth::Bank => {
            sward(out, &plant, Tier::Near, p, 1.0, dice);
            if dice.roll() < 0.14 {
                let tile = dice.pick([Tile::Reedy, Tile::Tall, Tile::Bunch]);
                out.card(&plant, tile, dice.between(0.45, 0.95), yaw, dice.lean(0.2));
            }
        }
        Growth::Scrub { thick } => {
            if dice.roll() < thick {
                shrub(out, plant, dice.between(0.3, 0.9), dice);
            } else if dice.roll() < 0.25 * thick {
                // Dry tufts between the thorns.
                let tuft = Plant {
                    kind: Kind::Stalk,
                    ..plant
                };
                out.stalk(&tuft, dice.lean(0.5), dice.between(0.15, 0.35));
                out.stalk(&tuft, dice.lean(0.5), dice.between(0.15, 0.35));
            }
        }
        Growth::Woodland => {
            if dice.roll() < 0.07 {
                let fern = Plant {
                    kind: Kind::Fern,
                    ..plant
                };
                out.cross(
                    &fern,
                    Tile::Fern,
                    dice.between(0.3, 0.7),
                    yaw,
                    dice.lean(0.15),
                );
            } else if dice.roll() < 0.18 {
                out.card(
                    &plant,
                    Tile::Tuft,
                    dice.between(0.08, 0.2),
                    yaw,
                    dice.lean(0.3),
                );
            }
        }
    }
}

fn middle(out: &mut Plants, plant: Plant, growth: Growth, p: [f32; 2], dice: &mut Dice) {
    let tall = rank(p);
    let yaw = dice.between(0.0, TAU);
    match growth {
        Growth::Meadow { thick } => {
            if dice.roll() > 0.25 + 0.75 * thick {
                return;
            }
            if let Some(flower) = drift(p)
                && dice.roll() < 0.2
            {
                let bloom = Plant {
                    kind: Kind::Flower,
                    ..plant
                };
                out.card(&bloom, flower, dice.between(0.18, 0.3), yaw, dice.lean(0.2));
                return;
            }
            sward(out, &plant, Tier::Middle, p, 1.0, dice);
            if dice.roll() < 0.05 * tall {
                let tile = dice.pick([Tile::Tall, Tile::Bunch]);
                out.card(&plant, tile, dice.between(0.3, 0.55), yaw, dice.lean(0.2));
            }
        }
        Growth::Fringe { thick } => {
            if dice.roll() < thick {
                sward(out, &plant, Tier::Middle, p, thick, dice);
            }
        }
        Growth::Bank => {
            if dice.roll() < 0.7 {
                let tile = dice.pick([Tile::Reedy, Tile::Tall, Tile::Bunch, Tile::Clumps]);
                out.card(&plant, tile, dice.between(0.35, 0.95), yaw, dice.lean(0.2));
            }
        }
        Growth::Scrub { thick } => {
            if dice.roll() < thick {
                shrub(out, plant, dice.between(0.35, 1.0), dice);
            }
        }
        Growth::Woodland => {
            if dice.roll() < 0.16 {
                let fern = Plant {
                    kind: Kind::Fern,
                    ..plant
                };
                out.card(
                    &fern,
                    Tile::Fern,
                    dice.between(0.4, 0.8),
                    yaw,
                    dice.lean(0.15),
                );
            }
        }
    }
}

fn far(out: &mut Plants, plant: Plant, growth: Growth, p: [f32; 2], dice: &mut Dice) {
    let tall = rank(p);
    let yaw = dice.between(0.0, TAU);
    let low = (0.22 + 0.26 * tall * tall) * dice.between(0.85, 1.2);
    let (tile, height) = match growth {
        Growth::Meadow { thick } if dice.roll() < thick => {
            (dice.pick([Tile::Clumps, Tile::Sward, Tile::Short]), low)
        }
        Growth::Bank => (
            dice.pick([Tile::Reedy, Tile::Clumps]),
            dice.between(0.5, 1.0),
        ),
        Growth::Fringe { thick } if dice.roll() < thick => {
            (Tile::Clumps, low * (0.35 + 0.65 * thick))
        }
        Growth::Scrub { thick } if dice.roll() < thick => {
            let plant = Plant {
                kind: Kind::Shrub,
                ..plant
            };
            let height = dice.between(0.5, 1.2);
            out.card(&plant, Tile::Thistle, height, yaw, dice.lean(0.2));
            return;
        }
        _ => return,
    };
    out.card(&plant, tile, height, yaw, dice.lean(0.2));
}

/// Nettles and long grass along the foot of the walls.
fn walls(
    out: &mut Plants,
    site: &Site,
    (tier, reach_share): (Tier, f32),
    origin: Vec3,
    cell: (i32, i32),
) {
    let size = tier.cell_m();
    let step = if tier == Tier::Near { 0.24 } else { 0.6 };
    for (n, block) in site.blocks.iter().enumerate() {
        let out_by = 0.12;
        let (w, d) = (block.half.x + out_by, block.half.y + out_by);
        let corners = [(-w, -d), (w, -d), (w, d), (-w, d)].map(|c| Vec2::new(c.0, c.1));
        let mut k = 0;
        for side in 0..4 {
            let (a, b) = (corners[side], corners[(side + 1) % 4]);
            let count = (a.distance(b) / step) as i32;
            for s in 0..count {
                k += 1;
                let along = a.lerp(b, (s as f32 + 0.5) / count as f32);
                // The door stays clear.
                if side == 2 && along.x.abs() < 1.6 {
                    continue;
                }
                let at = block.point(along);
                let mut dice = Dice {
                    i: (at[0] * 7.0) as i32,
                    j: (at[1] * 7.0) as i32,
                    salt: 300 + n as u32 + k,
                };
                let further = 1.0 + dice.roll() * (WALL_BAND_M - out_by) / w.min(d);
                let p = block.point(along * further);
                let inside = ((p[0] / size).floor() as i32, (p[1] / size).floor() as i32);
                // Rank and bare stretches alternate.
                if inside != cell || noise(p, 3.0, 206) < -0.4 || !site.at_wall(p) {
                    continue;
                }
                let (stand, normal) = site.stand(p);
                let tile = dice.pick([Tile::Nettle, Tile::Nettle, Tile::Tuft, Tile::Bunch]);
                let plant = Plant {
                    root: stand - origin,
                    normal,
                    end: tier.end_m(reach_share, dice.roll()),
                    tone: dice.roll(),
                    kind: Kind::Weed,
                };
                let height = dice.between(0.25, 0.75);
                let yaw = dice.between(0.0, TAU);
                out.cross(&plant, tile, height, yaw, dice.lean(0.15));
            }
        }
    }
}

/// Where the mesh of a cell is put.
pub fn origin(site: &Site, tier: Tier, cell: (i32, i32)) -> Vec3 {
    let size = tier.cell_m();
    let mid = [(cell.0 as f32 + 0.5) * size, (cell.1 as f32 + 0.5) * size];
    space::flat(site.valley, mid) + Vec3::Y * site.surface(mid).0
}

/// The plants of one cell, or `None` if nothing grows there. `reach_share` is
/// how much of the tier's full reach they last.
pub fn build(site: &Site, tier: Tier, cell: (i32, i32), reach_share: f32) -> Option<(Mesh, Aabb)> {
    let (size, step) = (tier.cell_m(), tier.step_m());
    let origin = origin(site, tier, cell);
    let mut out = Plants {
        low: Vec3::MAX,
        high: Vec3::MIN,
        ..default()
    };
    let spots = |c: i32| {
        let low = (c as f32 * size / step).ceil() as i32;
        let high = ((c + 1) as f32 * size / step).ceil() as i32;
        low..high
    };
    for j in spots(cell.1) {
        for i in spots(cell.0) {
            let mut dice = Dice {
                i,
                j,
                salt: 100 + 40 * tier as u32,
            };
            let p = [
                (i as f32 + dice.roll()) * step,
                (j as f32 + dice.roll()) * step,
            ];
            let Some(growth) = site.growth(p).map(|g| site.cultivated(g, p)) else {
                continue;
            };
            let (stand, normal) = site.stand(p);
            let plant = Plant {
                root: stand - origin,
                normal,
                end: tier.end_m(reach_share, dice.roll()),
                tone: dice.roll(),
                kind: Kind::Grass,
            };
            match tier {
                Tier::Near => near(&mut out, plant, growth, p, &mut dice),
                Tier::Middle => middle(&mut out, plant, growth, p, &mut dice),
                Tier::Far => far(&mut out, plant, growth, p, &mut dice),
            }
        }
    }
    if tier != Tier::Far {
        walls(&mut out, site, (tier, reach_share), origin, cell);
    }
    out.mesh()
}

/// Reeds stand within this of the village along the river, metres, are seen as
/// far as this (the shader has room for no more) and stand so far apart.
const REEDS_M: f32 = 1_500.0;
const REEDS_SEEN_M: f32 = 980.0;
const REEDS_STEP_M: f32 = 1.6;

/// The belts of reeds on both banks in one mesh, for eyes too far off for the
/// patches: a river between bare shores would be a ruled line. `banks` are the
/// middle of the river and half the width of its water, from end to end.
pub fn reeds(site: &Site, banks: &[([f32; 2], f32)], clear: Vec2) -> Option<(Mesh, Aabb)> {
    let mut out = Plants {
        low: Vec3::MAX,
        high: Vec3::MIN,
        ..default()
    };
    let square = Vec2::from(site.valley.square);
    let (mut run, mut next) = (0.0, 0.0);
    for pair in banks.windows(2) {
        let (a, b) = (Vec2::from(pair[0].0), Vec2::from(pair[1].0));
        let length = a.distance(b).max(0.01);
        let side = (b - a).perp() / length;
        while next < run + length {
            let share = (next - run) / length;
            let at = a.lerp(b, share);
            let half = pair[0].1.lerp(pair[1].1, share);
            let i = (next / REEDS_STEP_M) as i32;
            next += REEDS_STEP_M;
            if at.distance(square) > REEDS_M || at.distance(clear) < 16.0 {
                continue;
            }
            for j in [-2, -1, 1, 2] {
                let mut dice = Dice { i, j, salt: 400 };
                let row = if j % 2 == 0 { 3.4 } else { 1.2 };
                let away = half + row + dice.between(0.0, 2.6);
                let p = (at + side * j.signum() as f32 * away).to_array();
                // Tall stands, thin stretches and landing places.
                let thick = 0.35 + 0.9 * noise(p, 34.0, 207) + 0.5 * noise(p, 9.0, 208);
                if dice.roll() > thick || site.too_bare_for_reeds(p) {
                    continue;
                }
                let (stand, normal) = site.stand(p);
                let plant = Plant {
                    root: stand,
                    normal,
                    end: REEDS_SEEN_M * dice.between(0.8, 1.0),
                    tone: dice.roll(),
                    kind: Kind::Reed,
                };
                let height = dice.between(0.8, 1.5) + 0.7 * thick.min(1.0);
                let tile = dice.pick([Tile::Reedy, Tile::Reedy, Tile::Tall]);
                let turn = (b - a).to_angle() + dice.between(-0.5, 0.5);
                out.card(&plant, tile, height, -turn, dice.lean(0.12));
            }
        }
        run += length;
    }
    out.mesh()
}

/// Triangles of a mesh from [`build`].
#[cfg(test)]
pub fn triangles(mesh: &Mesh) -> usize {
    mesh.indices().map_or(0, |i| i.len() / 3)
}
