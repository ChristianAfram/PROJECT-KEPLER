//! The oasis: houses of mud brick and rammed earth with flat roofs, parapets
//! and protruding palm beams, small high windows, walled yards with a shade of
//! palm fronds, clay ovens, a well with a sweep and a fortified granary.
//! Smoke at meals comes from the oven beside the house.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

use bevy::prelude::*;

use super::cottage::{ATTIC, House, SINK_M};
use super::lands::Bin;
use super::mesh::{Shell, Surf, hash, noise};
use super::plan::Shape;
use super::props::{self, Prop};
use super::wall::{self, Hole, Trim, Wall};
use super::works::{self, CRIB_HALF};
use super::yard::{self, Item};
use crate::scans::Scan;

/// Mud plaster in the earths of one valley side or another.
const EARTHS: [[f32; 3]; 4] = [
    [2.2, 1.95, 1.95],
    [2.55, 2.35, 2.5],
    [1.95, 1.55, 1.45],
    [2.35, 2.2, 2.45],
];
/// Sun-cracked mud, bare where the plaster has fallen.
const BARE_MUD: Surf = Surf::new(Scan::Mud, 1.6, [2.6, 2.4, 2.45]);
const PALM: Surf = Surf::new(Scan::Bark, 0.9, [1.5, 1.35, 1.2]);
const PALM_WOOD: Surf = Surf::new(Scan::Planks, 1.4, [2.6, 2.1, 1.5]);
const FROND: Surf = Surf::new(Scan::Reed, 1.3, [1.0, 1.1, 0.75]);
const GREEN_FROND: Surf = Surf::new(Scan::Turf, 0.8, [0.35, 0.55, 0.5]);
const STONE: Surf = Surf::new(Scan::DryStone, 1.6, [2.6, 3.2, 3.8]);
const JAR: Surf = Surf::new(Scan::Tiles, 1.3, [0.95, 1.25, 1.5]);
const WATER: Surf = Surf::new(Scan::Clay, 2.0, [0.1, 0.18, 0.16]);
/// Faded indigo, ochre and plain palm doors.
const DOORS: [[f32; 3]; 4] = [
    [1.0, 2.0, 3.4],
    [2.4, 1.8, 1.1],
    [2.6, 2.2, 1.7],
    [1.0, 2.2, 1.9],
];

/// The parapet above the roof, and how far the walls lean in as they rise.
const PARAPET_M: f32 = 0.5;
const BATTER_M: f32 = 0.11;
const ROUND_M: f32 = 0.45;
const WALL_M: f32 = 0.3;
/// The roof of the main room above the ground.
const RAISE_M: f32 = 0.45;

pub const WORKSHOP_SMOKE: Vec3 = Vec3::new(-3.0, 3.7, -1.7);
pub const BIN: Bin = Bin {
    half: Vec2::new(CRIB_HALF.x - 0.45, CRIB_HALF.y - 0.4),
    base: 0.55,
    height: 6.0,
};

/// One mud-walled room, open to the sky unless roofed.
pub(super) struct Room {
    pub w: f32,
    pub d: f32,
    /// Top of the parapet.
    pub high: f32,
    pub surf: Surf,
    pub seed: f32,
    pub ruin: bool,
}

