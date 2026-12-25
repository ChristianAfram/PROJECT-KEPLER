//! Below the fells: low houses of turf and stone, half sunk, their grass roofs
//! side by side with plank gables to the front; stone walls, drying racks with
//! fish, boats turned over, a raised store hut. Snow lies on it all as the
//! season's shader lays it.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use super::cottage::{ATTIC, House, SINK_M};
use super::lands::Bin;
use super::mesh::{Shell, Surf, hash, noise};
use super::plan::Shape;
use super::props::{self, Prop};
use super::wall::{self, Age, Wall};
use super::works::{self, CRIB_HALF};
use super::yard::{self, Item};
use crate::scans::Scan;

const TURF: Surf = Surf::new(Scan::Turf, 1.6, [0.46, 0.58, 0.33]);
/// The dark peat of a cut sod.
const SOD: Surf = Surf::new(Scan::Chips, 1.0, [0.8, 0.9, 1.0]);
const STONE: Surf = Surf::new(Scan::DryStone, 1.5, [2.3, 3.5, 5.6]);
const BOULDER: Surf = Surf::new(Scan::OldStone, 1.6, [0.75, 0.9, 1.1]);
/// Plank fronts: tarred, weathered and silvered.
const BOARDS: [[f32; 3]; 4] = [
    [1.0, 0.85, 0.75],
    [2.2, 2.1, 1.95],
    [2.1, 1.25, 0.9],
    [1.5, 1.45, 1.35],
];
const FRAME: Surf = Surf::new(Scan::Planks, 1.4, [3.2, 3.1, 2.9]);
const DRIFTWOOD: Surf = Surf::new(Scan::Planks, 1.6, [2.3, 2.25, 2.1]);
const TAR: Surf = Surf::new(Scan::Planks, 1.6, [0.55, 0.5, 0.48]);
const IRON: Surf = Surf::new(Scan::Planks, 1.0, [0.3, 0.3, 0.33]);
const FISH: Surf = Surf::new(Scan::Clay, 0.5, [2.8, 3.8, 5.5]);
const TUFT: Surf = Surf::new(Scan::Thatch, 0.7, [1.1, 1.5, 0.6]);
const PEAT: Surf = Surf::new(Scan::Chips, 0.7, [0.55, 0.6, 0.75]);
const WATER: Surf = Surf::new(Scan::Clay, 2.0, [0.08, 0.14, 0.18]);

/// Eaves above the ground, and how steep the turf lies.
const EAVE_M: f32 = 1.25;
const PITCH: f32 = 37.0;
/// How far a turf bank spreads out from the wall it keeps warm.
const BANK_M: f32 = 1.0;
const DOOR_M: f32 = 1.72;

pub const WORKSHOP_SMOKE: Vec3 = Vec3::new(-3.0, 5.0, -1.7);
pub const BIN: Bin = Bin {
    half: Vec2::new(CRIB_HALF.x - 0.3, CRIB_HALF.y - 0.3),
    base: 1.35,
    height: 4.6,
};

fn boards(shape: Shape) -> Surf {
    let tint = BOARDS[(shape.variant / 2 + shape.variant) % 4];
    let surf = Surf::new(Scan::Planks, 2.0, tint);
    if shape.lived() {
        surf
    } else {
        Surf::new(Scan::Planks, 2.0, [1.7, 1.75, 1.7])
    }
}

/// One gable unit: a narrow house with its ridge running back from the lane.
#[derive(Clone, Copy)]
struct Unit {
    /// Middle of the unit: across and back.
    x: f32,
    z: f32,
    w: f32,
    d: f32,
    eave: f32,
}

impl Unit {
    fn rise(&self) -> f32 {
        self.w * 0.5 * PITCH.to_radians().tan()
    }

    fn front(&self) -> f32 {
        self.z + self.d * 0.5
    }

    /// The top of the plank front at `u` from its left edge.
    fn gable(&self, u: f32) -> f32 {
        self.eave + self.rise() * (1.0 - (u / self.w * 2.0 - 1.0).abs())
    }

    fn face(&self) -> Wall {
        Wall {
            foot: Vec3::new(self.x - self.w * 0.5, 0.0, self.front()),
            right: Vec3::X,
            out: Vec3::Z,
            length: self.w,
        }
    }
}

