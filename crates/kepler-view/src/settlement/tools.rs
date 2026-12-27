//! The things of a yard that tell who lives there: the garden through the year,
//! washing, dung, and the tools of each trade. One mesh each, shared by every
//! yard; see [`super::yard`] for who has what.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use kepler_sim::Homeland;

use super::mesh::{Shell, Surf, hash, noise};
use super::props::{self, PANEL_M, SHAFT_M, WHEEL_M, log, tuft};
use super::yard::BED_M;
use crate::scans::Scan;

const POLE: Surf = Surf::new(Scan::Planks, 1.6, [1.7, 1.5, 1.2]);
const GREY: Surf = Surf::new(Scan::Planks, 1.6, [1.75, 1.7, 1.6]);
const IRON: Surf = Surf::new(Scan::Planks, 1.0, [0.3, 0.27, 0.26]);
const SOIL: Surf = Surf::new(Scan::Chips, 1.2, [0.52, 0.64, 0.86]);
const DUNG: Surf = Surf::new(Scan::Chips, 0.8, [0.40, 0.48, 0.60]);
const STRAW: Surf = Surf::new(Scan::Thatch, 0.8, [2.4, 1.9, 1.0]);
const DEAD: Surf = Surf::new(Scan::Thatch, 0.7, [1.6, 1.25, 0.7]);
const GREEN: Surf = Surf::new(Scan::Thatch, 0.7, [1.1, 1.5, 0.5]);
const BLUE_GREEN: Surf = Surf::new(Scan::Thatch, 0.7, [1.0, 1.4, 0.75]);
const HEDGE: Surf = Surf::new(Scan::Thatch, 0.5, [0.95, 1.4, 0.42]);
/// Leaves of this spring among the older ones.
const FRESH: Vec3 = Vec3::new(1.35, 1.15, 0.8);
const LINEN: Surf = Surf::new(Scan::Clay, 1.3, [2.1, 2.55, 3.0]);
const SKIN: Surf = Surf::new(Scan::Clay, 0.9, [1.25, 1.1, 0.95]);
const CORD: Surf = Surf::new(Scan::Planks, 0.5, [0.8, 0.7, 0.5]);

/// What a kitchen garden looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Garden {
    /// Dug over, a few stalks of kale left.
    Bare,
    Sown,
    Growing,
    Ripe,
    /// Stubs, and what may stay out until the frost.
    Reaped,
}

impl Garden {
    /// The garden of a land in a month, 1 to 12.
    pub fn in_month(land: Homeland, month: u8) -> Self {
        use Garden::{Bare as B, Growing as G, Reaped as E, Ripe as R, Sown as S};
        let year = match land {
            Homeland::Valley => [B, B, B, S, S, G, G, R, R, E, E, B],
            // Watered by hand and rested in the great heat.
            Homeland::Desert => [G, R, R, E, S, G, B, B, S, S, G, G],
            Homeland::Woods => [B, B, B, B, S, S, G, R, R, E, B, B],
            Homeland::Snow => [B, B, B, B, B, S, G, R, E, B, B, B],
        };
        year[usize::from(month.max(1) - 1) % 12]
    }
}

/// One dug bed with four rows along x.
pub fn garden(s: &mut Shell, stage: Garden) {
    let half = BED_M * 0.5;
    // Uneven, its rim crumbling down to the ground.
    s.sheet(
        (10, 8),
        SOIL,
        |i, j| {
            let (u, v) = (i as f32 / 5.0 - 1.0, 1.0 - j as f32 / 4.0);
            let rim = u.abs().max(v.abs());
            let ridge = if j % 2 == 1 { 0.1 } else { 0.045 };
            let lump = 0.03 * noise(i as f32 * 1.7, j as f32 * 1.3);
            let y = if rim > 0.99 { -0.08 } else { ridge + lump };
            let shade = 0.8 + 0.25 * ridge / 0.1 + 0.8 * lump;
            (
                Vec3::new(u * half.x, y, v * half.y),
                Vec3::splat(shade.max(0.4)),
            )
        },
        |_, _| false,
    );
    for row in 0..4 {
        plants(s, stage, row, half.y * (0.75 - 0.5 * row as f32));
    }
}