/// Stops along a wall: fine at the rounded ends, and at every opening.
fn stops(length: f32, step: f32, extra: impl Iterator<Item = f32>) -> Vec<f32> {
    let n = (length / step).ceil().max(1.0) as usize;
    let mut at: Vec<f32> = (0..=n).map(|i| length * i as f32 / n as f32).collect();
    at.extend(
        extra
            .chain([
                0.14,
                0.3,
                ROUND_M,
                length - ROUND_M,
                length - 0.3,
                length - 0.14,
            ])
            .filter(|c| *c > 0.0 && *c < length),
    );
    at.sort_by(f32::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    at
}

impl Room {
    /// Where the face of a wall is at `u` along it and `v` up it: corners
    /// rounded, walls leaning in, the plaster uneven.
    fn at(&self, wall: &Wall, u: f32, v: f32, inward: f32) -> Vec3 {
        let end = u.min(wall.length - u);
        let (mut along, mut deep) = (u, inward);
        if end < ROUND_M {
            let a = (1.0 - end.max(0.0) / ROUND_M) * FRAC_PI_4;
            let s = ROUND_M * (1.0 - a.sin());
            along = if u < wall.length * 0.5 {
                s
            } else {
                wall.length - s
            };
            deep += ROUND_M * (1.0 - a.cos());
        }
        let lean = BATTER_M * (v / self.high.max(2.6)).clamp(0.0, 1.0);
        along = lean + along * (wall.length - 2.0 * lean) / wall.length;
        let p = wall.at(along, v, deep + lean);
        let calm = ((end - 0.1) * 2.0).clamp(0.0, 1.0);
        let bump = 0.035 * calm * noise(u * 1.3 + self.seed, v * 1.6);
        p + wall.out * bump
    }

    /// How high the parapet stands at a place: worn, never level.
    fn crown(&self, p: Vec3) -> f32 {
        let worn = if self.ruin { 0.55 } else { 0.11 };
        let n = noise(p.x * 0.9 + self.seed, p.z * 0.9) + 0.5 * noise(p.x * 2.6, p.z * 2.6);
        let drop = if self.ruin { n.max(-0.2) + 0.3 } else { 0.0 };
        self.high + worn * n * 0.6 - worn * drop
    }

    fn tint(&self, u: f32, v: f32, side: usize) -> Vec3 {
        let s = self.seed + side as f32 * 13.0;
        let mut light =
            1.0 + 0.1 * noise(u * 0.7 + s, v * 0.7) + 0.06 * noise(u * 2.6, v * 2.6 + s);
        // Patches of newer and of older mud.
        let patch = noise(u * 0.85 + s * 3.0, v * 1.1);
        if patch > 0.35 {
            light *= 0.77;
        } else if patch < -0.45 {
            light *= 1.2;
        }
        // Rammed earth keeps the lines of its lifts.
        light *= 0.9 + 0.2 * hash((v / 0.55).round() as i32, self.seed as i32 + 7);
        // Rain runs off the parapet in streaks.
        let below = (self.high - v).max(0.0);
        let run = (noise(u * 6.0 + s, 0.3) - 0.2).max(0.0);
        light *= 1.0 - 0.3 * run * (1.0 - below / 1.4).clamp(0.0, 1.0);
        // Dust and sand splashed pale about the foot.
        let foot = (1.0 - v / (0.5 + 0.25 * noise(u * 1.4, s))).clamp(0.0, 1.0);
        Vec3::splat(light).lerp(Vec3::new(1.25, 1.22, 1.12) * light, foot)
    }

    /// Walls with their openings, the crown of the parapet and its inner face.
    pub fn walls(&self, body: &mut Shell, holes: &[Vec<Hole>; 4], roof: f32) {
        let walls = Wall::around(self.w, self.d);
        for (side, (w, holes)) in walls.iter().zip(holes).enumerate() {
            let us = stops(w.length, 0.6, holes.iter().flat_map(|h| [h.u0, h.u1]));
            let mut vs = stops_up(self.high, holes);
            vs.insert(0, -0.3);
            let top = vs.len() - 1;
            body.sheet(
                (us.len() - 1, top),
                self.surf,
                |i, j| {
                    let (u, v) = (us[i], vs[j]);
                    let mut p = self.at(w, u, v, 0.0);
                    if v > roof {
                        let crown = self.crown(p);
                        p.y = roof + (v - roof) * (crown - roof) / (self.high - roof);
                    }
                    (p, self.tint(u, v, side))
                },
                |i, j| {
                    let (u, v) = ((us[i] + us[i + 1]) * 0.5, (vs[j] + vs[j + 1]) * 0.5);
                    holes
                        .iter()
                        .any(|h| u > h.u0 && u < h.u1 && v > h.v0 && v < h.v1)
                },
            );
            // The top of the parapet, and down to the roof behind it.
            let inner = |p: Vec3| {
                Vec3::new(
                    p.x * (1.0 - 2.0 * WALL_M / self.w),
                    p.y,
                    p.z * (1.0 - 2.0 * WALL_M / self.d),
                )
            };
            let top_at = |u: f32| {
                let p = self.at(w, u, self.high, 0.0);
                p.with_y(self.crown(p))
            };
            for pair in us.windows(2) {
                let (a, b) = (top_at(pair[0]), top_at(pair[1]));
                let (ia, ib) = (inner(a), inner(b));
                body.face([a, b, ib, ia], self.surf.shade(1.12));
                body.face(
                    [ib, ib.with_y(roof), ia.with_y(roof), ia],
                    self.surf.shade(0.85),
                );
            }
        }
    }

    /// The beaten earth of the roof, holed if nobody mends it.
    pub fn roof(&self, body: &mut Shell, roof: f32) {
        let (x, z) = (self.w * 0.5 - WALL_M * 0.5, self.d * 0.5 - WALL_M * 0.5);
        let (nu, nv) = (7, 5);
        body.sheet(
            (nu, nv),
            self.surf,
            |i, j| {
                let p = Vec3::new(
                    -x + 2.0 * x * i as f32 / nu as f32,
                    roof,
                    z - 2.0 * z * j as f32 / nv as f32,
                );
                let n = noise(p.x * 1.1 + self.seed, p.z * 1.1);
                (p + Vec3::Y * 0.04 * n, Vec3::splat(1.18 + 0.16 * n))
            },
            |i, j| self.ruin && (1..4).contains(&i) && (1..4).contains(&j),
        );
        if self.ruin {
            body.face(
                [
                    Vec3::new(-x, roof - 1.4, z),
                    Vec3::new(x, roof - 1.4, z),
                    Vec3::new(x, roof - 1.4, -z),
                    Vec3::new(-x, roof - 1.4, -z),
                ],
                // Fallen earth fills the room.
                BARE_MUD.shade(0.4),
            );
            for k in 0..4 {
                let at = -x * 0.7 + x * 0.4 * k as f32;
                props::log(
                    body,
                    Vec3::new(at, roof - 0.05, -z),
                    Vec3::new(at + 0.3, roof - 0.5 * hash(k, 3), z * 0.6),
                    0.07,
                );
            }
        }
    }
}

fn stops_up(high: f32, holes: &[Hole]) -> Vec<f32> {
    let n = (high / 0.55).ceil() as usize;
    let mut at: Vec<f32> = (0..=n).map(|i| high * i as f32 / n as f32).collect();
    at.extend(
        holes
            .iter()
            .flat_map(|h| [h.v0, h.v1])
            .filter(|v| *v > 0.0 && *v < high),
    );
    at.sort_by(f32::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 0.04);
    at
}

/// The ends of the palm trunks that carry a roof.
pub(super) fn beams(body: &mut Shell, w: f32, z: f32, y: f32, seed: usize) {
    let n = ((w - 1.2) / 0.75) as usize;
    for k in 0..=n {
        let x = -w * 0.5 + 0.6 + (w - 1.2) * k as f32 / n.max(1) as f32;
        let out = 0.28 + 0.2 * hash(k as i32, seed as i32);
        for side in [1.0, -1.0] {
            let a = Vec3::new(x, y, side * (z - 0.25));
            props::log(
                body,
                a,
                a + Vec3::new(0.0, -0.02, side * (out + 0.2)),
                0.075,
            );
        }
    }
}

/// A small high window: deep in the wall, under a palm lintel.
pub(super) fn small_window(
    body: &mut Shell,
    glass: &mut Shell,
    wall: &Wall,
    h: &Hole,
    trim: Trim,
    pane: usize,
) {
    wall::window(body, glass, wall, h, BARE_MUD, trim, pane);
    let y = h.v1 + 0.13;
    props::log(
        body,
        wall.at(h.u0 - 0.2, y, -0.03),
        wall.at(h.u1 + 0.2, y, -0.03),
        0.07,
    );
}

fn earth(shape: Shape) -> Surf {
    Surf::new(
        Scan::Clay,
        2.0,
        EARTHS[(shape.variant / 2 + shape.variant) % 4],
    )
}

pub(super) fn trim(ruin: bool) -> Trim {
    Trim {
        depth: 0.24,
        frame: PALM_WOOD.shade(0.7),
        sill: BARE_MUD,
        shutter: None,
        ruin,
    }
}

/// The height of the main room's parapet.
fn height(shape: Shape) -> f32 {
    shape.measures()[2] + RAISE_M + PARAPET_M
}

fn door(body: &mut Shell, wall: &Wall, h: &Hole, shape: Shape) {
    if shape.lived() {
        let paint = Surf::new(Scan::Planks, 1.3, DOORS[(shape.variant * 7 + 2) % 4]);
        wall::door(body, wall, h, paint, PALM_WOOD, BARE_MUD, false);
    } else {
        // The door is gone; one plank still leans in the dark.
        let p = |u, v| wall.at(u, v, 0.3);
        body.face(
            [p(h.u0, 0.0), p(h.u1, 0.0), p(h.u1, h.v1), p(h.u0, h.v1)],
            ATTIC.shade(0.5),
        );
        body.beam(
            wall.at(h.u0 + 0.1, 0.0, -0.3),
            wall.at(h.u0 + 0.5, 1.6, 0.0),
            0.22,
            0.04,
            wall.out,
            PALM_WOOD.shade(0.5),
        );
    }
    let y = h.v1 + 0.17;
    for k in 0..2 {
        let lift = 0.13 * k as f32;
        props::log(
            body,
            wall.at(h.u0 - 0.28, y + lift, -0.02),
            wall.at(h.u1 + 0.28, y + lift, -0.02),
            0.07,
        );
    }
}

/// A clay bread oven, round as a beehive, with its mouth to the lane.
fn oven(body: &mut Shell, foot: Vec3, lived: bool) {
    let dome = [
        (0.78, -0.4),
        (0.74, 0.3),
        (0.6, 0.72),
        (0.34, 0.97),
        (0.14, 1.05),
        (0.13, 1.2),
        (0.08, 1.2),
    ];
    let clay = Surf::new(Scan::Clay, 1.2, EARTHS[2]);
    body.lathe(foot, &dome, 9, clay);
    let z = foot.z + 0.755;
    let p = |x: f32, y: f32, out: f32| Vec3::new(foot.x + x, y, z + out);
    body.face(
        [
            p(-0.2, 0.08, 0.0),
            p(0.2, 0.08, 0.0),
            p(0.16, 0.42, -0.04),
            p(-0.16, 0.42, -0.04),
        ],
        ATTIC.shade(if lived { 0.35 } else { 0.8 }),
    );
}

fn oven_foot(shape: Shape) -> Vec3 {
    let [w, d, ..] = shape.measures();
    Vec3::new(-w * 0.5 - 0.9, 0.0, -d * 0.18)
}

pub fn smoke(shape: Shape) -> Vec3 {
    oven_foot(shape) + Vec3::Y * 1.3
}

/// Outside the left front window, high up.
pub fn lamp(shape: Shape) -> Vec3 {
    let [w, d, ..] = shape.measures();
    Vec3::new(-w * 0.28, 1.9, d * 0.5 + 0.45)
}

fn window(u: f32, wide: f32, v0: f32) -> Hole {
    Hole::new(u, wide, v0, 0.55)
}

/// The holes of the main room: the door first on the front.
fn openings(shape: Shape) -> [Vec<Hole>; 4] {
    let [w, d, ..] = shape.measures();
    let v = shape.variant;
    let size = shape.size.unwrap_or(0);
    let mid = w * 0.5;
    let sill = 1.55 + 0.15 * (v % 3) as f32;
    let door = Hole::new(mid + [0.0, -0.4, 0.45, 0.2][v % 4], 0.95, 0.0, 1.9);
    let mut front = vec![
        door,
        window(mid - w * 0.29, 0.5, sill),
        window(mid + w * 0.3, 0.45, sill),
    ];
    if w > 8.8 {
        front.push(window(mid - w * 0.14, 0.34, sill + 0.15));
    }
    let right = if size == 0 {
        vec![window(d * 0.45, 0.4, sill)]
    } else {
        Vec::new()
    };
    let back = vec![window(mid + w * 0.2, 0.4, sill)];
    [front, right, back, Vec::new()]
}

fn main_room(shape: Shape) -> Room {
    let [w, d, ..] = shape.measures();
    Room {
        w,
        d,
        high: height(shape),
        surf: if shape.lived() {
            earth(shape)
        } else {
            BARE_MUD.shade(0.95)
        },
        seed: shape.variant as f32 * 7.7,
        ruin: !shape.lived(),
    }
}

/// The lower room of a large family, along +x, with its own parapet.
fn wing(shape: Shape) -> (Room, Vec3) {
    let [w, d, ..] = shape.measures();
    let (long, deep) = (3.6, d - 1.2);
    let room = Room {
        w: long,
        d: deep,
        high: height(shape) - 0.65,
        surf: earth(shape).shade(0.92),
        seed: shape.variant as f32 * 3.1 + 5.0,
        ruin: false,
    };
    (room, Vec3::new(w * 0.5 + long * 0.5 - 0.1, 0.0, -0.3))
}

/// A room on the roof, for the largest households.
fn upper(body: &mut Shell, shape: Shape) -> (f32, Vec3) {
    let [w, d, ..] = shape.measures();
    let roof = height(shape) - PARAPET_M;
    let room = Room {
        w: 3.2,
        d: d * 0.62,
        high: 2.1,
        surf: earth(shape).shade(1.1),
        seed: shape.variant as f32 + 40.0,
        ruin: false,
    };
    let mut up = Shell::default();
    let holes = [
        vec![Hole::new(1.6, 0.6, 0.35, 1.2)],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    ];
    room.walls(&mut up, &holes, 1.75);
    room.roof(&mut up, 1.75);
    let front = Wall::around(room.w, room.d)[0];
    let p = |u, v| front.at(u, v, 0.25);
    up.face(
        [p(1.3, 0.35), p(1.9, 0.35), p(1.9, 1.55), p(1.3, 1.55)],
        ATTIC.shade(0.7),
    );
    let at = Vec3::new(-w * 0.5 + 1.75, roof - 0.05, -d * 0.5 + room.d * 0.5 + 0.1);
    body.place(&up, Transform::from_translation(at));
    (roof, at)
}

/// Little horns on the corners of the parapet.
fn horns(body: &mut Shell, room: &Room) {
    let (x, z) = (room.w * 0.5 - BATTER_M - 0.3, room.d * 0.5 - BATTER_M - 0.3);
    for (sx, sz) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        let foot = Vec3::new(sx * x, room.high - 0.15, sz * z);
        body.lathe(
            foot,
            &[(0.27, 0.0), (0.2, 0.25), (0.08, 0.45), (0.0, 0.5)],
            6,
            room.surf.shade(1.1),
        );
    }
}