/// The thick grass roof of a gable `w` wide and `d` deep about the origin, its
/// ridge along z. A neglected one has fallen in.
pub(super) fn turf_roof(s: &mut Shell, w: f32, d: f32, eave: f32, ruin: bool, seed: f32) {
    let half = w * 0.5;
    let rise = half * PITCH.to_radians().tan();
    let high = eave + rise;
    let profile = [
        (-half - 0.2, eave - 0.12),
        (-half - 0.06, eave + 0.14),
        (-half * 0.55, eave + rise * 0.55 + 0.14),
        (-0.28, high + 0.02),
        (0.0, high + 0.14),
        (0.28, high + 0.02),
        (half * 0.55, eave + rise * 0.55 + 0.14),
        (half + 0.06, eave + 0.14),
        (half + 0.2, eave - 0.12),
    ];
    let (front, back) = (d * 0.5 + 0.22, -d * 0.5 - 0.1);
    let along = (d / 0.6).ceil() as usize;
    let holed = |i: usize, j: usize| {
        let k = seed as i32;
        ruin && (1..4).contains(&(i.wrapping_sub((k % 2) as usize * 3)))
            && (along / 4..along * 3 / 4).contains(&j)
    };
    let point = |i: usize, j: usize| {
        let (x, y) = profile[i];
        let z = front + (back - front) * j as f32 / along as f32;
        let calm = if j == 0 || j == along || i == 0 || i == 8 {
            0.3
        } else {
            1.0
        };
        let lump = noise(x * 1.6 + seed, z * 1.6);
        let sag = if ruin { 0.18 } else { 0.04 } * (PI * j as f32 / along as f32).sin();
        let tint =
            1.0 + 0.22 * noise(x * 0.9 + seed * 3.0, z * 0.9) + 0.1 * noise(x * 3.0, z * 3.0);
        // Yellowed where the sods are thin.
        let thin = (noise(x * 1.1 - seed, z * 0.8 + seed) * 2.0 - 0.5).clamp(0.0, 1.0);
        (
            Vec3::new(x, y + 0.08 * lump * calm - sag, z),
            Vec3::splat(tint).lerp(Vec3::new(1.55, 1.2, 0.95) * tint, thin),
        )
    };
    s.sheet((profile.len() - 1, along), TURF, point, holed);
    // The cut edge of the sods, over boards, at both ends.
    for (z_end, way) in [(0, 1.0f32), (along, -1.0)] {
        for i in 0..profile.len() - 1 {
            let (a, b) = (point(i, z_end).0, point(i + 1, z_end).0);
            let under = Vec3::Y * 0.2;
            let face = if way > 0.0 {
                [a - under, b - under, b, a]
            } else {
                [b - under, a - under, a, b]
            };
            s.face(face, SOD);
            let z = Vec3::Z * 0.03 * way;
            if i > 0 && i < 7 {
                s.beam(
                    a - under + z,
                    b - under + z,
                    0.12,
                    0.05,
                    Vec3::Z,
                    DRIFTWOOD.shade(0.75),
                );
            }
        }
    }
    if ruin {
        let floor = eave - 0.3;
        s.face(
            [
                Vec3::new(-half, floor, front - 0.3),
                Vec3::new(half, floor, front - 0.3),
                Vec3::new(half, floor, back + 0.1),
                Vec3::new(-half, floor, back + 0.1),
            ],
            ATTIC,
        );
        for k in 0..5 {
            let z = front - d * (k as f32 + 0.5) / 5.0;
            for side in [-1.0, 1.0] {
                s.beam(
                    Vec3::new(side * half, eave, z),
                    Vec3::new(0.0, high - 0.05, z),
                    0.09,
                    0.09,
                    Vec3::Z,
                    DRIFTWOOD.shade(0.55),
                );
            }
        }
    }
    // Grass that has taken root and grown long.
    let n = (w * d * 1.1) as i32;
    for k in 0..n {
        let r = |m| hash(k + seed as i32 * 31, m);
        let i = 1 + (r(1) * 6.0) as usize;
        let j = (r(2) * along as f32) as usize;
        if holed(i, j) || holed(i.saturating_sub(1), j) {
            continue;
        }
        let at = point(i, j).0.lerp(point(i + 1, j + 1).0, r(3));
        props::tuft(
            s,
            at - Vec3::Y * 0.05,
            0.18 + 0.2 * r(4),
            0.12,
            5,
            0.018,
            TUFT,
            k,
        );
    }
}

/// A bank of stone and sods against a wall from `a` to `b`, sloping down
/// outwards from `high`.
pub(super) fn bank(s: &mut Shell, a: Vec3, b: Vec3, high: f32, seed: f32) {
    let along = b - a;
    let long = along.length();
    let out = Vec3::Y.cross(along / long).normalize_or(Vec3::X) * -1.0;
    let n = (long / 0.7).ceil() as usize;
    let profile = [
        (BANK_M, -0.35),
        (BANK_M * 0.82, 0.25),
        (BANK_M * 0.68, 0.55),
        (BANK_M * 0.45, high * 0.78),
        (0.0, high + 0.06),
    ];
    let point = |i: usize, j: usize| {
        let t = i as f32 / n as f32;
        let (o, y) = profile[j];
        let lump = noise(t * long * 1.4 + seed, y * 2.0);
        let ends = if i == 0 || i == n { 0.0 } else { 0.12 * lump };
        let p = a + along * t + out * (o + ends * (1.0 - j as f32 / 5.0)) + Vec3::Y * y;
        (p, Vec3::splat(0.95 + 0.2 * noise(t * long + seed, y * 3.0)))
    };
    s.sheet((n, 2), STONE, point, |_, _| false);
    s.sheet((n, 2), TURF, |i, j| point(i, j + 2), |_, _| false);
    for (i, way) in [(0, -1.0f32), (n, 1.0)] {
        let p: [Vec3; 5] = std::array::from_fn(|j| point(i, j).0);
        let inner = p[0] - out * BANK_M;
        for j in 0..4 {
            let low = inner.with_y(p[j].y);
            let up = inner.with_y(p[j + 1].y);
            let face = if way > 0.0 {
                [p[j], low, up, p[j + 1]]
            } else {
                [low, p[j], p[j + 1], up]
            };
            s.face(face, if j < 2 { STONE } else { SOD });
        }
    }
    // Big stones at the foot.
    let mut k = 0;
    let mut t = 0.4;
    while t < long - 0.3 {
        let r = |m| hash(k + seed as i32 * 13, m);
        let at = a + along * (t / long) + out * (BANK_M * 0.85);
        rock(
            s,
            at + Vec3::Y * 0.08,
            Vec3::new(0.4 + 0.3 * r(1), 0.3 + 0.25 * r(2), 0.35 + 0.25 * r(3)),
            Quat::from_euler(EulerRot::YXZ, r(4) * TAU, 0.3 * r(5), 0.3 * r(6)),
            BOULDER.shade(0.75 + 0.45 * r(7)),
            k * 7 + seed as i32,
        );
        t += 0.55 + 0.3 * r(8);
        k += 1;
    }
}