/// What grows in one row: cabbages, leeks, beans on poles, roots.
fn plants(s: &mut Shell, stage: Garden, row: i32, z: f32) {
    let n = if row == 2 { 4 } else { 7 };
    for k in 0..n {
        let (a, b) = (hash(k, row + 5) - 0.5, hash(k + 40, row) - 0.5);
        let x = -1.3 + 2.6 * (k as f32 + 0.5) / n as f32 + 0.1 * a;
        let at = Vec3::new(x, 0.08, z + 0.06 * b);
        let seed = k + row * 9;
        let mut grow = |tall, spread, blades, broad, surf| {
            tuft(s, at, tall, spread, blades, broad, surf, seed)
        };
        match (stage, row) {
            (Garden::Bare, 0) if k % 3 == 0 => grow(0.35, 0.04, 4, 0.05, BLUE_GREEN.shade(0.7)),
            (Garden::Bare, _) => {}
            (Garden::Sown, 2) | (Garden::Growing | Garden::Ripe, 2) => {
                let ripe = stage == Garden::Ripe;
                log(
                    s,
                    at - Vec3::Y * 0.2,
                    at + Vec3::new(0.1 * a, 1.75, 0.1 * b),
                    0.018,
                );
                let tall = match stage {
                    Garden::Sown => continue,
                    Garden::Ripe => 1.6,
                    _ => 1.1,
                };
                for up in 0..3 {
                    let y = tall * (up as f32 + 0.3) / 3.0;
                    let leaf = if ripe {
                        GREEN.mul(Vec3::new(1.3, 1.0, 1.0))
                    } else {
                        GREEN
                    };
                    tuft(s, at + Vec3::Y * y, 0.3, 0.12, 3, 0.1, leaf, seed * 5 + up);
                }
            }
            (Garden::Sown, _) => grow(0.09, 0.02, 2, 0.03, GREEN.shade(1.1)),
            (Garden::Growing, 0) => grow(0.2, 0.05, 5, 0.085, BLUE_GREEN),
            (Garden::Growing, 1) => grow(0.32, 0.02, 4, 0.02, BLUE_GREEN),
            (Garden::Growing, _) => grow(0.24, 0.05, 5, 0.03, GREEN),
            (Garden::Ripe, 0) => {
                cabbage(s, at, 0.13 + 0.03 * a);
                tuft(s, at, 0.2, 0.1, 3, 0.13, BLUE_GREEN, seed);
            }
            (Garden::Ripe, 1) => grow(0.5, 0.03, 3, 0.035, BLUE_GREEN),
            (Garden::Ripe, _) => grow(0.34, 0.07, 4, 0.05, GREEN.shade(0.9)),
            (Garden::Reaped, 0) if k % 2 == 0 => {
                cabbage(s, at, 0.13);
                tuft(s, at, 0.17, 0.1, 5, 0.11, BLUE_GREEN.shade(0.85), seed);
            }
            (Garden::Reaped, 3) if k % 3 == 0 => {
                s.lathe(
                    at - Vec3::Y * 0.04,
                    &[
                        (0.0, 0.0),
                        (0.15, 0.05),
                        (0.16, 0.14),
                        (0.05, 0.21),
                        (0.0, 0.19),
                    ],
                    8,
                    Surf::new(Scan::Clay, 0.6, [1.7, 0.95, 0.35]),
                );
            }
            (Garden::Reaped, _) => grow(0.13, 0.05, 2, 0.03, DEAD),
        }
    }
}

fn cabbage(s: &mut Shell, at: Vec3, r: f32) {
    let round = [
        (0.0, 0.0),
        (r * 0.9, r * 0.35),
        (r, r * 0.9),
        (r * 0.6, r * 1.45),
        (0.0, r * 1.6),
    ];
    s.lathe(at, &round, 6, BLUE_GREEN.shade(1.15));
}