/// Lumps of fallen wall at the foot of an abandoned house.
fn rubble(body: &mut Shell, shape: Shape) {
    let [w, d, ..] = shape.measures();
    for k in 0..9 {
        let r = |n| hash(shape.variant as i32 * 23 + k, n);
        let x = (r(1) - 0.5) * (w + 1.0);
        let z = if k % 3 == 0 {
            -d * 0.5 - 0.4
        } else {
            d * 0.5 + 0.25 + r(2) * 0.8
        };
        let big = 0.18 + 0.35 * r(3) * r(3);
        body.lathe(
            Vec3::new(x, -0.05, z),
            &[
                (big * 1.3, -0.05),
                (big, big * 0.45),
                (big * 0.4, big * 0.75),
                (0.0, big * 0.8),
            ],
            6,
            BARE_MUD.shade(0.9 + 0.3 * r(4)),
        );
    }
}

pub fn house(shape: Shape) -> House {
    let (mut near, mut glass) = (Shell::default(), Shell::default());
    let [w, d, ..] = shape.measures();
    let room = main_room(shape);
    let holes = openings(shape);
    let roof = room.high - PARAPET_M;
    room.walls(&mut near, &holes, roof);
    room.roof(&mut near, roof);
    let mut pane = shape.variant;
    let walls = Wall::around(w, d);
    for (side, (wall, holes)) in walls.iter().zip(&holes).enumerate() {
        for (k, h) in holes.iter().enumerate() {
            if side == 0 && k == 0 {
                door(&mut near, wall, h, shape);
            } else {
                pane += 3;
                small_window(&mut near, &mut glass, wall, h, trim(room.ruin), pane);
            }
        }
    }
    beams(&mut near, w, d * 0.5 - BATTER_M, roof - 0.14, shape.variant);
    if shape.variant % 3 != 1 && !room.ruin {
        horns(&mut near, &room);
    }
    // A spout of hollowed palm that throws the rare rain clear of the wall.
    near.beam(
        Vec3::new(w * 0.28, roof + 0.02, d * 0.5 - 0.3),
        Vec3::new(w * 0.28, roof - 0.08, d * 0.5 + 0.55),
        0.14,
        0.08,
        Vec3::Y,
        PALM_WOOD.shade(0.6),
    );
    // Footing under the walls.
    near.block(
        Vec3::new(-w * 0.5 + 0.2, -SINK_M, -d * 0.5 + 0.2),
        Vec3::new(w * 0.5 - 0.2, -0.25, d * 0.5 - 0.2),
        STONE.shade(0.5),
    );
    oven(&mut near, oven_foot(shape), shape.lived());

    let size = shape.size.unwrap_or(0);
    let wing = (size >= 1).then(|| wing(shape));
    if let Some((block, at)) = &wing {
        let (mut body, mut panes) = (Shell::default(), Shell::default());
        let front = vec![window(block.w * 0.55, 0.42, 1.35)];
        let right = vec![window(block.d * 0.5, 0.4, 1.35)];
        let holes = [front, right, Vec::new(), Vec::new()];
        block.walls(&mut body, &holes, block.high - 0.35);
        block.roof(&mut body, block.high - 0.35);
        let sides = Wall::around(block.w, block.d);
        for (wall, holes) in sides.iter().zip(&holes) {
            for h in holes {
                pane += 3;
                small_window(&mut body, &mut panes, wall, h, trim(false), pane);
            }
        }
        beams(
            &mut body,
            block.w,
            block.d * 0.5 - BATTER_M,
            block.high - 0.5,
            shape.variant + 1,
        );
        near.place(&body, Transform::from_translation(*at));
        glass.place(&panes, Transform::from_translation(*at));
    }
    let top = (size >= 2).then(|| upper(&mut near, shape));
    if room.ruin {
        rubble(&mut near, shape);
    }

    let mut far = Shell::default();
    far_room(&mut far, &room, &holes);
    if let Some((block, at)) = &wing {
        let mut body = Shell::default();
        far_room(&mut body, block, &Default::default());
        far.place(&body, Transform::from_translation(*at));
    }
    if let Some((_, at)) = top {
        far.block(
            at + Vec3::new(-1.55, 0.0, -d * 0.3),
            at + Vec3::new(1.55, 2.1, d * 0.3),
            room.surf,
        );
    }
    let foot = oven_foot(shape);
    far.lathe(foot, &[(0.75, 0.0), (0.55, 0.75), (0.0, 1.1)], 5, BARE_MUD);
    House { near, far, glass }
}

