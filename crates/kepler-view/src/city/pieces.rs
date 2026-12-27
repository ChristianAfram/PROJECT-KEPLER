//! What is built, as the graphics card gets it: one row of numbers for each house,
//! and meshes that hold nothing but the corners of many houses at once.
//!
//! A row says where a house stands, how big it is and what it is made of;
//! `city.wesl` builds it from that. So a hundred thousand houses are a few
//! megabytes and a few draw calls, and a house has the same row whether it is seen
//! from the street or as a roof among roofs.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// Numbers in a row; as in `city.wesl`.
pub const ROW: usize = 8;
/// Steps to a metre in which a place is kept, on the ground and up; as in
/// `city.wesl`. 21 bits reach 26 km each way from the square, 22 bits 8 km up.
const STEPS: f32 = 40.0;
const STEPS_UP: f32 = 256.0;

/// What a wall is made of, in the order of `city.wesl`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Skin {
    Timber,
    Clay,
    Stone,
    Brick,
    Render,
    Concrete,
    Glass,
    Rubble,
    Planks,
    Mud,
    Iron,
}

/// What lies on a roof, in the order of `city.wesl`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Cover {
    Thatch,
    Shingles,
    Tiles,
    Slate,
    Mud,
    Tar,
    Iron,
    Turf,
    /// None any more: what fell in, and what grows on it.
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Shape {
    Flat,
    /// The ridge runs along the front, or away from it.
    Along,
    Gable,
    Hipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    House,
    /// Without doors, windows or chimneys: walls, piers, sheds.
    Plain,
    /// A tree; `half` is its crown and `wall` where that begins.
    Tree,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Use {
    Home,
    Empty,
    Ruin,
}

/// Something that stands: a house, a piece of a wall, a tree, or in the distance a
/// row of houses in one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// The middle of its foot, in render space.
    pub at: Vec3,
    /// Where its front looks, radians, 0 is east and a quarter turn north.
    pub facing: f32,
    /// Half the breadth of the front, and half the depth, metres.
    pub half: Vec2,
    pub wall: f32,
    pub rise: f32,
    pub kind: Kind,
    pub skin: Skin,
    pub cover: Cover,
    pub shape: Shape,
    pub used: Use,
    /// Place of its era in `Era::ALL`.
    pub era: u32,
    pub floors: u32,
    pub seed: u32,
    /// A cottage of the village stands in its place when seen from close by.
    pub is_cottage: bool,
    /// Linear colours of roof and wall.
    pub roof: Vec3,
    pub paint: Vec3,
    /// Who lives in it, and how many houses it stands for.
    pub people: u32,
    pub houses: u32,
    /// Wear, 0 to 1.
    pub age: f32,
}

impl Default for Piece {
    fn default() -> Self {
        Self {
            at: Vec3::ZERO,
            facing: 0.0,
            half: Vec2::ONE,
            wall: 3.0,
            rise: 0.0,
            kind: Kind::Plain,
            skin: Skin::Stone,
            cover: Cover::Open,
            shape: Shape::Flat,
            used: Use::Empty,
            era: 0,
            floors: 1,
            seed: 0,
            is_cottage: false,
            roof: Vec3::splat(0.2),
            paint: Vec3::splat(0.3),
            people: 0,
            houses: 0,
            age: 0.3,
        }
    }
}

/// People who are in and awake to one lamp; as in `city.wesl`.
const TO_A_LAMP: f32 = 2.0;

/// Lamps behind the windows of these houses when this share of all is awake.
pub fn burning(pieces: &[Piece], awake: f32) -> f32 {
    let homes = pieces.iter().filter(|piece| piece.used == Use::Home);
    homes
        .map(|piece| piece.people as f32 * awake / TO_A_LAMP)
        .sum()
}

/// Two numbers of 0 to `most` in one.
fn pair(a: f32, b: f32, most: f32) -> u32 {
    let part = |v: f32| ((v / most).clamp(0.0, 1.0) * 65_535.0).round() as u32;
    part(a) | part(b) << 16
}