/// A hurdle that hangs at the origin and reaches along +x.
pub fn gate(s: &mut Shell) {
    let long = 2.0;
    log(s, Vec3::Y * -0.4, Vec3::new(0.02, 1.25, 0.0), 0.075);
    for y in [0.3, 0.62, 0.95] {
        let sag = 0.03;
        s.beam(
            Vec3::new(0.1, y, 0.0),
            Vec3::new(long, y - sag, 0.0),
            0.09,
            0.035,
            Vec3::Z,
            GREY.shade(0.8 + 0.2 * hash((y * 10.0) as i32, 3)),
        );
    }
    for x in [0.16, long * 0.5, long - 0.04] {
        s.beam(
            Vec3::new(x, 0.18, 0.035),
            Vec3::new(x, 1.06, 0.035),
            0.08,
            0.03,
            Vec3::Z,
            GREY.shade(0.7),
        );
    }
    s.beam(
        Vec3::new(0.16, 0.28, -0.03),
        Vec3::new(long - 0.04, 0.95, -0.03),
        0.07,
        0.025,
        Vec3::Z,
        GREY.shade(0.65),
    );
}

/// A hedge, a panel long: bushes of several heights that have grown into each
/// other, cut now and then and never to a line. Both ends are alike.
pub fn hedge(s: &mut Shell) {
    const ALONG: usize = 12;
    let half = PANEL_M * 0.5 + 0.25;
    let across = [
        (-0.30, -0.1),
        (-0.50, 0.40),
        (-0.42, 0.85),
        (-0.14, 1.08),
        (0.18, 1.06),
        (0.46, 0.78),
        (0.48, 0.36),
        (0.30, -0.1),
    ];
    // Middle, half width and height of each bush; between them one sees through.
    let bushes = [
        (-0.92, 0.42, 0.86),
        (-0.36, 0.46, 1.22),
        (0.22, 0.34, 0.80),
        (0.62, 0.36, 1.08),
        (1.02, 0.40, 0.84),
    ];
    let bush = |x: f32| {
        let one = |(at, wide, high): &(f32, f32, f32)| {
            high * (1.0 - ((x - at) / wide).powi(2)).max(0.0).sqrt()
        };
        bushes.iter().map(one).fold(0.42, f32::max)
    };
    s.sheet(
        (ALONG, across.len() - 1),
        HEDGE,
        |i, j| {
            let x = half - 2.0 * half * i as f32 / ALONG as f32;
            let (z, y) = across[j];
            let n = noise(x * 5.3 + 5.0, y * 4.7 + z * 6.0);
            let high = bush(x);
            // Dark between the bushes and below, where no leaf gets light.
            let shade = 0.16 + 0.62 * (y / 1.1).max(0.0) * high + 0.3 * n;
            (
                Vec3::new(
                    x + 0.10 * n,
                    y * (0.9 * high + 0.22 * n + 0.08),
                    z * (0.42 + 0.62 * high + 0.35 * n),
                ),
                Vec3::splat(shade.max(0.08)),
            )
        },
        |_, _| false,
    );
    // Shoots all over it, longest on top; some leaves fresh, some old.
    for k in 0..34 {
        let r = |n: i32| hash(k, n + 300);
        let a = PI * (0.08 + 0.84 * r(1));
        let x = (r(2) - 0.5) * 2.0 * half;
        let high = bush(x);
        let at = Vec3::new(
            x,
            0.12 + 0.92 * a.sin() * high,
            0.44 * a.cos() * (0.42 + 0.62 * high),
        );
        let surf = HEDGE
            .shade(0.8 + 1.0 * r(4))
            .mul(Vec3::ONE.lerp(FRESH, r(6)));
        tuft(
            s,
            at,
            0.16 + 0.30 * r(5) * r(5),
            0.18,
            3,
            0.05,
            surf,
            k + 90,
        );
    }
}

