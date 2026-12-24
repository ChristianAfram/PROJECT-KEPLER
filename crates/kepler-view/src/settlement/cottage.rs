//! Cottages in three building traditions: an oak frame with plaster between
//! the timbers, rubble stone, and clay plaster over a stone base, under thatch,
//! shingles or tiles. [`Shape`] picks tradition, size and colours; a house that
//! has been left loses its paint, its plaster and parts of its roof.

use bevy::prelude::*;

use super::mesh::{Shell, Surf, hash};
use super::plan::{Cover, Shape};
use super::roof::Roof;
use super::wall::{self, Age, Hole, Trim, Wall};
use crate::scans::Scan;

/// How far foundations reach into the ground.
pub const SINK_M: f32 = 1.8;
const DOOR_M: f32 = 1.9;

pub const RUBBLE: Surf = Surf::new(Scan::OldStone, 2.2, [1.05, 1.02, 0.98]);
pub const DRESSED: Surf = Surf::new(Scan::OldStone, 1.4, [1.25, 1.2, 1.12]);
pub const OAK: Surf = Surf::new(Scan::Planks, 2.0, [1.15, 1.05, 0.95]);
pub const SILVERED: Surf = Surf::new(Scan::Planks, 2.0, [2.5, 2.4, 2.25]);
pub const ATTIC: Surf = Surf::new(Scan::Planks, 2.0, [0.18, 0.16, 0.14]);
const POT: Surf = Surf::new(Scan::Tiles, 1.2, [0.7, 0.8, 0.9]);