/// The same room in a few dozen triangles.
fn far_room(shell: &mut Shell, room: &Room, holes: &[Vec<Hole>; 4]) {
    let (x, z) = (room.w * 0.5, room.d * 0.5);
    let low = [(-x, z), (x, z), (x, -z), (-x, -z)];
    let inset = |(a, c): (f32, f32)| (a - BATTER_M * a.signum(), c - BATTER_M * c.signum());
    for i in 0..4 {
        let (a, b) = (low[i], low[(i + 1) % 4]);
        let (ta, tb) = (inset(a), inset(b));
        shell.face(
            [
                Vec3::new(a.0, -0.3, a.1),
                Vec3::new(b.0, -0.3, b.1),
                Vec3::new(tb.0, room.high, tb.1),
                Vec3::new(ta.0, room.high, ta.1),
            ],
            room.surf,
        );
    }
    let y = room.high - if room.ruin { 0.9 } else { 0.12 };
    let top = low.map(|c| {
        let c = inset(c);
        Vec3::new(c.0, y, c.1)
    });
    shell.face(
        top,
        if room.ruin {
            ATTIC.shade(2.0)
        } else {
            room.surf.shade(1.15)
        },
    );
    for (w, holes) in Wall::around(room.w, room.d).iter().zip(holes) {
        for h in holes {
            let p = |u, v| w.at(u, v, -0.02);
            shell.face(
                [p(h.u0, h.v0), p(h.u1, h.v0), p(h.u1, h.v1), p(h.u0, h.v1)],
                ATTIC.shade(0.8),
            );
        }
    }
}