/// A small window set on the plank front: dark frame, four panes.
fn window(body: &mut Shell, glass: &mut Shell, w: &Wall, u: f32, v: f32, pane: usize, ruin: bool) {
    let (wide, tall) = (0.55, 0.5);
    let p = |u, v| w.at(u, v, -0.055);
    let (l, r, lo, hi) = (u - wide * 0.5, u + wide * 0.5, v, v + tall);
    wall::pane(glass, [p(l, lo), p(r, lo), p(r, hi), p(l, hi)], pane);
    let mut bar = |c: [f32; 2], size: [f32; 2], proud: f32| {
        w.slab(body, c, Vec3::new(size[0], size[1], 0.05), proud, FRAME);
    };
    for x in [l, r] {
        bar([x, v + tall * 0.5], [0.09, tall + 0.09], 0.1);
    }
    for y in [lo, hi] {
        bar([u, y], [wide + 0.09, 0.09], 0.1);
    }
    bar([u, v + tall * 0.5], [0.035, tall], 0.085);
    bar([u, v + tall * 0.5], [wide, 0.035], 0.085);
    if ruin {
        for k in 0..2 {
            let y = v + 0.12 + 0.25 * k as f32;
            body.beam(
                w.at(l - 0.1, y - 0.06, -0.14),
                w.at(r + 0.1, y + 0.06, -0.14),
                0.13,
                0.03,
                w.out,
                DRIFTWOOD.shade(0.6),
            );
        }
    }
}

/// A low plank door with its frame and a flat stone before it.
fn door(body: &mut Shell, w: &Wall, u: f32, wide: f32, high: f32, paint: Surf, ruin: bool) {
    if ruin {
        let p = |u, v| w.at(u, v, -0.05);
        body.face(
            [
                p(u - wide * 0.5, 0.0),
                p(u + wide * 0.5, 0.0),
                p(u + wide * 0.5, high),
                p(u - wide * 0.5, high),
            ],
            ATTIC.shade(0.4),
        );
        body.beam(
            w.at(u - wide * 0.4, 0.0, -0.5),
            w.at(u + wide * 0.3, high * 0.8, -0.1),
            0.3,
            0.05,
            w.out,
            DRIFTWOOD.shade(0.55),
        );
    } else {
        let n = 5;
        for k in 0..n {
            let each = wide / n as f32;
            let at = u - wide * 0.5 + each * (k as f32 + 0.5);
            let size = Vec3::new(each - 0.012, high, 0.05);
            w.slab(
                body,
                [at, high * 0.5 + 0.03],
                size,
                0.08,
                paint.shade(0.8 + 0.35 * hash(k, 11)),
            );
        }
        for v in [0.35, high - 0.3] {
            w.slab(
                body,
                [u - 0.04, v],
                Vec3::new(wide * 0.85, 0.06, 0.02),
                0.11,
                IRON,
            );
        }
    }
    for x in [u - wide * 0.5 - 0.06, u + wide * 0.5 + 0.06] {
        w.slab(
            body,
            [x, high * 0.5],
            Vec3::new(0.13, high + 0.1, 0.1),
            0.12,
            FRAME.shade(0.55),
        );
    }
    w.slab(
        body,
        [u, high + 0.12],
        Vec3::new(wide + 0.36, 0.18, 0.12),
        0.13,
        FRAME.shade(0.55),
    );
    w.slab(
        body,
        [u, -0.42],
        Vec3::new(wide + 0.5, 0.9, 0.75),
        0.75,
        BOULDER,
    );
}

/// A rough stone: a box with every corner knocked about.
pub(super) fn rock(s: &mut Shell, at: Vec3, size: Vec3, turn: Quat, surf: Surf, seed: i32) {
    let c: [Vec3; 8] = std::array::from_fn(|i| {
        let side = |bit: usize| if i & bit == 0 { -0.5 } else { 0.5 };
        let own = |n: i32| 0.55 + 0.75 * hash(seed * 11 + i as i32, n);
        let corner = Vec3::new(side(1) * own(1), side(2) * own(2), side(4) * own(3));
        at + turn * (corner * size)
    });
    for [a, b, d, e] in [
        [4, 5, 7, 6],
        [1, 0, 2, 3],
        [5, 1, 3, 7],
        [0, 4, 6, 2],
        [6, 7, 3, 2],
    ] {
        s.face([c[a], c[b], c[d], c[e]], surf);
    }
}

/// Upright planks on a gable, their tops cut to the slope of the roof.
fn planks(s: &mut Shell, w: &Wall, v0: f32, top: impl Fn(f32) -> f32, surf: Surf) {
    let n = (w.length / 0.24).round() as i32;
    let each = w.length / n as f32;
    for k in 0..n {
        let (a, b) = (each * k as f32 + 0.009, each * (k + 1) as f32 - 0.009);
        let proud = -0.02 - 0.015 * hash(k, 23);
        let own = surf.shade(0.72 + 0.55 * hash(k, 17 + (w.foot.x * 3.0) as i32));
        let p = |u, v| w.at(u, v, proud);
        s.face([p(a, v0), p(b, v0), p(b, top(b)), p(a, top(a))], own);
    }
}