/// A colour in 16 bits, finer in the dark.
fn colour(c: Vec3) -> u32 {
    let part = |v: f32, steps: f32| (v.clamp(0.0, 1.0).sqrt() * steps).round() as u32;
    part(c.x, 31.0) | part(c.y, 63.0) << 5 | part(c.z, 31.0) << 11
}

/// Where a piece stands, in two numbers.
fn place(at: Vec3) -> [u32; 2] {
    let part =
        |v: f32, steps: f32, half: f32| ((v * steps).round() + half).clamp(0.0, 2.0 * half - 1.0);
    let [x, z] = [at.x, at.z].map(|v| part(v, STEPS, 1_048_576.0) as u32);
    let y = part(at.y, STEPS_UP, 2_097_152.0) as u32;
    [x | (y & 2047) << 21, z | (y >> 11) << 21]
}

/// The longest half a side and the highest wall a row can hold, metres.
const MOST_M: f32 = 256.0;

impl Piece {
    pub fn row(&self) -> [u32; ROW] {
        let look = self.skin as u32
            | (self.cover as u32) << 4
            | (self.shape as u32) << 8
            | (self.used as u32) << 10
            | self.era.min(7) << 12
            | self.floors.min(31) << 15
            | (self.kind as u32) << 20
            | (self.seed & 255) << 22
            | u32::from(self.is_cottage) << 30;
        let age = (self.age.clamp(0.0, 1.0) * 255.0) as u32;
        let [first, second] = place(self.at);
        [
            first,
            second,
            self.facing.rem_euclid(TAU).to_bits(),
            pair(self.half.x, self.half.y, MOST_M),
            pair(self.wall, self.rise, MOST_M),
            look,
            colour(self.roof) | colour(self.paint) << 16,
            self.people.min(0xffff) | self.houses.min(255) << 16 | age << 24,
        ]
    }

    /// Room under its roof, cubic metres.
    pub fn volume(&self) -> f32 {
        4.0 * self.half.x * self.half.y * (self.wall + 0.5 * self.rise)
    }

    pub fn reach(&self) -> f32 {
        self.half.length() + 1.0
    }

    pub fn top(&self) -> f32 {
        self.at.y + self.wall + self.rise + 3.0
    }
}

/// How much of a piece a mesh has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Detail {
    /// Eaves, chimneys, parapets.
    Fine,
    /// Walls and roof.
    Plain,
    Tree,
    /// A tree from afar.
    Bush,
}

/// Parts of a piece, as in `city.wesl`.
const WALL: f32 = 0.0;
const SLOPE: f32 = 1.0;
const END: f32 = 2.0;
const EAVE: f32 = 3.0;
const CHIMNEY: f32 = 4.0;
const PARAPET: f32 = 5.0;
const HUT: f32 = 6.0;
const CROWN: f32 = 7.0;
const STEM: f32 = 8.0;
/// Heights of the corners where an upper floor juts out, as in `city.wesl`.
const UNDER: f32 = 0.25;
const OVER: f32 = 0.35;

/// Corner of a piece: where it is as shares of the piece, its normal, its part, and
/// which chimney or whether the house has eaves.
type Corner = ([f32; 3], [f32; 3], [f32; 2]);

#[derive(Default)]
struct Template {
    corners: Vec<Corner>,
    indices: Vec<u32>,
}

impl Template {
    fn face<const N: usize>(&mut self, at: [[f32; 3]; N], normal: [f32; 3], part: [f32; 2]) {
        let first = self.corners.len() as u32;
        self.corners.extend(at.map(|p| (p, normal, part)));
        for i in 2..N as u32 {
            self.indices.extend([first, first + i - 1, first + i]);
        }
    }

    /// Four walls from height 0 to 1, seen from outside.
    fn walls(&mut self, part: [f32; 2]) {
        for (nx, nz) in [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)] {
            // Along the wall, to the right for whoever looks at it.
            let (rx, rz) = (nz, -nx);
            let corner = |s: f32, y: f32| [nx + rx * s, y, nz + rz * s];
            self.face(
                [
                    corner(-1.0, 0.0),
                    corner(1.0, 0.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ],
                [nx, 0.0, nz],
                part,
            );
        }
    }