// ---- what the village holds in common --------------------------------------

/// A tapering tower of rammed earth.
fn tower(s: &mut Shell, at: Vec3, half: f32, high: f32, surf: Surf) {
    let ring =
        |y: f32, k: f32| [(-k, k), (k, k), (k, -k), (-k, -k)].map(|(x, z)| at + Vec3::new(x, y, z));
    let (low, top) = (ring(-0.4, half), ring(high, half * 0.72));
    for i in 0..4 {
        let j = (i + 1) % 4;
        s.face(
            [low[i], low[j], top[j], top[i]],
            surf.shade(1.0 - 0.05 * i as f32),
        );
    }
    s.face(top, surf.shade(1.15));
    // A band of blind niches, and the stepped crown.
    for (i, out) in [Vec3::Z, Vec3::X, Vec3::NEG_Z, Vec3::NEG_X]
        .into_iter()
        .enumerate()
    {
        let side = Vec3::Y.cross(out);
        let y = high - 0.75;
        let k = half * 0.72 + (half - half * 0.72) * (0.75 / (high + 0.4)) + 0.015;
        for n in [-1.0, 0.0, 1.0] {
            let c = at + out * k + side * n * half * 0.4 + Vec3::Y * y;
            s.face(
                [c - side * 0.09, c + side * 0.09, c + Vec3::Y * 0.3],
                ATTIC.shade(1.2 + i as f32 * 0.1),
            );
        }
    }
    for c in [top[0], top[2]] {
        let foot = c.lerp(at + Vec3::Y * high, 0.18);
        s.lathe(
            foot,
            &[(0.2, -0.05), (0.13, 0.28), (0.0, 0.5)],
            5,
            surf.shade(1.1),
        );
    }
}

const GRANARY: Surf = Surf::new(Scan::Clay, 2.0, [2.15, 1.8, 1.8]);

/// The store: an agadir's strong corners and back, its front and sides shut
/// only by palm poles, so that the level shows.
pub fn granary() -> Shell {
    let mut s = Shell::default();
    let (x, z) = (CRIB_HALF.x, CRIB_HALF.y);
    let top = BIN.base + BIN.height;
    s.block(
        Vec3::new(-x - 0.1, -0.8, -z - 0.1),
        Vec3::new(x + 0.1, BIN.base - 0.02, z + 0.1),
        STONE,
    );
    for px in [-x, x] {
        for pz in [-z, z] {
            tower(&mut s, Vec3::new(px, 0.0, pz), 0.55, top + 0.9, GRANARY);
        }
    }
    s.block(
        Vec3::new(-x, BIN.base, -z - 0.15),
        Vec3::new(x, top + 0.15, -BIN.half.y - 0.06),
        GRANARY.shade(0.9),
    );
    let poles = 12;
    for k in 1..=poles {
        let y = BIN.base + BIN.height * k as f32 / (poles as f32 + 0.5);
        for (a, b) in [
            (Vec3::new(-x, y, z), Vec3::new(x, y, z)),
            (Vec3::new(x, y, -z), Vec3::new(x, y, z)),
            (Vec3::new(-x, y, -z), Vec3::new(-x, y, z)),
        ] {
            let sag = Vec3::Y * 0.04 * (hash(k, a.x as i32) - 0.5);
            props::log(&mut s, a + sag, b - sag, 0.05);
        }
    }
    quarters(&mut s, x, z + 0.06, BIN);
    // The roof with its parapet over the whole.
    s.block(
        Vec3::new(-x - 0.2, top + 0.15, -z - 0.2),
        Vec3::new(x + 0.2, top + 0.6, z + 0.2),
        GRANARY,
    );
    beams(&mut s, 2.0 * x, z + 0.15, top + 0.3, 5);
    let mut k = -x + 0.3;
    while k < x {
        for pz in [-z - 0.08, z + 0.08] {
            s.lathe(
                Vec3::new(k, top + 0.58, pz),
                &[(0.17, 0.0), (0.1, 0.22), (0.0, 0.34)],
                4,
                GRANARY.shade(1.15),
            );
        }
        k += 1.3;
    }
    s
}