pub fn dung_heap(s: &mut Shell) {
    const SIDES: usize = 14;
    let rings = [
        (1.4, -0.1),
        (1.2, 0.13),
        (0.85, 0.34),
        (0.42, 0.46),
        (0.02, 0.5),
    ];
    s.sheet(
        (SIDES, rings.len() - 1),
        DUNG,
        |i, j| {
            let a = (i % SIDES) as f32 / SIDES as f32 * TAU;
            let (r, y) = rings[j];
            let n = noise(a.cos() * 2.4 + 3.0, a.sin() * 2.4 + y * 2.0);
            let r = r * (1.0 + 0.3 * n);
            (
                Vec3::new(a.cos() * r * 1.15, y * (1.0 + 0.45 * n), -a.sin() * r),
                Vec3::splat(0.85 + 0.45 * n),
            )
        },
        |_, _| false,
    );
    // Straw in it, and a fork left standing.
    for k in 0..30 {
        let r = |n: i32| hash(k, n + 500);
        let (a, out) = (r(1) * TAU, 0.2 + 0.9 * r(2));
        let y = 0.42 * (1.0 - out / 1.25).max(0.0).sqrt();
        let at = Vec3::new(a.cos() * out, y, a.sin() * out);
        tuft(s, at, 0.1, 0.14, 2, 0.016, STRAW, k + 40);
    }
    log(
        s,
        Vec3::new(0.35, 0.4, 0.1),
        Vec3::new(0.62, 1.75, 0.22),
        0.02,
    );
}

/// A line between two posts, along x, with cloths on it.
fn line(s: &mut Shell, cloths: &[(f32, f32, f32, Surf)]) {
    const END_M: f32 = 2.2;
    for x in [-END_M, END_M] {
        let lean = 0.06 * x.signum();
        log(
            s,
            Vec3::new(x, -0.4, 0.0),
            Vec3::new(x + lean, 1.95, 0.0),
            0.045,
        );
    }
    let sag = |x: f32| 1.86 - 0.16 * (1.0 - (x / END_M).powi(2));
    for k in 0..6 {
        let at = |k: i32| {
            let x = -END_M + END_M * k as f32 / 3.0;
            Vec3::new(x, sag(x), 0.0)
        };
        s.beam(at(k), at(k + 1), 0.012, 0.012, Vec3::Z, CORD);
    }
    for (nth, &(x, wide, long, surf)) in cloths.iter().enumerate() {
        let n = nth as f32;
        let (nu, nv) = (5, 4);
        let point = |i: usize, j: usize, front: f32| {
            let (u, v) = (i as f32 / nu as f32, j as f32 / nv as f32);
            let u = if front > 0.0 { u } else { 1.0 - u };
            let along = x + (u - 0.5) * wide * (1.0 - 0.05 * v);
            // Folds open towards the hem, and the wind has it a little.
            let fold = 0.05 * (u * 13.0 + n * 2.0).sin() * (0.35 + v) + 0.16 * v * v;
            let y = sag(along) + 0.01 - long * (1.0 - v);
            let shade = 0.9 + 0.12 * (u * 13.0 + n * 2.0).cos();
            (
                Vec3::new(along, y, 0.16 - fold + 0.004 * front),
                Vec3::splat(shade),
            )
        };
        // Hung from its upper edge: v runs up from the hem.
        for front in [1.0, -1.0] {
            s.sheet((nu, nv), surf, |i, j| point(i, j, front), |_, _| false);
        }
    }
}

/// Shirts, aprons and breeches.
pub fn washing(s: &mut Shell) {
    let brown = LINEN.mul(Vec3::new(0.42, 0.34, 0.28));
    let blue = LINEN.mul(Vec3::new(0.36, 0.42, 0.5));
    line(
        s,
        &[
            (-1.6, 0.6, 0.85, LINEN),
            (-0.85, 0.5, 0.7, brown),
            (-0.1, 0.65, 0.95, LINEN.shade(0.9)),
            (0.65, 0.45, 0.6, blue),
            (1.45, 0.6, 0.8, LINEN.mul(Vec3::new(0.95, 0.88, 0.75))),
        ],
    );
}