/// The plank front of a unit on its footing of stones.
fn front(body: &mut Shell, unit: &Unit, surf: Surf) {
    let w = unit.face();
    planks(body, &w, 0.3, |u| unit.gable(u), surf);
    // Dark behind the gaps.
    let p = |u, v| w.at(u, v, 0.02);
    body.face(
        [
            p(0.0, 0.0),
            p(unit.w, 0.0),
            p(unit.w, unit.eave),
            p(0.0, unit.eave),
        ],
        ATTIC,
    );
    body.face(
        [
            p(0.0, unit.eave),
            p(unit.w, unit.eave),
            p(unit.w * 0.5, unit.gable(unit.w * 0.5)),
        ],
        ATTIC,
    );
    let mut u = 0.0;
    let mut k = 0;
    while u < unit.w - 0.1 {
        let long = (0.45 + 0.35 * hash(k, (unit.x * 7.0) as i32)).min(unit.w - u);
        w.slab(
            body,
            [u + long * 0.5, 0.06],
            Vec3::new(long - 0.03, 0.46 + 0.1 * hash(k, 2), 0.25),
            0.11,
            BOULDER.shade(0.75 + 0.45 * hash(k, 3)),
        );
        u += long;
        k += 1;
    }
}

/// The turf-and-stone back of a unit.
fn back(body: &mut Shell, unit: &Unit) {
    let z = unit.z - unit.d * 0.5;
    let (l, r) = (unit.x - unit.w * 0.5, unit.x + unit.w * 0.5);
    body.face(
        [
            Vec3::new(r, unit.eave, z),
            Vec3::new(l, unit.eave, z),
            Vec3::new(unit.x, unit.eave + unit.rise(), z),
        ],
        SOD.shade(1.5),
    );
    bank(
        body,
        Vec3::new(r, 0.0, z),
        Vec3::new(l, 0.0, z),
        unit.eave,
        unit.x * 3.0 + 7.0,
    );
}

/// The units of a house: two, and a third for a large family.
fn units(shape: Shape) -> Vec<Unit> {
    let [w, d, ..] = shape.measures();
    let d = d - 0.2;
    let split = [0.56, 0.5, 0.44][shape.variant % 3];
    let (left, right) = (w * split, w * (1.0 - split));
    let eave = EAVE_M + 0.07 * (shape.variant % 4) as f32;
    let mut units = vec![
        Unit {
            x: -w * 0.5 + left * 0.5,
            z: 0.0,
            w: left,
            d,
            eave,
        },
        Unit {
            x: w * 0.5 - right * 0.5,
            z: -0.25 * f32::from(u8::from(shape.variant.is_multiple_of(2))),
            w: right,
            d,
            eave: eave - 0.1,
        },
    ];
    if shape.size.unwrap_or(0) >= 1 {
        units.push(Unit {
            x: w * 0.5 + 1.45,
            z: -0.7,
            w: 2.9,
            d: d - 1.4,
            eave: eave - 0.25,
        });
    }
    units
}

fn door_unit(shape: Shape) -> usize {
    shape.variant / 2 % 2
}

fn vent(shape: Shape) -> Vec3 {
    let units = units(shape);
    let u = &units[door_unit(shape)];
    Vec3::new(u.x, u.eave + u.rise() + 0.15, u.z - u.d * 0.18)
}

pub fn smoke(shape: Shape) -> Vec3 {
    vent(shape) + Vec3::Y * 0.55
}

pub fn lamp(shape: Shape) -> Vec3 {
    let units = units(shape);
    let u = &units[1 - door_unit(shape)];
    Vec3::new(u.x, 1.2, u.front() + 0.45)
}

/// The shed dug in behind, for the largest households.
fn shed(body: &mut Shell, shape: Shape) {
    let [w, d, ..] = shape.measures();
    let (x0, x1) = (-w * 0.5 + 0.4, -w * 0.5 + 3.3);
    let (near, far) = (-d * 0.5 + 0.1, -d * 0.5 - 2.0);
    bank(
        body,
        Vec3::new(x1, 0.0, far),
        Vec3::new(x0, 0.0, far),
        0.9,
        3.0,
    );
    for x in [x0, x1] {
        body.block(
            Vec3::new(x - 0.12, -0.3, far),
            Vec3::new(x + 0.12, 0.95, near),
            STONE,
        );
    }
    body.sheet(
        (4, 4),
        TURF,
        |i, j| {
            let x = x0 - 0.2 + (x1 - x0 + 0.4) * i as f32 / 4.0;
            let t = j as f32 / 4.0;
            let z = near + (far - 0.15 - near) * t;
            let lump = 0.07 * noise(x * 2.0, z * 2.0);
            (
                Vec3::new(x, 1.45 - 0.55 * t + lump, z),
                Vec3::splat(1.0 + 2.0 * lump),
            )
        },
        |_, _| false,
    );
}