/// Pale marks at each quarter of a year's food.
fn quarters(s: &mut Shell, x: f32, z: f32, bin: Bin) {
    let pale = Surf::new(Scan::Planks, 1.5, [4.2, 3.8, 3.0]);
    for quarter in 1..=4 {
        let y = bin.base + bin.height * quarter as f32 / 4.0;
        for px in [-x + 0.55, x - 0.55] {
            s.block(
                Vec3::new(px - 0.2, y - 0.07, z - 0.06),
                Vec3::new(px + 0.2, y + 0.07, z + 0.06),
                pale,
            );
        }
    }
}

/// The fortified house of the granary: high blank walls, slits, one great door.
pub fn hall() -> Shell {
    let mut s = Shell::default();
    let (w, d, high) = (10.0, 6.4, 5.0);
    let room = Room {
        w,
        d,
        high,
        surf: GRANARY,
        seed: 61.0,
        ruin: false,
    };
    let entry = Hole::new(w * 0.5, 2.4, 0.0, 2.9);
    let slit = |u: f32, v: f32| Hole::new(u, 0.22, v, 0.55);
    let front = vec![
        entry,
        slit(1.6, 3.4),
        slit(3.2, 3.4),
        slit(6.8, 3.4),
        slit(8.4, 3.4),
    ];
    let ends = vec![slit(2.0, 3.4), slit(4.4, 3.4)];
    let holes = [front, ends.clone(), Vec::new(), ends];
    room.walls(&mut s, &holes, high - PARAPET_M);
    room.roof(&mut s, high - PARAPET_M);
    for (wall, holes) in Wall::around(w, d).iter().zip(&holes) {
        for h in holes.iter().filter(|h| h.v0 > 0.1) {
            let p = |u, v| wall.at(u, v, 0.3);
            s.face(
                [p(h.u0, h.v0), p(h.u1, h.v0), p(h.u1, h.v1), p(h.u0, h.v1)],
                ATTIC.shade(0.5),
            );
        }
    }
    let front = Wall::around(w, d)[0];
    wall::door(
        &mut s,
        &front,
        &entry,
        PALM_WOOD.shade(0.55),
        PALM_WOOD,
        BARE_MUD,
        false,
    );
    beams(&mut s, w, d * 0.5 - BATTER_M, high - PARAPET_M - 0.2, 9);
    for x in [-w * 0.5 + 0.2, w * 0.5 - 0.2] {
        for z in [-d * 0.5 + 0.2, d * 0.5 - 0.2] {
            tower(&mut s, Vec3::new(x, 0.0, z), 0.75, high + 1.1, GRANARY);
        }
    }
    s.block(
        Vec3::new(-w * 0.5 + 0.3, -SINK_M, -d * 0.5 + 0.3),
        Vec3::new(w * 0.5 - 0.3, -0.25, d * 0.5 - 0.3),
        STONE.shade(0.5),
    );
    for k in 0..4 {
        jar(
            &mut s,
            Vec3::new(-3.8 + 0.6 * k as f32, -0.05, d * 0.5 + 0.55),
            0.8,
        );
    }
    s
}

/// A shed of earth open to the front under a flat roof of palm.
pub fn workshop(kind: usize) -> Shell {
    let mut s = Shell::default();
    let (w, d, high) = works::SHOP;
    let mud = Surf::new(Scan::Clay, 2.0, EARTHS[kind * 2]);
    let walls = Wall::around(w, d);
    for i in [1, 2, 3] {
        let side = &walls[i];
        wall::surface(
            &mut s,
            side,
            [-0.2, high + 0.55],
            &[],
            mud,
            0.0,
            wall::Age {
                bumps: 0.06,
                seed: i as f32 * 4.0 + kind as f32,
            },
        );
        let inner = |u, v| side.at(u, v, 0.3);
        s.face(
            [
                inner(side.length, -0.2),
                inner(0.0, -0.2),
                inner(0.0, high + 0.55),
                inner(side.length, high + 0.55),
            ],
            mud.shade(0.55),
        );
        let p = |u, i| side.at(u, high + 0.55, i);
        s.face(
            [
                p(0.0, 0.0),
                p(side.length, 0.0),
                p(side.length, 0.3),
                p(0.0, 0.3),
            ],
            mud,
        );
    }
    for k in 0..4 {
        let x = -w * 0.5 + 0.2 + (w - 0.4) * k as f32 / 3.0;
        props::log(
            &mut s,
            Vec3::new(x, -0.3, d * 0.5 - 0.1),
            Vec3::new(x + 0.06 * (hash(k, 4) - 0.5), high, d * 0.5 - 0.1),
            0.15,
        );
    }
    props::log(
        &mut s,
        Vec3::new(-w * 0.5, high + 0.05, d * 0.5 - 0.1),
        Vec3::new(w * 0.5, high + 0.05, d * 0.5 - 0.1),
        0.13,
    );
    // Palm trunks and a thick bed of fronds, ragged over the front.
    for k in 0..11 {
        let x = -w * 0.5 + 0.3 + (w - 0.6) * k as f32 / 10.0;
        let out = 0.25 + 0.3 * hash(k, 9);
        props::log(
            &mut s,
            Vec3::new(x, high + 0.18, -d * 0.5),
            Vec3::new(x, high + 0.18, d * 0.5 + out),
            0.08,
        );
    }
    s.block(
        Vec3::new(-w * 0.5 + 0.2, high + 0.27, -d * 0.5 + 0.2),
        Vec3::new(w * 0.5 - 0.2, high + 0.42, d * 0.5 - 0.15),
        FROND,
    );
    let cap = mud.shade(1.2);
    works::fittings(&mut s, kind, WORKSHOP_SMOKE, BARE_MUD, cap);
    s
}