    /// Four walls in two lifts, the lower of which may stand back under the upper:
    /// the lower goes from 0 to [`UNDER`], the upper from [`OVER`] to 1.
    fn storeys(&mut self) {
        for (from, to) in [(0.0, UNDER), (OVER, 1.0)] {
            let first = self.corners.len();
            self.walls([WALL, 1.0]);
            for (at, ..) in &mut self.corners[first..] {
                at[1] = if at[1] < 0.5 { from } else { to };
            }
        }
        // What is seen of the upper floor from below.
        let first = self.corners.len();
        self.walls([EAVE, 2.0]);
        for (at, normal, _) in &mut self.corners[first..] {
            at[1] = if at[1] < 0.5 { UNDER } else { OVER };
            *normal = [0.0, -1.0, 0.0];
        }
    }

    fn lid(&mut self, y: f32, part: [f32; 2]) {
        let at = [
            [-1.0, y, 1.0],
            [1.0, y, 1.0],
            [1.0, y, -1.0],
            [-1.0, y, -1.0],
        ];
        self.face(at, [0.0, 1.0, 0.0], part);
    }

    /// Two slopes and two ends. Height 1 is the eave and 2 the ridge.
    fn roof(&mut self, fine: f32) {
        for z in [1.0, -1.0] {
            self.face(
                [[-z, 1.0, z], [z, 1.0, z], [z, 2.0, 0.0], [-z, 2.0, 0.0]],
                [0.0, 1.0, z],
                [SLOPE, fine],
            );
        }
        for x in [1.0, -1.0] {
            let gable = [[x, 1.0, x], [x, 1.0, -x], [x, 2.0, 0.0]];
            self.face(gable, [x, 0.0, 0.0], [END, fine]);
        }
    }

    fn eaves(&mut self) {
        // The underside, and the edge all round: 1 and 2 as in a roof, 3 and 4 the
        // same a hand lower.
        for z in [1.0, -1.0] {
            let low = [[z, 3.0, z], [-z, 3.0, z], [-z, 4.0, 0.0], [z, 4.0, 0.0]];
            self.face(low, [0.0, -1.0, 0.0], [EAVE, 0.0]);
            let edge = [[-z, 3.0, z], [z, 3.0, z], [z, 1.0, z], [-z, 1.0, z]];
            self.face(edge, [0.0, 0.0, z], [EAVE, 1.0]);
            for x in [1.0, -1.0] {
                let mut verge = [[x, 3.0, z], [x, 4.0, 0.0], [x, 2.0, 0.0], [x, 1.0, z]];
                if x * z < 0.0 {
                    verge.reverse();
                }
                self.face(verge, [x, 0.0, 0.0], [EAVE, 1.0]);
            }
        }
    }

    /// A crown of rings: `sides` round, `rings` high.
    fn crown(&mut self, sides: u32, rings: u32) {
        let first = self.corners.len() as u32;
        for ring in 0..=rings {
            let up = -1.0 + 2.0 * ring as f32 / rings as f32;
            let wide = (1.0 - up * up).max(0.0).sqrt();
            for side in 0..sides {
                let angle = (side as f32 + 0.5 * (ring % 2) as f32) / sides as f32 * TAU;
                let at = [wide * angle.cos(), up, wide * angle.sin()];
                self.corners.push((at, at, [CROWN, 0.0]));
            }
        }
        for ring in 0..rings {
            for side in 0..sides {
                let next = (side + 1) % sides;
                let [a, b] = [side, next].map(|s| first + ring * sides + s);
                let (c, d) = (a + sides, b + sides);
                if ring > 0 {
                    self.indices.extend([a, c, b]);
                }
                if ring + 1 < rings {
                    self.indices.extend([b, c, d]);
                }
            }
        }
    }