/// Bed linen and a blanket.
pub fn sheets(s: &mut Shell) {
    let blanket = LINEN.mul(Vec3::new(0.5, 0.26, 0.2));
    line(
        s,
        &[
            (-1.15, 1.6, 1.25, LINEN),
            (0.55, 1.35, 1.2, LINEN.shade(0.92)),
            (1.65, 0.6, 1.0, blanket),
        ],
    );
}

/// Bee skeps of coiled straw on a bench.
pub fn skeps(s: &mut Shell) {
    for z in [-0.12, 0.12] {
        s.block(
            Vec3::new(-0.95, 0.4, z - 0.11),
            Vec3::new(0.95, 0.45, z + 0.11),
            GREY.shade(0.8),
        );
    }
    for x in [-0.8, 0.8] {
        s.block(
            Vec3::new(x - 0.05, -0.1, -0.18),
            Vec3::new(x + 0.05, 0.4, 0.18),
            GREY.shade(0.6),
        );
    }
    for (k, x) in [-0.6f32, 0.02, 0.62].into_iter().enumerate() {
        let r = 0.23 + 0.02 * hash(k as i32, 7);
        let mut coils = Vec::new();
        for ring in 0..6 {
            let t = ring as f32 / 6.0;
            let wide = r * (1.0 - t.powi(3)).sqrt();
            coils.push((wide * 0.93, 0.45 + 0.4 * t));
            coils.push((wide, 0.45 + 0.4 * (t + 0.08)));
        }
        coils.push((0.0, 0.86));
        s.lathe(Vec3::new(x, 0.0, 0.0), &coils, 9, STRAW.shade(0.75));
    }
}

/// A wooden plough, its beam along +x.
pub fn plough(s: &mut Shell) {
    let wood = POLE.shade(0.85);
    s.beam(
        Vec3::new(-0.55, 0.42, 0.0),
        Vec3::new(1.5, 0.62, 0.0),
        0.1,
        0.09,
        Vec3::Z,
        wood,
    );
    s.beam(
        Vec3::new(-0.6, 0.04, 0.0),
        Vec3::new(0.35, 0.02, 0.0),
        0.11,
        0.12,
        Vec3::Z,
        wood.shade(0.7),
    );
    s.beam(
        Vec3::new(-0.1, 0.02, 0.0),
        Vec3::new(-0.05, 0.48, 0.0),
        0.07,
        0.1,
        Vec3::Z,
        wood,
    );
    // The share, and the board that turns the clod.
    s.leaf(
        [
            Vec3::new(0.62, 0.0, 0.0),
            Vec3::new(0.25, 0.0, 0.13),
            Vec3::new(0.2, 0.14, 0.02),
        ],
        IRON,
    );
    s.leaf(
        [
            Vec3::new(0.3, 0.02, 0.06),
            Vec3::new(0.25, 0.32, 0.06),
            Vec3::new(-0.45, 0.38, 0.27),
            Vec3::new(-0.45, 0.06, 0.2),
        ],
        wood.shade(0.8),
    );
    for z in [-0.24, 0.24] {
        s.beam(
            Vec3::new(-0.5, 0.05, z * 0.2),
            Vec3::new(-1.35, 0.95, z),
            0.055,
            0.05,
            Vec3::Z,
            wood,
        );
    }
    s.beam(
        Vec3::new(-1.0, 0.58, -0.16),
        Vec3::new(-1.0, 0.58, 0.16),
        0.04,
        0.04,
        Vec3::Y,
        wood,
    );
}