/// A well with a sweep: a forked palm, a long pole, a stone to weigh it down.
pub fn well() -> Shell {
    let mut s = Shell::default();
    let ring = [
        (1.15, -0.5),
        (1.1, 0.5),
        (1.14, 0.62),
        (1.05, 0.72),
        (0.82, 0.7),
        (0.8, 0.3),
    ];
    s.lathe(Vec3::ZERO, &ring, 14, BARE_MUD);
    s.lathe(Vec3::ZERO, &[(0.82, 0.32), (0.0, 0.321)], 14, WATER);
    s.lathe(
        Vec3::ZERO,
        &[(2.1, -0.2), (1.9, 0.06), (1.1, 0.1)],
        16,
        STONE.shade(0.9),
    );
    let fork = Vec3::new(-2.3, 2.5, 0.0);
    for z in [-0.2, 0.2] {
        props::log(
            &mut s,
            Vec3::new(-2.3, -0.3, z),
            fork + Vec3::new(0.0, 0.25, z * 1.3),
            0.12,
        );
    }
    let tip = Vec3::new(0.15, 4.3, 0.0);
    let butt = fork - (tip - fork) * 0.55;
    props::log(&mut s, butt, tip, 0.08);
    s.lathe(
        butt - Vec3::Y * 0.3,
        &[(0.12, 0.0), (0.33, 0.2), (0.28, 0.45), (0.0, 0.52)],
        7,
        STONE,
    );
    // The rope and the leather bucket.
    let bucket = Vec3::new(0.15, 1.15, 0.0);
    s.beam(
        tip,
        bucket + Vec3::Y * 0.3,
        0.025,
        0.025,
        Vec3::Z,
        PALM_WOOD.shade(0.8),
    );
    s.lathe(
        bucket,
        &[(0.08, -0.05), (0.2, 0.12), (0.16, 0.3), (0.13, 0.3)],
        8,
        PALM.shade(0.6),
    );
    for k in 0..3 {
        jar(
            &mut s,
            Vec3::new(1.3 + 0.1 * k as f32, 0.05, -0.7 + 0.6 * k as f32),
            0.75,
        );
    }
    s
}

// ---- the yard ---------------------------------------------------------------

fn jar(s: &mut Shell, foot: Vec3, size: f32) {
    let shape = [
        (0.13, 0.0),
        (0.3, 0.22),
        (0.33, 0.42),
        (0.22, 0.66),
        (0.1, 0.76),
        (0.14, 0.86),
        (0.09, 0.86),
    ]
    .map(|(r, y)| (r * size, y * size));
    s.lathe(
        foot,
        &shape,
        8,
        JAR.shade(0.85 + 0.3 * hash((foot.x * 9.0) as i32, (foot.z * 7.0) as i32)),
    );
}

pub fn jars(s: &mut Shell) {
    for (x, z, size) in [(-0.3, 0.0, 1.0), (0.3, 0.1, 0.8), (0.05, -0.35, 0.62)] {
        jar(s, Vec3::new(x, -0.04, z), size);
    }
}

/// A panel of a mud yard wall along x, taller than a man.
pub fn mud_wall(s: &mut Shell, broken: bool) {
    let half = yard_panel() * 0.5 + 0.04;
    let n = 4;
    let top = |i: usize| {
        let worn = 0.1 * hash(i as i32 % 4, 31);
        if broken {
            0.35 + 1.2 * hash(i as i32 % 4, 33) * hash(i as i32 % 4, 37)
        } else {
            1.75 + worn
        }
    };
    let surf = if broken {
        BARE_MUD.shade(0.9)
    } else {
        Surf::new(Scan::Clay, 1.8, EARTHS[0])
    };
    for i in 0..n {
        let (x0, x1) = (
            -half + 2.0 * half * i as f32 / n as f32,
            -half + 2.0 * half * (i + 1) as f32 / n as f32,
        );
        let (t0, t1) = (top(i), top(i + 1));
        let dusty = Vec3::new(1.3, 1.3, 1.25);
        for z in [1.0, -1.0] {
            let (a, b) = if z > 0.0 {
                ((x0, t0), (x1, t1))
            } else {
                ((x1, t1), (x0, t0))
            };
            s.poly([
                (Vec3::new(a.0, -0.3, 0.2 * z), surf.mul(dusty)),
                (Vec3::new(b.0, -0.3, 0.2 * z), surf.mul(dusty)),
                (
                    Vec3::new(b.0, b.1, 0.12 * z),
                    surf.shade(1.0 + 0.1 * hash(i as i32, 39)),
                ),
                (Vec3::new(a.0, a.1, 0.12 * z), surf),
            ]);
        }
        s.face(
            [
                Vec3::new(x0, t0, 0.12),
                Vec3::new(x1, t1, 0.12),
                Vec3::new(x1, t1, -0.12),
                Vec3::new(x0, t0, -0.12),
            ],
            surf.shade(1.18),
        );
    }
    for (x, t, way) in [(-half, top(0), -1.0f32), (half, top(n), 1.0)] {
        let p = |y: f32, z: f32| Vec3::new(x, y, z * way);
        s.face(
            [p(-0.3, 0.2), p(-0.3, -0.2), p(t, -0.12), p(t, 0.12)],
            surf.shade(0.85),
        );
    }
}

fn yard_panel() -> f32 {
    props::PANEL_M
}