/// Limewash and earth colours over clay plaster.
const PLASTERS: [[f32; 3]; 4] = [
    [3.0, 4.4, 7.6],
    [2.8, 3.6, 4.6],
    [2.6, 3.0, 4.6],
    [3.2, 4.8, 9.0],
];
/// Weathered paint for doors and shutters.
const PAINTS: [[f32; 3]; 4] = [
    [1.1, 1.9, 1.35],
    [1.2, 1.9, 2.7],
    [2.4, 1.0, 0.7],
    [2.0, 1.75, 1.4],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tradition {
    Frame,
    Stone,
    Cob,
}

pub fn tradition(shape: Shape) -> Tradition {
    [Tradition::Frame, Tradition::Stone, Tradition::Cob][shape.variant % 3]
}

pub fn thatch_surf(seed: usize) -> Surf {
    let tints = [[3.0, 2.25, 1.3], [2.3, 1.85, 1.25], [3.5, 2.55, 1.35]];
    Surf::new(Scan::Thatch, 1.5, tints[seed % 3])
}

fn roof_surf(cover: Cover, seed: usize, ruin: bool) -> Surf {
    let surf = match cover {
        Cover::Thatch => thatch_surf(seed),
        Cover::Shingle => {
            let tints = [[0.55, 0.5, 0.47], [0.72, 0.66, 0.6], [0.48, 0.41, 0.34]];
            Surf::new(Scan::Shingles, 2.1, tints[seed % 3])
        }
        Cover::Tile => {
            let tints = [[0.62, 0.85, 1.1], [0.5, 0.8, 1.2], [0.72, 1.0, 1.3]];
            Surf::new(Scan::Tiles, 1.7, tints[seed % 3])
        }
    };
    if ruin { surf.shade(0.62) } else { surf }
}

struct Style {
    tradition: Tradition,
    /// The wall above the base.
    wall: Surf,
    /// Height of the stone base.
    base: f32,
    paint: Surf,
    shutters: bool,
    ruin: bool,
    cover: Cover,
    roof: Surf,
    seed: usize,
}

impl Style {
    fn of(shape: Shape) -> Self {
        let tradition = tradition(shape);
        let (seed, ruin) = (shape.variant, !shape.lived());
        let cover = shape.cover();
        let plaster = PLASTERS[(seed / 3 + seed) % 4];
        let (mut wall, base) = match tradition {
            Tradition::Frame => (Surf::new(Scan::Clay, 2.0, plaster), 0.45),
            Tradition::Stone => {
                let tone = [[1.1, 1.05, 0.98], [0.95, 0.93, 0.92], [1.3, 1.17, 0.98]];
                (Surf::new(Scan::OldStone, 2.4, tone[seed / 3 % 3]), 0.45)
            }
            Tradition::Cob => (Surf::new(Scan::Clay, 1.7, plaster), 0.8),
        };
        if ruin && tradition != Tradition::Stone {
            wall = Surf::new(Scan::BrokenPlaster, 2.6, [0.85, 0.88, 0.9]);
        } else if ruin {
            wall = wall.shade(0.72);
        }
        let paint = Surf::new(Scan::Planks, 1.3, PAINTS[(seed * 7 + 1) % 4]);
        Self {
            tradition,
            wall,
            base,
            paint: if ruin { paint.shade(0.5) } else { paint },
            shutters: seed % 4 != 3,
            ruin,
            cover,
            roof: roof_surf(cover, seed / 2, ruin),
            seed,
        }
    }

    fn timber(&self) -> Surf {
        let oak = if self.seed.is_multiple_of(2) {
            OAK
        } else {
            OAK.shade(1.5)
        };
        if self.ruin { oak.shade(1.3) } else { oak }
    }

    fn age(&self, wall: usize) -> Age {
        let rough = match self.tradition {
            Tradition::Frame => 0.015,
            Tradition::Stone => 0.035,
            Tradition::Cob => 0.045,
        };
        Age {
            bumps: rough,
            seed: (self.seed * 13 + wall * 5) as f32,
        }
    }

    fn trim(&self) -> Trim {
        let deep = self.tradition != Tradition::Frame;
        Trim {
            depth: if deep { 0.22 } else { 0.11 },
            frame: self.timber(),
            sill: if deep { DRESSED } else { self.timber() },
            shutter: self.shutters.then_some(self.paint),
            ruin: self.ruin,
        }
    }
}

/// The holes of one wall; `door` is the first if there is one.
#[derive(Default)]
struct Openings {
    door: Option<Hole>,
    windows: Vec<Hole>,
}

impl Openings {
    fn all(&self) -> Vec<Hole> {
        self.door.iter().chain(&self.windows).copied().collect()
    }
}

/// One rectangular building under a gable roof.
struct Block {
    w: f32,
    d: f32,
    high: f32,
    rise: f32,
    openings: [Openings; 4],
    /// Which gables show: +x, -x.
    gables: [bool; 2],
    sag: f32,
}

/// Where the timbers of a framed wall stand.
fn posts(length: f32, holes: &[Hole]) -> Vec<f32> {
    let mut at = vec![0.09, length - 0.09];
    at.extend(holes.iter().flat_map(|h| [h.u0 - 0.16, h.u1 + 0.16]));
    at.sort_by(f32::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 0.3);
    let mut filled = Vec::new();
    for pair in at.windows(2) {
        filled.push(pair[0]);
        let (gap, mid) = (pair[1] - pair[0], (pair[0] + pair[1]) * 0.5);
        if holes.iter().all(|h| mid < h.u0 || mid > h.u1) {
            let n = (gap / 1.25).floor() as usize;
            filled.extend((1..=n).map(|i| pair[0] + gap * i as f32 / (n + 1) as f32));
        }
    }
    filled.extend(at.last());
    filled
}

/// Sill beam, wall plate, posts, a rail and braces on one wall.
fn frame(shell: &mut Shell, w: &Wall, style: &Style, high: f32, holes: &[Hole]) {
    let oak = style.timber();
    let (low, top) = (style.base + 0.08, high - 0.08);
    let posts = posts(w.length, holes);
    let door = holes.iter().find(|h| h.v0 < 0.1);
    let sill_ends = door.map_or(vec![(0.0, w.length)], |h| {
        vec![(0.0, h.u0 - 0.1), (h.u1 + 0.1, w.length)]
    });
    for (a, b) in sill_ends {
        w.timber(shell, [a, low], [b, low], 0.17, oak);
    }
    w.timber(shell, [0.0, top], [w.length, top], 0.17, oak);
    for (i, &u) in posts.iter().enumerate() {
        if holes.iter().any(|h| u > h.u0 && u < h.u1) {
            continue;
        }
        // Old timber was never quite straight or upright.
        let lean = 0.07 * (hash((style.seed * 31 + i) as i32, 2) - 0.5);
        let wide = if i == 0 || i == posts.len() - 1 {
            0.19
        } else {
            0.13
        };
        w.timber(shell, [u - lean, low], [u + lean, top], wide, oak);
    }
    let rail = 1.15;
    for (i, bay) in posts.windows(2).enumerate() {
        let mid = (bay[0] + bay[1]) * 0.5;
        if holes.iter().any(|h| mid > h.u0 - 0.1 && mid < h.u1 + 0.1) {
            continue;
        }
        let corner = i == 0 || i == posts.len() - 2;
        if corner && bay[1] - bay[0] > 0.45 {
            let (from, to) = if i == 0 {
                ([bay[1], low], [bay[0], top])
            } else {
                ([bay[0], low], [bay[1], top])
            };
            w.timber(shell, from, to, 0.12, oak);
        } else {
            let tip = 0.05 * (hash((style.seed + i * 17) as i32, 4) - 0.5);
            w.timber(shell, [bay[0], rail - tip], [bay[1], rail + tip], 0.12, oak);
        }
    }
}

/// The triangle of wall under the roof on one side.
fn gable(shell: &mut Shell, w: &Wall, b: &Block, style: &Style, side: usize) {
    let half = b.d * 0.5;
    let top = |u: f32| b.high + b.rise * (1.0 - (u - half).abs() / half);
    // Some stone and clay houses have boarded gables.
    let boards = style.tradition != Tradition::Frame && style.seed % 4 == 3;
    let surf = if boards {
        SILVERED.shade(if style.ruin { 0.6 } else { 0.8 })
    } else {
        style.wall
    };
    let n = 2 * (half / 0.55).ceil() as usize;
    for i in 0..n {
        let (a, c) = (b.d * i as f32 / n as f32, b.d * (i + 1) as f32 / n as f32);
        let shade = 0.92 + 0.14 * hash((i + side * 50 + style.seed) as i32, 6);
        shell.face(
            [
                w.at(a, b.high, 0.0),
                w.at(c, b.high, 0.0),
                w.at(c, top(c), 0.0),
                w.at(a, top(a), 0.0),
            ],
            surf.shade(shade),
        );
    }
    if style.tradition == Tradition::Frame {
        let oak = style.timber();
        let apex = b.high + b.rise;
        w.timber(shell, [0.0, b.high], [b.d, b.high], 0.19, oak);
        let collar = b.high + b.rise * 0.52;
        let reach = half * 0.48;
        w.timber(
            shell,
            [half - reach, collar],
            [half + reach, collar],
            0.13,
            oak,
        );
        w.timber(shell, [half, b.high], [half, apex - 0.15], 0.14, oak);
        for s in [-1.0, 1.0] {
            let u = half + s * half * 0.45;
            w.timber(shell, [u, b.high], [u, top(u) - 0.08], 0.12, oak);
            w.timber(
                shell,
                [half + s * (half - 0.1), b.high],
                [half, apex - 0.1],
                0.14,
                oak,
            );
        }
    }
}

/// Walls, openings, gables and roof of one block, round its own centre.
fn build_block(body: &mut Shell, glass: &mut Shell, b: &Block, style: &Style, pane: &mut usize) {
    let walls = Wall::around(b.w, b.d);
    // The dark floor of the loft, so that no one sees through a hole.
    let (x, z) = (b.w * 0.5 - 0.02, b.d * 0.5 - 0.02);
    body.face(
        [
            Vec3::new(-x, b.high - 0.03, z),
            Vec3::new(x, b.high - 0.03, z),
            Vec3::new(x, b.high - 0.03, -z),
            Vec3::new(-x, b.high - 0.03, -z),
        ],
        ATTIC,
    );
    for (i, (w, open)) in walls.iter().zip(&b.openings).enumerate() {
        let holes = open.all();
        let stone = RUBBLE.shade(if style.ruin { 0.7 } else { 0.92 });
        // A plinth proud of the wall, and the wall above it.
        wall::surface(
            body,
            w,
            [-0.05, style.base],
            &holes,
            stone,
            0.07,
            style.age(i),
        );
        for h in [false, true] {
            let ledge = |u0: f32, u1: f32, body: &mut Shell| {
                body.face(
                    [
                        w.at(u0, style.base, -0.085),
                        w.at(u1, style.base, -0.085),
                        w.at(u1, style.base + 0.01, 0.0),
                        w.at(u0, style.base + 0.01, 0.0),
                    ],
                    stone.shade(1.1),
                );
            };
            match (&open.door, h) {
                (Some(door), false) => ledge(-0.07, door.u0, body),
                (Some(door), true) => ledge(door.u1, w.length + 0.07, body),
                (None, false) => ledge(-0.07, w.length + 0.07, body),
                (None, true) => {}
            }
        }
        wall::surface(
            body,
            w,
            [style.base, b.high],
            &holes,
            style.wall,
            0.0,
            style.age(i),
        );
        for hole in &open.windows {
            let reveal = if style.tradition == Tradition::Frame {
                style.timber()
            } else {
                style.wall
            };
            *pane += 3;
            wall::window(body, glass, w, hole, reveal, style.trim(), *pane);
        }
        if let Some(h) = &open.door {
            let reveal = if style.tradition == Tradition::Frame {
                style.timber()
            } else {
                DRESSED
            };
            wall::door(body, w, h, style.paint, reveal, stone, style.ruin);
        }
        if style.tradition == Tradition::Frame {
            frame(body, w, style, b.high, &holes);
        }
    }
    // Ground under the plinth.
    body.block(
        Vec3::new(-b.w * 0.5 - 0.06, -SINK_M, -b.d * 0.5 - 0.06),
        Vec3::new(b.w * 0.5 + 0.06, -0.04, b.d * 0.5 + 0.06),
        RUBBLE.shade(0.6),
    );
    for (side, (wall_at, shows)) in [1, 3].into_iter().zip(b.gables).enumerate() {
        if shows {
            gable(body, &walls[wall_at], b, style, side);
        }
    }
    roof_of(b, style).build(body);
}

fn roof_of(b: &Block, style: &Style) -> Roof {
    Roof {
        half_x: b.w * 0.5,
        half_z: b.d * 0.5,
        wall: b.high,
        rise: b.rise,
        cover: style.cover,
        surf: style.roof,
        sag: if style.ruin { b.sag * 3.0 } else { b.sag },
        ruin: style.ruin,
        seed: style.seed as f32 * 7.3,
    }
}

fn main_block(shape: Shape) -> Block {
    let [w, d, high, rise] = shape.measures();
    let v = shape.variant;
    let size = shape.size.unwrap_or(0);
    let door_x = [0.0, -0.5, 0.55, 0.3][v % 4];
    let mid = w * 0.5;
    let window = |u: f32, wide: f32| {
        let tall = 0.72 + 0.08 * (v % 3) as f32;
        let sill = (high - 0.32 - tall).min(1.05);
        Hole::new(u, wide, sill, tall)
    };
    let wide = [0.82, 0.95, 0.72][v % 3];
    let mut front = Openings {
        door: Some(Hole::new(mid + door_x, 0.95, 0.0, DOOR_M)),
        windows: vec![window(mid - w * 0.31, wide), window(mid + w * 0.31, wide)],
    };
    if w > 9.2 {
        front.windows.push(window(mid - w * 0.13, 0.55));
    }
    let mut back = Openings {
        door: None,
        windows: vec![window(mid - w * 0.24, 0.7)],
    };
    // The lean-to of a very large household covers the other half.
    if size < 2 {
        back.windows.push(window(mid + w * 0.24, 0.7));
    }
    let right = Openings {
        door: None,
        windows: if size == 0 {
            vec![window(d * 0.5, 0.7)]
        } else {
            Vec::new()
        },
    };
    let left = Openings {
        door: None,
        windows: if shape.outer_chimney() {
            Vec::new()
        } else {
            vec![window(d * 0.3, 0.6)]
        },
    };
    Block {
        w,
        d,
        high,
        rise,
        openings: [front, right, back, left],
        gables: [true, true],
        sag: 0.06 + 0.1 * hash(v as i32, 9),
    }
}

/// The wing of a large family, along +x.
fn wing_block(shape: Shape) -> (Block, Vec3) {
    let [w, d, high, _] = shape.measures();
    let (long, deep) = (3.6, d - 1.2);
    let high = high - 0.3;
    let rise = deep * 0.5 * shape.cover().pitch_degrees().to_radians().tan();
    let window = |u| Hole::new(u, 0.72, 0.9, 0.75);
    let openings = [
        Openings {
            door: None,
            windows: vec![window(long * 0.5)],
        },
        Openings {
            door: None,
            windows: vec![window(deep * 0.5)],
        },
        Openings::default(),
        Openings::default(),
    ];
    let block = Block {
        w: long,
        d: deep,
        high,
        rise,
        openings,
        gables: [true, false],
        sag: 0.04,
    };
    (block, Vec3::new(w * 0.5 + long * 0.5 - 0.02, 0.0, -0.25))
}

/// A boarded lean-to behind the house.
fn lean_to(body: &mut Shell, shape: Shape, style: &Style) {
    let [w, d, ..] = shape.measures();
    let (x0, x1) = (-w * 0.5 + 0.25, -w * 0.5 + 3.2);
    let (near, far) = (-d * 0.5, -d * 0.5 - 1.9);
    let boards = SILVERED.shade(if style.ruin { 0.5 } else { 0.7 });
    let n = 14;
    for i in 0..n {
        let x = x0 + (x1 - x0) * (i as f32 + 0.5) / n as f32;
        let shade = 0.8 + 0.4 * hash(i + style.seed as i32 * 3, 8);
        let high = 1.45 + 0.04 * hash(i, 13);
        body.block(
            Vec3::new(x - 0.095, -0.3, far),
            Vec3::new(x + 0.095, high, far + 0.05),
            boards.shade(shade),
        );
    }
    for x in [x0, x1] {
        body.block(
            Vec3::new(x - 0.04, -0.3, far),
            Vec3::new(x + 0.04, 1.5, near),
            boards,
        );
    }
    let surf = roof_surf(Cover::Shingle, style.seed, style.ruin);
    let courses = 6;
    for k in 0..courses {
        let at = |share: f32, x: f32, lift: f32| {
            let z = far - 0.25 + (near - far + 0.25) * share;
            Vec3::new(x, 1.45 + 0.65 * share + lift, z)
        };
        let (a, b) = (k as f32 / courses as f32, (k + 1) as f32 / courses as f32);
        body.leaf(
            [
                at(a, x0 - 0.2, 0.09),
                at(a, x1 + 0.2, 0.09),
                at(b, x1 + 0.2, 0.05),
                at(b, x0 - 0.2, 0.05),
            ],
            surf.shade(0.85 + 0.25 * hash(k, style.seed as i32)),
        );
    }
}

fn chimney(body: &mut Shell, shape: Shape, style: &Style) {
    let [w, _, high, rise] = shape.measures();
    let top = shape.chimney() - Vec3::Y * if style.ruin { 0.75 } else { 0.2 };
    let stone = if style.tradition == Tradition::Stone {
        style.wall
    } else {
        RUBBLE.shade(if style.ruin { 0.65 } else { 0.95 })
    };
    let foot = if shape.outer_chimney() {
        // A broad breast against the gable, stepping in under the eaves.
        let x = -w * 0.5;
        body.block(
            Vec3::new(x - 0.52, -SINK_M, -0.8),
            Vec3::new(x, high * 0.8, 0.8),
            stone,
        );
        body.block(
            Vec3::new(x - 0.47, high * 0.8, -0.58),
            Vec3::new(x, high * 0.8 + 0.3, 0.58),
            stone,
        );
        high * 0.8 + 0.3
    } else {
        high + rise * 0.4
    };
    // The stack in courses, each a little askew.
    let courses = ((top.y - foot) / 0.42).ceil() as usize;
    let each = (top.y - foot) / courses as f32;
    for k in 0..courses {
        let skew = 0.03 * (hash(k as i32, style.seed as i32) - 0.5);
        let centre = Vec3::new(top.x + skew, foot + each * (k as f32 + 0.5), skew);
        let size = Vec3::new(0.64 - skew, each + 0.01, 0.56 + skew);
        body.cuboid(centre, size, Quat::from_rotation_y(skew), stone);
    }
    if style.ruin {
        return;
    }
    body.block(
        Vec3::new(top.x - 0.42, top.y, -0.38),
        Vec3::new(top.x + 0.42, top.y + 0.1, 0.38),
        DRESSED,
    );
    for x in [-0.17, 0.17] {
        body.lathe(
            Vec3::new(top.x + x, top.y + 0.1, 0.0),
            &[(0.11, 0.0), (0.085, 0.22), (0.11, 0.24), (0.09, 0.3)],
            8,
            POT,
        );
    }
}

/// A small gabled hood over the door.
fn porch(body: &mut Shell, shape: Shape, style: &Style, door_x: f32) {
    let [_, d, high, _] = shape.measures();
    let z = d * 0.5;
    let y = (DOOR_M + 0.35).min(high - 0.15);
    let oak = style.timber();
    for side in [-0.72, 0.72] {
        let x = door_x + side;
        body.beam(
            Vec3::new(x, y - 0.55, z),
            Vec3::new(x, y - 0.02, z + 0.6),
            0.08,
            0.08,
            Vec3::X,
            oak,
        );
        for k in 0..3 {
            let at = |share: f32, x: f32| Vec3::new(x, y + 0.42 * (1.0 - share), z + 0.72 * share);
            let (a, b) = (k as f32 / 3.0, (k + 1) as f32 / 3.0);
            let inner = door_x;
            let outer = door_x + side * 1.2;
            let (l, r) = (inner.min(outer), inner.max(outer));
            body.leaf(
                [
                    at(b, l) + Vec3::Y * 0.05,
                    at(b, r) + Vec3::Y * 0.05,
                    at(a, r),
                    at(a, l),
                ],
                roof_surf(Cover::Shingle, style.seed, style.ruin).shade(0.9 + 0.1 * k as f32),
            );
        }
    }
}

/// Things that have come down on an abandoned house.
pub(super) fn wreckage(body: &mut Shell, shape: Shape) {
    let [w, d, high, _] = shape.measures();
    let grey = SILVERED.shade(0.55);
    let lean = Vec3::new(w * 0.28, 0.0, d * 0.5 + 0.55);
    body.beam(
        lean + Vec3::new(-0.7, -0.2, 0.5),
        lean + Vec3::new(0.6, high + 0.2, -0.45),
        0.16,
        0.14,
        Vec3::Z,
        grey,
    );
    for k in 0..6 {
        let r = |n| hash(shape.variant as i32 * 19 + k, n);
        let at = Vec3::new((r(1) - 0.5) * w, 0.05, d * 0.5 + 0.2 + r(2) * 0.8);
        let dir = Quat::from_rotation_y(r(3) * 6.3) * Vec3::X * (0.4 + r(4));
        body.beam(
            at - dir * 0.5,
            at + dir * 0.5 + Vec3::Y * 0.1,
            0.12,
            0.05,
            Vec3::Y,
            grey,
        );
    }
}

pub struct House {
    pub near: Shell,
    pub far: Shell,
    /// The window panes, apart, so that they can be lit.
    pub glass: Shell,
}

pub fn house(shape: Shape) -> House {
    let style = Style::of(shape);
    let (mut near, mut glass) = (Shell::default(), Shell::default());
    let mut lights = shape.variant;
    let main = main_block(shape);
    build_block(&mut near, &mut glass, &main, &style, &mut lights);
    chimney(&mut near, shape, &style);
    if shape.variant % 6 == 1 || shape.variant % 6 == 3 {
        let door_x = main.openings[0]
            .door
            .map_or(0.0, |h| (h.u0 + h.u1 - main.w) * 0.5);
        porch(&mut near, shape, &style, door_x);
    }
    let size = shape.size.unwrap_or(0);
    let wing = (size >= 1).then(|| wing_block(shape));
    if let Some((block, at)) = &wing {
        let (mut body, mut panes) = (Shell::default(), Shell::default());
        build_block(&mut body, &mut panes, block, &style, &mut lights);
        near.place(&body, Transform::from_translation(*at));
        glass.place(&panes, Transform::from_translation(*at));
    }
    if size >= 2 {
        lean_to(&mut near, shape, &style);
    }
    if style.ruin {
        wreckage(&mut near, shape);
    }

    let mut far = Shell::default();
    far_block(&mut far, &main, &style);
    if let Some((block, at)) = &wing {
        let mut body = Shell::default();
        far_block(&mut body, block, &style);
        far.place(&body, Transform::from_translation(*at));
    }
    let top = shape.chimney();
    far.block(
        Vec3::new(top.x - 0.32, main.high, -0.28),
        Vec3::new(
            top.x + 0.32,
            top.y - if style.ruin { 0.75 } else { 0.1 },
            0.28,
        ),
        RUBBLE,
    );
    House { near, far, glass }
}

/// The same block in a few dozen triangles.
fn far_block(shell: &mut Shell, b: &Block, style: &Style) {
    let walls = Wall::around(b.w, b.d);
    let timbered = style.tradition == Tradition::Frame;
    // From afar the timbers only darken the plaster.
    let surf = style.wall.shade(if timbered { 0.82 } else { 1.0 });
    for (w, open) in walls.iter().zip(&b.openings) {
        for (v0, v1, surf) in [(-0.3, style.base, RUBBLE), (style.base, b.high, surf)] {
            shell.face(
                [
                    w.at(0.0, v0, 0.0),
                    w.at(w.length, v0, 0.0),
                    w.at(w.length, v1, 0.0),
                    w.at(0.0, v1, 0.0),
                ],
                surf,
            );
        }
        let dark = ATTIC.shade(if style.ruin { 1.8 } else { 1.0 });
        for h in open.all() {
            shell.face(
                [
                    w.at(h.u0, h.v0, -0.03),
                    w.at(h.u1, h.v0, -0.03),
                    w.at(h.u1, h.v1, -0.03),
                    w.at(h.u0, h.v1, -0.03),
                ],
                dark,
            );
        }
    }
    for (at, shows) in [1, 3].into_iter().zip(b.gables) {
        let w = &walls[at];
        if shows {
            shell.face(
                [
                    w.at(0.0, b.high, 0.0),
                    w.at(w.length, b.high, 0.0),
                    w.at(w.length * 0.5, b.high + b.rise, 0.0),
                ],
                surf,
            );
        }
    }
    roof_of(b, style).build_far(shell);
}