/// A rake slid half down the wall that lies at -z, a scythe hung in its place, a
/// spade left standing in the earth and a bucket kicked over.
pub fn tools(s: &mut Shell) {
    let lean =
        |x: f32, long: f32, tilt: f32| (Vec3::new(x, 0.0, 0.34), Vec3::new(x + tilt, long, 0.02));
    let (a, b) = lean(-0.35, 1.5, -0.62);
    log(s, a, b, 0.018);
    s.beam(
        b - Vec3::X * 0.32,
        b + Vec3::X * 0.32,
        0.05,
        0.035,
        Vec3::Z,
        POLE,
    );
    for k in 0..7 {
        let x = Vec3::X * (-0.27 + 0.09 * k as f32);
        s.beam(
            b + x,
            b + x + Vec3::new(0.0, -0.02, 0.1),
            0.014,
            0.014,
            Vec3::Y,
            POLE,
        );
    }
    let (a, b) = (Vec3::new(0.18, 0.2, 0.72), Vec3::new(0.34, 1.12, 0.98));
    log(s, a, b, 0.02);
    s.beam(
        b - Vec3::X * 0.07,
        b + Vec3::X * 0.07,
        0.035,
        0.03,
        Vec3::Z,
        POLE,
    );
    s.beam(
        a - (b - a).normalize_or(Vec3::Y) * 0.26,
        a + Vec3::Y * 0.03,
        0.2,
        0.025,
        Vec3::Z,
        IRON,
    );
    let mut bucket = Shell::default();
    bucket.lathe(
        Vec3::ZERO,
        &[(0.0, 0.01), (0.11, 0.0), (0.15, 0.27)],
        9,
        POLE,
    );
    bucket.lathe(
        Vec3::ZERO,
        &[(0.14, 0.27), (0.10, 0.02), (0.0, 0.03)],
        9,
        POLE.shade(0.4),
    );
    let fallen = Transform::from_xyz(-0.35, 0.12, 0.62)
        .with_rotation(Quat::from_rotation_y(0.7) * Quat::from_rotation_x(1.45));
    s.place(&bucket, fallen);
    let (a, b) = lean(0.72, 1.72, 0.05);
    log(s, a, b, 0.02);
    // The blade in four pieces along its curve.
    let blade = |t: f32| b + Vec3::new(-0.85 * t, -0.06 - 0.28 * t * t, 0.04);
    for k in 0..4 {
        let (t, u) = (k as f32 / 4.0, (k + 1) as f32 / 4.0);
        let wide = |t: f32| Vec3::Y * 0.075 * (1.0 - t).max(0.05);
        s.leaf(
            [blade(t) - wide(t), blade(t), blade(u), blade(u) - wide(u)],
            IRON.shade(1.8),
        );
    }
}

/// The road's handcart, set down on its shafts.
pub fn handcart(s: &mut Shell) {
    let axle = Vec3::Y * WHEEL_M;
    let tip = (0.86 / (SHAFT_M + 0.3)).atan();
    let set_down = Transform::from_translation(axle)
        .with_rotation(Quat::from_rotation_z(-tip * 0.72))
        * Transform::from_translation(-axle);
    s.place(&props::handcart(), set_down);
    s.place(&props::handcart_wheels(), Transform::from_translation(axle));
}

/// Two crossed trestles with a trunk on them, logs and chips about.
pub fn sawhorse(s: &mut Shell) {
    for x in [-0.55, 0.55] {
        for z in [-1.0f32, 1.0] {
            s.beam(
                Vec3::new(x, -0.05, 0.42 * z),
                Vec3::new(x, 1.0, -0.26 * z),
                0.075,
                0.06,
                Vec3::X,
                POLE.shade(0.8),
            );
        }
    }
    s.beam(
        Vec3::new(-0.6, 0.35, 0.2),
        Vec3::new(0.6, 0.35, 0.2),
        0.06,
        0.04,
        Vec3::Z,
        POLE,
    );
    log(
        s,
        Vec3::new(-1.0, 0.8, 0.0),
        Vec3::new(1.05, 0.83, 0.02),
        0.13,
    );
    for k in 0..5 {
        let r = |n: i32| hash(k, n + 610) - 0.5;
        let at = Vec3::new(r(1) * 2.2, 0.09, 0.75 + 0.55 * r(2));
        let dir = Quat::from_rotation_y(r(3) * 2.4) * Vec3::X * 0.28;
        log(s, at - dir, at + dir, 0.1);
    }
    sawdust(s, 0.9);
}