pub fn house(shape: Shape) -> House {
    let (mut near, mut glass) = (Shell::default(), Shell::default());
    let ruin = !shape.lived();
    let surf = boards(shape);
    let units = units(shape);
    let mut pane = shape.variant;
    let chosen = door_unit(shape);
    for (i, unit) in units.iter().enumerate() {
        front(&mut near, unit, surf.shade(if i == 2 { 0.8 } else { 1.0 }));
        back(&mut near, unit);
        let w = unit.face();
        let mid = unit.w * 0.5;
        pane += 3;
        if i == chosen {
            let paint = Surf::new(Scan::Planks, 1.3, BOARDS[(shape.variant + 2) % 4]);
            door(&mut near, &w, mid, 0.85, DOOR_M, paint.shade(0.7), ruin);
            if mid > 1.6 {
                window(&mut near, &mut glass, &w, mid - 1.05, 0.75, pane, ruin);
            }
        } else {
            window(&mut near, &mut glass, &w, mid, 0.8, pane, ruin);
        }
        // A light in the gable.
        if i != chosen && i < 2 && unit.gable(mid) > 2.45 {
            pane += 3;
            window(&mut near, &mut glass, &w, mid, 1.65, pane, ruin);
        }
        let mut roof = Shell::default();
        turf_roof(
            &mut roof,
            unit.w,
            unit.d,
            unit.eave,
            ruin,
            (shape.variant * 3 + i) as f32,
        );
        near.place(&roof, Transform::from_xyz(unit.x, 0.0, unit.z));
        near.block(
            Vec3::new(unit.x - unit.w * 0.5, -SINK_M, unit.z - unit.d * 0.5),
            Vec3::new(unit.x + unit.w * 0.5, -0.3, unit.z + unit.d * 0.5),
            STONE.shade(0.5),
        );
    }
    let (first, last) = (units[0], units[units.len() - 1]);
    let left = first.x - first.w * 0.5;
    bank(
        &mut near,
        Vec3::new(left, 0.0, first.z - first.d * 0.5),
        Vec3::new(left, 0.0, first.front()),
        first.eave,
        1.0,
    );
    let right = last.x + last.w * 0.5;
    bank(
        &mut near,
        Vec3::new(right, 0.0, last.front()),
        Vec3::new(right, 0.0, last.z - last.d * 0.5),
        last.eave,
        2.0,
    );
    if shape.size.unwrap_or(0) >= 2 {
        shed(&mut near, shape);
    }
    let top = vent(shape);
    if !ruin {
        for side in [-0.2, 0.2] {
            near.block(
                top + Vec3::new(side - 0.04, -0.35, -0.22),
                top + Vec3::new(side + 0.04, 0.35, 0.22),
                TAR,
            );
        }
        near.block(
            top + Vec3::new(-0.3, 0.35, -0.3),
            top + Vec3::new(0.3, 0.42, 0.3),
            DRIFTWOOD,
        );
    }
    let mut far = Shell::default();
    for unit in &units {
        far_unit(&mut far, unit, surf);
    }
    House { near, far, glass }
}

fn far_unit(shell: &mut Shell, unit: &Unit, surf: Surf) {
    let (l, r) = (unit.x - unit.w * 0.5, unit.x + unit.w * 0.5);
    let (f, b) = (unit.front(), unit.z - unit.d * 0.5);
    let w = unit.face();
    let mid = unit.w * 0.5;
    shell.face(
        [
            w.at(0.0, -0.3, 0.0),
            w.at(unit.w, -0.3, 0.0),
            w.at(unit.w, unit.eave, 0.0),
            w.at(0.0, unit.eave, 0.0),
        ],
        surf,
    );
    shell.face(
        [
            w.at(0.0, unit.eave, 0.0),
            w.at(unit.w, unit.eave, 0.0),
            w.at(mid, unit.gable(mid), 0.0),
        ],
        surf,
    );
    let p = |u, v| w.at(u, v, -0.03);
    shell.face(
        [
            p(mid - 0.4, 0.0),
            p(mid + 0.4, 0.0),
            p(mid + 0.4, 1.4),
            p(mid - 0.4, 1.4),
        ],
        ATTIC,
    );
    let high = unit.eave + unit.rise() + 0.1;
    for (side, x) in [(-1.0, l), (1.0, r)] {
        let ridge = |z| Vec3::new(unit.x, high, z);
        let eave = |z| Vec3::new(x + side * 0.15, unit.eave - 0.05, z);
        let foot = |z| Vec3::new(x + side * BANK_M, -0.2, z);
        let (a, c) = if side > 0.0 { (f, b) } else { (b, f) };
        shell.face([eave(a), eave(c), ridge(c), ridge(a)], TURF);
        shell.face([foot(a), foot(c), eave(c), eave(a)], STONE);
    }
    shell.face(
        [
            Vec3::new(r, -0.2, b - BANK_M),
            Vec3::new(l, -0.2, b - BANK_M),
            Vec3::new(l, unit.eave, b),
            Vec3::new(r, unit.eave, b),
        ],
        TURF.shade(0.8),
    );
    shell.face(
        [
            Vec3::new(r, unit.eave, b),
            Vec3::new(l, unit.eave, b),
            Vec3::new(unit.x, high - 0.1, b),
        ],
        TURF.shade(0.7),
    );
}

// ---- what the village holds in common --------------------------------------

/// The long barn by the store: two wide turf gables and great plank doors.
pub fn boathouse() -> Shell {
    let mut s = Shell::default();
    let surf = Surf::new(Scan::Planks, 2.0, BOARDS[3]);
    for (i, x) in [-2.7f32, 2.7].into_iter().enumerate() {
        let unit = Unit {
            x,
            z: 0.0,
            w: 5.4,
            d: 6.8,
            eave: 2.1,
        };
        front(&mut s, &unit, surf.shade(if i == 0 { 1.0 } else { 0.85 }));
        back(&mut s, &unit);
        let w = unit.face();
        door(&mut s, &w, unit.w * 0.5, 2.4, 2.35, surf.shade(0.7), false);
        let mut roof = Shell::default();
        turf_roof(&mut roof, unit.w, unit.d, unit.eave, false, 11.0 + i as f32);
        s.place(&roof, Transform::from_xyz(x, 0.0, 0.0));
        s.block(
            Vec3::new(x - 2.7, -SINK_M, -3.4),
            Vec3::new(x + 2.7, -0.3, 3.4),
            STONE.shade(0.5),
        );
    }
    for (x, way) in [(-5.4, 1.0f32), (5.4, -1.0)] {
        bank(
            &mut s,
            Vec3::new(x, 0.0, -3.4 * way),
            Vec3::new(x, 0.0, 3.4 * way),
            2.1,
            x,
        );
    }
    for (x, z) in [(-4.7, 4.3), (4.4, 4.4)] {
        props::barrel(&mut s, Vec3::new(x, -0.05, z));
    }
    s
}