    fn of(detail: Detail) -> Self {
        let mut out = Self::default();
        match detail {
            Detail::Plain => {
                out.walls([WALL, 0.0]);
                out.roof(0.0);
            }
            Detail::Fine => {
                out.storeys();
                out.roof(1.0);
                out.eaves();
                for which in [0.0, 1.0] {
                    out.walls([CHIMNEY, which]);
                    out.lid(1.0, [CHIMNEY, which]);
                }
                // From the inside, so turned about.
                let first = out.indices.len();
                out.walls([PARAPET, 0.0]);
                for triangle in out.indices[first..].as_chunks_mut::<3>().0 {
                    triangle.swap(1, 2);
                }
                out.walls([HUT, 0.0]);
                out.lid(1.0, [HUT, 0.0]);
            }
            Detail::Tree => {
                out.crown(9, 6);
                out.walls([STEM, 0.0]);
            }
            Detail::Bush => out.crown(5, 3),
        }
        out
    }
}

/// How many pieces one mesh can hold. Others are filled up with [`NOTHING`].
pub const SIZES: [usize; 5] = [256, 96, 48, 20, 8];

/// The row of a piece that has no size.
pub const NOTHING: [u32; ROW] = [0, 0, 0, 0, 0, (Kind::Plain as u32) << 20, 0, 0];

impl Detail {
    pub const ALL: [Self; 4] = [Self::Fine, Self::Plain, Self::Tree, Self::Bush];

    pub fn triangles(self) -> usize {
        Template::of(self).indices.len() / 3
    }

    /// The corners of so many pieces. Which is whose is in the second uv.
    pub fn mesh(self, many: usize) -> Mesh {
        let one = Template::of(self);
        let each = |n: usize| one.corners.iter().map(move |c| (n, *c));
        let all: Vec<_> = (0..many).flat_map(each).collect();
        let indices = (0..many as u32)
            .flat_map(|n| one.indices.iter().map(move |i| (n, *i)))
            .map(|(n, i)| n * one.corners.len() as u32 + i)
            .collect();
        let at: Vec<[f32; 3]> = all.iter().map(|(_, c)| c.0).collect();
        let normal: Vec<[f32; 3]> = all.iter().map(|(_, c)| c.1).collect();
        let part: Vec<[f32; 2]> = all.iter().map(|(_, c)| c.2).collect();
        let whose: Vec<[f32; 2]> = all.iter().map(|(n, _)| [*n as f32, 0.0]).collect();
        // Only to carry the piece's look on to the fragments.
        let blank = vec![[1.0f32; 4]; all.len()];
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normal)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, part)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, whose)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, blank)
        .with_inserted_indices(Indices::U32(indices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_house_far_off_is_a_box_with_a_roof() {
        assert_eq!(Detail::Plain.triangles(), 14);
        assert!(Detail::Fine.triangles() < 90);
        assert!(Detail::Bush.triangles() <= 20);
    }

    #[test]
    fn every_side_of_a_box_looks_outwards() {
        let box_of = Template::of(Detail::Plain);
        for t in box_of.indices.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(box_of.corners[i as usize].0));
            let turned = (b - a).cross(c - a);
            let normal = Vec3::from(box_of.corners[t[0] as usize].1);
            assert!(turned.dot(normal) > 0.0, "{a} {b} {c}");
        }
    }

    #[test]
    fn a_row_keeps_what_it_is_given() {
        let piece = Piece {
            at: Vec3::new(-8_123.4, -37.21, 11_987.6),
            half: Vec2::new(4.0, 6.5),
            wall: 9.0,
            people: 612,
            houses: 7,
            seed: 300,
            is_cottage: true,
            ..default()
        };
        let row = piece.row();
        let back = |v: u32| v as f32 / 65_535.0 * MOST_M;
        assert!((back(row[3] & 0xffff) - 4.0).abs() < 0.01);
        assert!((back(row[3] >> 16) - 6.5).abs() < 0.01);
        assert_eq!(row[7] & 0xffff, 612);
        assert_eq!((row[7] >> 16) & 255, 7);
        assert_eq!((row[5] >> 22) & 255, 300 & 255);
        assert_eq!(row[5] >> 30, 1);
        let flat = |v: u32| ((v & 0x1f_ffff) as f32 - 1_048_576.0) / STEPS;
        let up = (row[0] >> 21 | (row[1] >> 21) << 11) as f32 - 2_097_152.0;
        let stands = Vec3::new(flat(row[0]), up / STEPS_UP, flat(row[1]));
        assert!(stands.distance(piece.at) < 0.02, "{stands}");
    }
}