/// Four palm posts under a thatch of fronds: the yard's shade.
pub fn palm_shade(s: &mut Shell) {
    for x in [-1.1, 1.1] {
        for z in [-0.8, 0.8] {
            props::log(
                s,
                Vec3::new(x, -0.3, z),
                Vec3::new(x * 1.03, 2.05 + 0.08 * z, z),
                0.08,
            );
        }
    }
    for z in [-0.8, 0.8] {
        props::log(
            s,
            Vec3::new(-1.35, 2.08 + 0.08 * z, z),
            Vec3::new(1.35, 2.08 + 0.08 * z, z),
            0.06,
        );
    }
    // Fronds laid across, their tips drooping past the poles.
    for k in 0..34 {
        let r = |n| hash(k, n);
        let x = -1.3 + 2.6 * (k as f32 + 0.5) / 34.0 + 0.1 * (r(1) - 0.5);
        let green = if k % 9 == 0 { GREEN_FROND } else { FROND };
        let shade = green.shade(0.8 + 0.4 * r(2));
        let y = 2.2 + 0.07 * r(3);
        let mid = Vec3::new(x, y + 0.08, 0.0);
        for way in [1.0f32, -1.0] {
            let end = Vec3::new(
                x + 0.3 * (r(4) - 0.5),
                y - 0.3 * r(5),
                way * (1.1 + 0.3 * r(6)),
            );
            let side = Vec3::X * 0.13;
            s.leaf(
                [mid - side, mid + side, end + side * 0.2, end - side * 0.2],
                shade,
            );
        }
    }
    s.block(
        Vec3::new(-0.9, -0.1, -0.55),
        Vec3::new(0.5, 0.28, -0.1),
        BARE_MUD,
    );
}

/// Cut fronds and thorn for the oven, tied and stacked.
pub fn brush(s: &mut Shell) {
    for k in 0..40 {
        let r = |n| hash(k, n + 50);
        let at = Vec3::new(
            (r(1) - 0.5) * 1.3,
            0.1 + 0.5 * r(2) * (1.0 - (r(1) - 0.5).abs()),
            (r(3) - 0.5) * 0.3,
        );
        let along =
            Quat::from_rotation_y((r(4) - 0.5) * 0.5) * Vec3::new(0.15 * (r(5) - 0.5), 0.0, 1.0);
        let end = at + along * (0.4 + 0.4 * r(6));
        let side = Vec3::X * (0.03 + 0.05 * r(7));
        s.leaf(
            [at - along * 0.4 - side, at - along * 0.4 + side, end],
            FROND.shade(1.0 + 0.8 * r(8)),
        );
    }
}

/// Sand blown into a heap against whatever nobody sweeps.
pub fn drift(s: &mut Shell) {
    let sand = Surf::new(Scan::Clay, 1.0, [2.7, 2.9, 3.4]);
    let n = 8;
    s.sheet(
        (n, 4),
        sand,
        |i, j| {
            let a = i as f32 / n as f32 * TAU;
            let t = j as f32 / 4.0;
            let r = (1.0 - t) * (1.0 + 0.2 * noise(a * 2.0, 1.0));
            let p = Vec3::new(
                a.cos() * r * 0.9,
                0.3 * (t * FRAC_PI_2).sin() - 0.04,
                -a.sin() * r * 0.55,
            );
            (p, Vec3::splat(0.95 + 0.1 * noise(a * 3.0, t * 4.0)))
        },
        |_, _| false,
    );
}

/// Walled round the back and sides; shade, jars and fuel within.
pub fn yard(shape: Shape, plot: usize) -> Vec<Item> {
    let [w, d, ..] = shape.measures();
    let (hw, hd) = (w * 0.5, d * 0.5);
    let roll = |n: i32| hash(plot as i32, n + 100);
    let lived = shape.lived();
    let mut items = Vec::new();
    let wall = if lived {
        Prop::MudWall
    } else {
        Prop::BrokenMudWall
    };
    yard::enclose(&mut items, shape, plot, wall);
    let mut put = |prop, x: f32, z: f32, yaw: f32| {
        items.push(Item {
            prop,
            at: Vec2::new(x, z),
            yaw,
        });
    };
    if !lived {
        for k in 0..10 {
            let (a, b) = (roll(500 + k), roll(540 + k));
            let (x, z) = match k % 3 {
                0 => ((a - 0.5) * w, hd + 0.3 + b * 0.3),
                1 => (hw + 0.4 + b * 0.5, (a - 0.5) * d),
                _ => ((a - 0.5) * (w + 6.0), -hd - 2.0 - b * 3.0),
            };
            put(Prop::Drift, x, z, a * 6.3);
        }
        return items;
    }
    let size = shape.size.unwrap_or(0);
    let side = if size == 0 { 1.0 } else { -1.0 };
    if roll(2) < 0.8 {
        put(
            Prop::PalmShade,
            side * (hw + 2.4),
            -hd - 1.8,
            (roll(3) - 0.5) * 0.3,
        );
    }
    put(Prop::Brush, -hw - 1.6, -hd - 1.2, (roll(4) - 0.5) * 0.4);
    put(
        Prop::Jars,
        if roll(5) < 0.5 { -hw + 0.4 } else { hw - 0.4 },
        hd + 0.5,
        roll(6) * 6.3,
    );
    if roll(7) < 0.5 {
        put(Prop::Jars, 0.6, -hd - 0.8, roll(8) * 6.3);
    }
    for k in 0..2 {
        if roll(9 + k) < 0.6 {
            put(
                Prop::VegBed,
                -1.6 + 3.0 * k as f32,
                -hd - 3.4,
                (roll(20 + k) - 0.5) * 0.1,
            );
        }
    }
    if roll(12) < 0.35 {
        put(Prop::Trough, -hw - 2.3, 1.4, FRAC_PI_2);
    }
    if size == 0 && roll(15) < 0.5 {
        put(Prop::Sacks, hw + 0.7, roll(16) - 0.5, roll(19) * 6.3);
    }
    items
}