/// The store: a hut on short legs with a flat stone on each, its planks set
/// apart so that the air, and the eye, get in.
pub fn loft() -> Shell {
    let mut s = Shell::default();
    let (x, z) = (CRIB_HALF.x, CRIB_HALF.y);
    let top = BIN.base + BIN.height;
    for px in [-x + 0.3, 0.0, x - 0.3] {
        for pz in [-z + 0.3, z - 0.3] {
            props::log(
                &mut s,
                Vec3::new(px, -0.6, pz),
                Vec3::new(px, BIN.base - 0.4, pz),
                0.19,
            );
            s.cuboid(
                Vec3::new(px, BIN.base - 0.33, pz),
                Vec3::new(0.72, 0.13, 0.66),
                Quat::from_rotation_y(px + pz),
                BOULDER,
            );
        }
    }
    s.block(
        Vec3::new(-x, BIN.base - 0.26, -z),
        Vec3::new(x, BIN.base - 0.02, z),
        TAR.shade(1.6),
    );
    for px in [-x, 0.0, x] {
        for pz in [-z, z] {
            s.block(
                Vec3::new(px - 0.11, BIN.base - 0.1, pz - 0.11),
                Vec3::new(px + 0.11, top + 0.25, pz + 0.11),
                TAR.shade(1.5),
            );
        }
    }
    let slats = 12;
    let wood = Surf::new(Scan::Planks, 2.0, BOARDS[2]);
    for k in 1..=slats {
        let y = BIN.base + BIN.height * k as f32 / (slats as f32 + 0.6);
        for (a, b, out) in [
            (Vec3::new(-x, y, z), Vec3::new(x, y, z), Vec3::Z),
            (Vec3::new(-x, y, -z), Vec3::new(x, y, -z), Vec3::NEG_Z),
            (Vec3::new(x, y, -z), Vec3::new(x, y, z), Vec3::X),
            (Vec3::new(-x, y, -z), Vec3::new(-x, y, z), Vec3::NEG_X),
        ] {
            let wobble = Vec3::Y * 0.03 * (hash(k, out.x as i32 + 5) - 0.5);
            let shade = 0.8 + 0.4 * hash(k, (out.z * 3.0) as i32);
            s.beam(
                a + out * 0.09 + wobble,
                b + out * 0.09 - wobble,
                0.15,
                0.04,
                out,
                wood.shade(shade),
            );
        }
    }
    for quarter in 1..=4 {
        let y = BIN.base + BIN.height * quarter as f32 / 4.0;
        for px in [-x, x] {
            for pz in [-z, z] {
                s.block(
                    Vec3::new(px - 0.18, y - 0.07, pz - 0.18),
                    Vec3::new(px + 0.18, y + 0.07, pz + 0.18),
                    FRAME.shade(1.2),
                );
            }
        }
    }
    let unit = Unit {
        x: 0.0,
        z: 0.0,
        w: 2.0 * x,
        d: 2.0 * z,
        eave: top + 0.2,
    };
    let w = unit.face();
    let slope = |u: f32| unit.gable(u);
    planks(&mut s, &w, top + 0.1, slope, wood.shade(0.8));
    let behind = Wall::around(2.0 * x, 2.0 * z)[2];
    planks(&mut s, &behind, top + 0.1, slope, wood.shade(0.7));
    let mut roof = Shell::default();
    turf_roof(&mut roof, unit.w, unit.d, unit.eave, false, 23.0);
    s.place(&roof, Transform::default());
    props::log(
        &mut s,
        Vec3::new(1.4, -0.1, z + 1.0),
        Vec3::new(1.4, BIN.base + 0.3, z + 0.15),
        0.15,
    );
    s
}

/// Stone and sod walls, a plank front, a turf roof.
pub fn workshop(kind: usize) -> Shell {
    let mut s = Shell::default();
    let (w, d, high) = (works::SHOP.0, works::SHOP.1, works::SHOP.2 - 0.2);
    let walls = Wall::around(w, d);
    for i in [1, 2, 3] {
        let side = &walls[i];
        wall::surface(
            &mut s,
            side,
            [-0.2, high],
            &[],
            STONE,
            0.05,
            Age {
                bumps: 0.09,
                seed: i as f32,
            },
        );
        let inner = |u, v| side.at(u, v, 0.3);
        s.face(
            [
                inner(side.length, -0.2),
                inner(0.0, -0.2),
                inner(0.0, high),
                inner(side.length, high),
            ],
            ATTIC.shade(1.6),
        );
    }
    bank(
        &mut s,
        Vec3::new(w * 0.5, 0.0, -d * 0.5),
        Vec3::new(-w * 0.5, 0.0, -d * 0.5),
        1.4,
        4.0 + kind as f32,
    );
    for k in 0..4 {
        let x = -w * 0.5 + 0.12 + (w - 0.24) * k as f32 / 3.0;
        props::log(
            &mut s,
            Vec3::new(x, -0.3, d * 0.5 - 0.1),
            Vec3::new(x, high, d * 0.5 - 0.1),
            0.14,
        );
    }
    props::log(
        &mut s,
        Vec3::new(-w * 0.5, high, d * 0.5 - 0.1),
        Vec3::new(w * 0.5, high, d * 0.5 - 0.1),
        0.13,
    );
    let rise = d * 0.5 * PITCH.to_radians().tan();
    for i in [1, 3] {
        works::boarding(
            &mut s,
            &walls[i],
            high,
            |u| high + rise * (1.0 - (u / d * 2.0 - 1.0).abs()),
            Surf::new(Scan::Planks, 2.0, BOARDS[kind * 3]),
        );
    }
    let mut roof = Shell::default();
    turf_roof(&mut roof, d, w - 0.1, high, false, 31.0 + kind as f32);
    s.place(
        &roof,
        Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2)),
    );
    works::fittings(&mut s, kind, WORKSHOP_SMOKE, STONE, BOULDER);
    s
}