/// Pale chips on the ground, no thicker than a hand.
fn sawdust(s: &mut Shell, wide: f32) {
    const SIDES: usize = 10;
    let rings = [(1.0f32, -0.02f32), (0.62, 0.035), (0.0, 0.05)];
    s.sheet(
        (SIDES, 2),
        Surf::new(Scan::Chips, 0.5, [1.5, 1.45, 1.3]),
        |i, j| {
            let a = (i % SIDES) as f32 / SIDES as f32 * TAU;
            let (r, y) = rings[j];
            let r = r * wide * (0.75 + 0.45 * hash((i % SIDES) as i32, 91));
            (Vec3::new(a.cos() * r, y, -a.sin() * r), Vec3::ONE)
        },
        |_, _| false,
    );
}

/// A crafter's bench with work on it.
pub fn workbench(s: &mut Shell) {
    for (z, k) in [(-0.2, 1), (0.02, 2), (0.24, 3)] {
        s.block(
            Vec3::new(-0.95, 0.78, z - 0.105),
            Vec3::new(0.95, 0.85, z + 0.105),
            GREY.shade(0.7 + 0.15 * hash(k, 21)),
        );
    }
    for x in [-0.78, 0.78] {
        for z in [-0.22, 0.26] {
            s.beam(
                Vec3::new(x * 1.08, -0.05, z * 1.15),
                Vec3::new(x, 0.78, z),
                0.085,
                0.085,
                Vec3::Z,
                POLE.shade(0.7),
            );
        }
    }
    // A wheel half made, a mallet, a pot.
    let hub = Vec3::new(0.42, 1.17, 0.02);
    let rim = |k: usize| {
        let a = k as f32 / 10.0 * TAU;
        hub + Vec3::new(a.cos(), a.sin(), 0.12 * a.sin()) * 0.31
    };
    for k in 0..10 {
        s.beam(rim(k), rim(k + 1), 0.05, 0.05, Vec3::Z, POLE.shade(1.1));
    }
    for k in 0..5 {
        s.beam(hub, rim(k * 2), 0.03, 0.03, Vec3::Z, POLE.shade(1.1));
    }
    log(
        s,
        Vec3::new(-0.55, 0.89, 0.1),
        Vec3::new(-0.3, 0.89, 0.18),
        0.05,
    );
    log(
        s,
        Vec3::new(-0.42, 0.89, 0.14),
        Vec3::new(-0.52, 0.88, -0.2),
        0.016,
    );
    s.lathe(
        Vec3::new(-0.78, 0.85, -0.12),
        &[(0.05, 0.0), (0.09, 0.08), (0.07, 0.17), (0.08, 0.2)],
        8,
        Surf::new(Scan::Clay, 0.5, [1.1, 0.75, 0.55]),
    );
    sawdust(s, 0.8);
}

/// A hide laced into a frame of poles, leaning back.
pub fn hide_frame(s: &mut Shell) {
    let tilt = Quat::from_rotation_x(-0.2);
    let mut one = Shell::default();
    for x in [-0.75, 0.75] {
        log(
            &mut one,
            Vec3::new(x, -0.1, 0.0),
            Vec3::new(x * 1.02, 1.85, 0.0),
            0.04,
        );
    }
    for y in [0.25, 1.7] {
        log(
            &mut one,
            Vec3::new(-0.9, y, 0.03),
            Vec3::new(0.9, y + 0.03, 0.03),
            0.035,
        );
    }
    // Neck, four legs drawn out, and the belly.
    let edge: [(f32, f32); 12] = [
        (0.12, 1.55),
        (0.0, 1.42),
        (-0.12, 1.55),
        (-0.55, 1.5),
        (-0.36, 1.18),
        (-0.4, 0.82),
        (-0.56, 0.42),
        (-0.14, 0.52),
        (0.14, 0.52),
        (0.56, 0.42),
        (0.4, 0.82),
        (0.36, 1.18),
    ];
    let mid = Vec3::new(0.0, 0.98, -0.05);
    for k in 0..edge.len() {
        let at = |k: usize| {
            let (x, y) = edge[k % edge.len()];
            Vec3::new(x, y, 0.02)
        };
        one.leaf(
            [mid, at(k), at(k + 1)],
            SKIN.shade(0.85 + 0.3 * hash(k as i32, 8)),
        );
        if k % 3 == 0 {
            let out = at(k) * Vec3::new(1.45, 1.08, 1.0);
            one.beam(at(k), out, 0.012, 0.012, Vec3::Z, CORD);
        }
    }
    s.place(&one, Transform::from_rotation(tilt));
    for x in [-0.7, 0.7] {
        log(
            s,
            Vec3::new(x, -0.05, -1.0),
            Vec3::new(x, 1.45, -0.28),
            0.03,
        );
    }
}