/// A stone-lined well under a windlass, half covered by boards.
pub fn well() -> Shell {
    let mut s = Shell::default();
    let ring = [
        (1.15, -0.5),
        (1.14, 0.45),
        (1.05, 0.68),
        (0.82, 0.66),
        (0.8, 0.3),
    ];
    s.lathe(Vec3::ZERO, &ring, 14, STONE);
    s.lathe(Vec3::ZERO, &[(0.82, 0.32), (0.0, 0.321)], 14, WATER);
    s.lathe(
        Vec3::ZERO,
        &[(2.1, -0.2), (1.95, 0.05), (1.14, 0.08)],
        15,
        BOULDER,
    );
    for k in 0..4 {
        let z = -0.78 + 0.22 * k as f32;
        let half = (1.0 - z * z).max(0.1).sqrt();
        s.block(
            Vec3::new(-half, 0.7, z),
            Vec3::new(half, 0.76, z + 0.2),
            DRIFTWOOD.shade(0.8),
        );
    }
    for x in [-1.3, 1.3] {
        for z in [-0.35, 0.35] {
            s.beam(
                Vec3::new(x, -0.2, z),
                Vec3::new(x, 1.7, 0.0),
                0.12,
                0.12,
                Vec3::Z,
                DRIFTWOOD.shade(0.7),
            );
        }
    }
    props::log(
        &mut s,
        Vec3::new(-1.4, 1.62, 0.0),
        Vec3::new(1.4, 1.62, 0.0),
        0.1,
    );
    s.beam(
        Vec3::new(1.45, 1.62, 0.0),
        Vec3::new(1.55, 1.3, 0.15),
        0.05,
        0.05,
        Vec3::X,
        IRON,
    );
    s.beam(
        Vec3::new(0.2, 1.55, 0.1),
        Vec3::new(0.2, 1.1, 0.3),
        0.025,
        0.025,
        Vec3::Z,
        FRAME.shade(0.5),
    );
    let bucket = Vec3::new(0.2, 0.78, 0.3);
    s.lathe(
        bucket,
        &[(0.13, 0.0), (0.18, 0.3), (0.15, 0.3), (0.11, 0.05)],
        9,
        DRIFTWOOD,
    );
    s
}

// ---- the yard ---------------------------------------------------------------

/// A panel of dry-stone wall along x: rounded field stones, small on top.
pub fn stone_wall(s: &mut Shell, broken: bool) {
    let half = props::PANEL_M * 0.5;
    for (row, (y, tall, deep)) in [(0.1, 0.4, 0.55), (0.44, 0.34, 0.44), (0.72, 0.26, 0.34)]
        .into_iter()
        .enumerate()
    {
        let mut x = -half + 0.14 * row as f32;
        let mut k = 0;
        while x < half - 0.1 {
            let r = |m| hash(row as i32 * 19 + k, m);
            let long = (0.24 + 0.42 * r(1) * r(1) + 0.08).min(half - x + 0.08);
            let fallen = broken && row > 0 && r(2) > 0.35;
            let at = Vec3::new(x + long * 0.5, y + 0.08 * (r(3) - 0.5), 0.07 * (r(4) - 0.5));
            let size = Vec3::new(
                long * 1.12,
                tall * (0.8 + 0.6 * r(5)),
                deep * (0.75 + 0.45 * r(6)),
            );
            let turn = Quat::from_euler(
                EulerRot::YXZ,
                0.5 * (r(7) - 0.5),
                0.3 * (r(8) - 0.5),
                0.5 * (r(9) - 0.5),
            );
            let surf = BOULDER.shade(0.62 + 0.62 * r(10));
            let seed = row as i32 * 31 + k;
            if !fallen {
                rock(s, at, size, turn, surf, seed);
            } else if r(11) < 0.4 {
                let at = Vec3::new(x, 0.02, 0.4 + 0.3 * r(3));
                rock(
                    s,
                    at,
                    Vec3::new(0.36, 0.26, 0.32),
                    Quat::from_rotation_y(r(7) * TAU),
                    surf,
                    seed,
                );
            }
            x += long;
            k += 1;
        }
    }
}

/// Split cod tied by the tails over poles, out of reach of dogs.
pub fn fish_rack(s: &mut Shell) {
    for x in [-1.4, 0.0, 1.4] {
        for side in [-1.0f32, 1.0] {
            s.beam(
                Vec3::new(x, -0.2, side * 0.75),
                Vec3::new(x, 2.2, -side * 0.07),
                0.09,
                0.09,
                Vec3::X,
                DRIFTWOOD.shade(0.65),
            );
        }
    }
    let poles = [(2.08, 0.0), (1.55, 0.2), (1.55, -0.2)];
    for (n, (y, z)) in poles.into_iter().enumerate() {
        props::log(s, Vec3::new(-1.6, y, z), Vec3::new(1.6, y, z), 0.045);
        for k in 0..13 {
            let r = |m| hash(n as i32 * 41 + k, m);
            if r(1) < 0.12 {
                continue;
            }
            let at = Vec3::new(-1.35 + 0.22 * k as f32 + 0.05 * r(2), y - 0.03, z);
            let long = 0.36 + 0.14 * r(3);
            let turn = Quat::from_rotation_y(0.7 * (r(4) - 0.5));
            for tail in [-1.0f32, 1.0] {
                let side = turn * Vec3::X * 0.065;
                let belly = at - Vec3::Y * long * 0.55 + turn * Vec3::Z * tail * 0.07;
                let tip = at - Vec3::Y * long + turn * Vec3::Z * tail * 0.04;
                s.leaf(
                    [at, belly - side, tip, belly + side],
                    FISH.shade(0.7 + 0.5 * r(5)),
                );
            }
        }
    }
}