/// Nets hung over a rail between forked poles, floats at the hem.
pub fn nets(s: &mut Shell) {
    for x in [-1.5, 1.5] {
        log(s, Vec3::new(x, -0.4, 0.0), Vec3::new(x, 1.6, 0.0), 0.05);
    }
    log(
        s,
        Vec3::new(-1.65, 1.58, 0.0),
        Vec3::new(1.65, 1.55, 0.0),
        0.035,
    );
    let twine = CORD.mul(Vec3::new(0.75, 0.8, 0.85));
    let drop = |x: f32, side: f32, t: f32| {
        let hem = 0.42 + 0.14 * (x * 3.1 + side).sin();
        let y = 1.6 - (1.6 - hem) * t;
        Vec3::new(x, y, side * (0.05 + 0.2 * t) + 0.05 * (x * 5.0).sin() * t)
    };
    // Its threads one by one near by; there is nothing between them to draw.
    for side in [-1.0, 1.0] {
        for k in 0..14 {
            let x = -1.3 + 0.2 * k as f32;
            for slant in [-0.2, 0.2] {
                let (a, b) = (drop(x, side, 0.0), drop(x + slant, side, 0.5));
                s.beam(a, b, 0.009, 0.009, Vec3::Z, twine);
                s.beam(b, drop(x, side, 1.0), 0.009, 0.009, Vec3::Z, twine);
            }
            if k % 2 == 0 {
                let at = drop(x, side, 1.0);
                log(s, at - Vec3::X * 0.05, at + Vec3::X * 0.05, 0.035);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::props::Prop;
    use super::*;

    const YEAR: [Garden; 5] = [
        Garden::Bare,
        Garden::Sown,
        Garden::Growing,
        Garden::Ripe,
        Garden::Reaped,
    ];

    #[test]
    fn a_garden_goes_through_the_year_in_every_land() {
        for land in Homeland::ALL {
            let months: Vec<_> = (1..=12).map(|m| Garden::in_month(land, m)).collect();
            for stage in YEAR {
                assert!(months.contains(&stage), "{land}: never {stage:?}");
            }
        }
        let height = |stage| {
            let mut s = Shell::default();
            garden(&mut s, stage);
            assert!(s.triangles() < 1_200, "{stage:?}: {}", s.triangles());
            s.bounds().1.y
        };
        assert!(height(Garden::Bare) < 0.7 && height(Garden::Ripe) > 1.6);
    }

    /// Everything stands on the ground, not in it or over it, within the
    /// radius that is kept clear for it.
    #[test]
    fn the_things_of_a_yard_stand_on_the_ground() {
        for prop in [
            Prop::Hedge,
            Prop::DungHeap,
            Prop::Washing,
            Prop::Sheets,
            Prop::Skeps,
            Prop::Plough,
            Prop::Tools,
            Prop::Handcart,
            Prop::Cart,
            Prop::Sawhorse,
            Prop::Workbench,
            Prop::HideFrame,
            Prop::Nets,
            Prop::VegBed,
        ] {
            let shell = prop.shell();
            let (low, high) = shell.bounds();
            assert!((-0.5..=0.06).contains(&low.y), "{prop:?}: {}", low.y);
            assert!(high.y < 2.4, "{prop:?}: {}", high.y);
            let wide = low.abs().max(high.abs());
            assert!(wide.x < prop.radius() * 1.6 + 0.3, "{prop:?}: {wide}");
            assert!(shell.triangles() < 2_600, "{prop:?}: {}", shell.triangles());
        }
    }
}