/// A small boat hauled up and turned over on two stones.
pub fn boat(s: &mut Shell) {
    const LONG: f32 = 2.0;
    let wood = TAR.shade(1.25);
    let (nu, nv) = (10, 6);
    let point = |i: usize, j: usize| {
        let t = i as f32 / nu as f32 * 2.0 - 1.0;
        let a = j as f32 / nv as f32 * PI;
        let wide = 0.68 * (1.0 - t * t * t * t).max(0.0) + 0.02;
        let deep = 0.55 - 0.08 * t * t;
        // Clinker planks: every strake laps the next.
        let lap = if j % 2 == 1 { 1.06 } else { 1.0 };
        let p = Vec3::new(
            t * LONG,
            0.14 + a.sin() * deep * lap + 0.12 * t * t,
            a.cos() * wide * lap,
        );
        (p, Vec3::splat(0.8 + 0.3 * hash(j as i32, 77)))
    };
    s.sheet((nu, nv), wood, point, |_, _| false);
    for i in 0..nu {
        let (a, b) = (point(i, nv / 2).0, point(i + 1, nv / 2).0);
        s.beam(a, b, 0.07, 0.09, Vec3::Y, DRIFTWOOD.shade(0.6));
    }
    for x in [-1.2, 1.2] {
        s.cuboid(
            Vec3::new(x, 0.02, 0.0),
            Vec3::new(0.3, 0.3, 1.0),
            Quat::from_rotation_y(0.2 * x),
            BOULDER,
        );
    }
    s.beam(
        Vec3::new(-1.5, 0.08, 0.85),
        Vec3::new(1.3, 0.12, 0.9),
        0.07,
        0.04,
        Vec3::Y,
        DRIFTWOOD,
    );
}

/// Cut peat set up to dry: the fuel of a land with few trees.
pub fn peat_stack(s: &mut Shell) {
    for row in 0..5 {
        let n = 8 - row;
        for k in 0..n {
            let r = |m| hash(row * 13 + k, m);
            let x = (k as f32 - (n - 1) as f32 * 0.5) * 0.24;
            for z in [-0.2, 0.22] {
                s.cuboid(
                    Vec3::new(x, 0.07 + 0.14 * row as f32, z + 0.05 * (r(1) - 0.5)),
                    Vec3::new(0.22, 0.13, 0.4),
                    Quat::from_rotation_y(0.25 * (r(2) - 0.5)),
                    PEAT.shade(0.7 + 0.6 * r(3)),
                );
            }
        }
    }
}

/// Walled with stones; fish to dry, a boat, peat against the winter.
pub fn yard(shape: Shape, plot: usize) -> Vec<Item> {
    let [w, d, ..] = shape.measures();
    let (hw, hd) = (w * 0.5, d * 0.5);
    let roll = |n: i32| hash(plot as i32, n + 100);
    let lived = shape.lived();
    let mut items = Vec::new();
    let wall = if lived {
        Prop::StoneWall
    } else {
        Prop::BrokenStoneWall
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
        for k in 0..22 {
            let (a, b) = (roll(500 + k), roll(540 + k));
            let (x, z) = match k % 3 {
                0 => ((a - 0.5) * w, hd + 0.5 + b * 0.5),
                1 => ((a - 0.5) * w, -hd - 1.0 - b),
                _ => ((a - 0.5) * (w + 6.0), -hd - 2.0 - b * 2.5),
            };
            put(Prop::Weeds, x, z, a * 6.3);
        }
        return items;
    }
    let size = shape.size.unwrap_or(0);
    if roll(1) < 0.75 {
        put(
            Prop::FishRack,
            if roll(2) < 0.5 { -1.8 } else { 1.8 },
            -hd - 3.3,
            (roll(3) - 0.5) * 0.4,
        );
    }
    if roll(4) < 0.45 {
        put(
            Prop::Boat,
            -hw - 2.5,
            0.2,
            FRAC_PI_2 + (roll(5) - 0.5) * 0.5,
        );
    }
    put(
        Prop::PeatStack,
        if size >= 2 { 1.6 } else { -0.6 },
        -hd - 1.6,
        (roll(6) - 0.5) * 0.2,
    );
    let corner = if roll(7) < 0.5 { -1.0 } else { 1.0 };
    put(Prop::Barrel, corner * (hw - 0.3), hd + 0.6, roll(8) * 6.3);
    if roll(9) < 0.35 {
        put(Prop::Bench, -corner * (hw * 0.6), hd + 0.62, 0.0);
    }
    if roll(10) < 0.4 {
        put(Prop::ChoppingBlock, 2.6, -hd - 1.6, roll(11) * 6.3);
    }
    if size == 0 && roll(12) < 0.5 {
        put(Prop::Sacks, hw + 1.6, -1.0, roll(13) * 6.3);
    }
    items
}
