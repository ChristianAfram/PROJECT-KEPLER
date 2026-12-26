//! Shrines, one for each land and each way of belief: of trust, open, tended and
//! bright, or of fear, high, dark, shut and fenced. All of them are invented.
//!
//! Each is made of pieces that are added from the ground up while it is built,
//! so it never loses height on the way. How it looks is decoration; only the
//! land, the heart and the shape are meant to come from the sim.
//!
//! In its own frame the front is towards -z, the ground is at y = 0 and
//! nothing reaches farther than [`REACH_M`] from the middle.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use kepler_sim::Homeland;

use super::cottage::{DRESSED, OAK, SILVERED};
use super::mesh::{Shell, Surf, hash};
use super::{props, wall};
use crate::scans::Scan;

pub const REACH_M: f32 = 7.0;

/// What a shrine is built of: the trust of those who come, or their fear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heart {
    Trust,
    Fear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Being built, 0..=1000.
    Rising(u16),
    Standing,
    Worn,
    Ruined,
}

/// The meshes of one shrine, as a work has them.
pub struct Parts {
    pub body: Shell,
    /// Panes of lamps, apart so that they can be lit.
    pub glass: Shell,
    /// The same in a few dozen triangles; empty while rising and when ruined,
    /// where the body serves at every distance.
    pub far: Shell,
    /// Coals in the fire bowls.
    pub embers: Shell,
    /// Where the smoke of a fire bowl leaves.
    pub smoke: Option<Vec3>,
}

const THATCH: Surf = Surf::new(Scan::Thatch, 1.2, [3.0, 2.3, 1.35]);
const SOOTED: Surf = Surf::new(Scan::Thatch, 1.2, [0.5, 0.42, 0.34]);
const BRICK: Surf = Surf::new(Scan::Mud, 1.6, [2.7, 2.5, 2.5]);
const SCORCHED: Surf = Surf::new(Scan::Mud, 1.6, [0.75, 0.6, 0.58]);
const PALM: Surf = Surf::new(Scan::Bark, 0.9, [1.5, 1.35, 1.2]);
const FROND: Surf = Surf::new(Scan::Reed, 1.3, [1.0, 1.1, 0.75]);
const BARK: Surf = Surf::new(Scan::Bark, 0.9, [1.25, 1.15, 1.05]);
const CHARRED: Surf = Surf::new(Scan::Bark, 0.9, [0.28, 0.24, 0.22]);
const HEARTWOOD: Surf = Surf::new(Scan::Planks, 1.0, [0.35, 0.26, 0.18]);
const SHINGLE: Surf = Surf::new(Scan::Shingles, 1.6, [0.75, 0.66, 0.55]);
const BLACK: Surf = Surf::new(Scan::Planks, 1.6, [0.14, 0.12, 0.11]);
const ROCK: Surf = Surf::new(Scan::OldStone, 1.6, [1.15, 1.2, 1.3]);
const DARK_ROCK: Surf = Surf::new(Scan::OldStone, 1.6, [0.34, 0.34, 0.38]);
const ANTLER: Surf = Surf::new(Scan::Clay, 0.5, [4.2, 4.3, 4.3]);
const HIDE: Surf = Surf::new(Scan::Clay, 1.1, [2.5, 2.1, 1.75]);
const DARK_HIDE: Surf = Surf::new(Scan::Clay, 1.1, [0.42, 0.3, 0.25]);
const JAR: Surf = Surf::new(Scan::Tiles, 1.3, [0.95, 1.25, 1.5]);
const STEM: Surf = Surf::new(Scan::Thatch, 0.5, [0.6, 1.4, 0.4]);
const WEED: Surf = Surf::new(Scan::Thatch, 0.7, [1.3, 1.6, 0.6]);
const DEAD: Surf = Surf::new(Scan::Thatch, 0.7, [1.6, 1.25, 0.8]);
/// Cloth and petals: a fine weave, dyed.
const CLOTHS: [Vec3; 4] = [
    Vec3::new(4.6, 4.3, 3.6),
    Vec3::new(4.2, 0.8, 0.55),
    Vec3::new(4.8, 2.9, 0.45),
    Vec3::new(1.0, 2.2, 4.2),
];
const DREAD: [Vec3; 2] = [Vec3::new(0.85, 0.07, 0.05), Vec3::new(0.12, 0.1, 0.1)];

fn cloth(tint: Vec3) -> Surf {
    Surf {
        scan: Scan::Clay,
        metres: 0.6,
        tint,
    }
}

/// A point `r` from the middle, `turn` radians round from the front.
fn round(r: f32, turn: f32, y: f32) -> Vec3 {
    let (sin, cos) = turn.sin_cos();
    Vec3::new(r * sin, y, -r * cos)
}

struct Builder {
    parts: Parts,
    /// How far the building has got, 0..=1000.
    done: u16,
    /// Built to the end and in use or left to wear.
    whole: bool,
    worn: bool,
    seed: i32,
}

impl Builder {
    fn has(&self, at: u16) -> bool {
        self.done >= at
    }

    /// Kept up: flowers, lamps and fires are here.
    fn tended(&self) -> bool {
        self.whole && !self.worn
    }

    fn rand(&self, k: i32, n: i32) -> f32 {
        hash(self.seed.wrapping_add(k.wrapping_mul(131)), n)
    }

    /// A rough stone, closed on every side.
    fn stone(&mut self, at: Vec3, size: Vec3, yaw: f32, surf: Surf, k: i32) {
        let turn = Quat::from_rotation_y(yaw);
        let corners: [Vec3; 8] = std::array::from_fn(|i| {
            let side = |bit: usize| if i & bit == 0 { -0.5 } else { 0.5 };
            let own = |n: i32| 0.75 + 0.35 * self.rand(k * 11 + i as i32, n);
            let corner = Vec3::new(side(1) * own(1), side(2) * own(2), side(4) * own(3));
            at + turn * (corner * size)
        });
        let surf = surf.shade(0.8 + 0.4 * self.rand(k, 4));
        for face in [
            [4, 5, 7, 6],
            [1, 0, 2, 3],
            [5, 1, 3, 7],
            [0, 4, 6, 2],
            [6, 7, 3, 2],
            [0, 1, 5, 4],
        ] {
            self.parts.body.face(face.map(|i: usize| corners[i]), surf);
        }
    }

    /// Stones side by side on a ring, leaving `gap` radians open at the front.
    fn ring(&mut self, r: f32, gap: f32, size: Vec3, surf: Surf, from: u16, to: u16) {
        let arc = TAU - gap;
        let n = (arc * r / (size.x * 1.02)).floor() as i32;
        for k in 0..n {
            let when = from + ((to - from) as i32 * k / n) as u16;
            if !self.has(when) || (self.worn && self.rand(k, 31) < 0.06) {
                continue;
            }
            let turn = gap * 0.5 + arc * (k as f32 + 0.5) / n as f32;
            let at = round(r, turn, size.y * 0.35);
            self.stone(at, size, -turn, surf, k + (r * 10.0) as i32);
        }
    }

    /// A post with a squared foot.
    fn post(&mut self, at: Vec3, high: f32, thick: f32, surf: Surf, when: u16) {
        if self.has(when) {
            let top = at.with_y(high);
            self.parts
                .body
                .beam(at.with_y(-0.2), top, thick, thick, Vec3::Z, surf);
        }
    }

    /// Sharpened stakes leaning outward on a ring, open `gap` at the front.
    fn stakes(&mut self, r: f32, gap: f32, high: f32, n: i32, when: u16) {
        for k in 0..n {
            if !self.has(when + (k as u16 % 5) * 12) {
                continue;
            }
            let turn = gap * 0.5 + (TAU - gap) * k as f32 / (n - 1) as f32;
            let mut long = high * (0.75 + 0.4 * self.rand(k, 41));
            if self.worn && self.rand(k, 42) < 0.15 {
                long *= 0.5;
            }
            let foot = round(r, turn, -0.2);
            let tip = round(r + 0.45, turn, long);
            let neck = foot.lerp(tip, 0.72);
            self.parts
                .body
                .beam(foot, neck, 0.17, 0.17, Vec3::Z, BLACK.shade(1.5));
            // The point.
            let mut point = Shell::default();
            let length = neck.distance(tip);
            point.lathe(
                Vec3::ZERO,
                &[(0.0, 0.0), (0.12, 0.0), (0.0, length)],
                5,
                BLACK,
            );
            let lean = Quat::from_rotation_arc(Vec3::Y, (tip - neck) / length);
            self.parts.body.place(
                &point,
                Transform::from_translation(neck).with_rotation(lean),
            );
        }
    }

    /// Flowers in a tuft, gone to dry grass when nobody tends them.
    fn flowers(&mut self, at: Vec3, spread: f32, k: i32) {
        if !self.whole {
            return;
        }
        let body = &mut self.parts.body;
        if self.worn {
            props::tuft(body, at, 0.3, spread, 7, 0.02, DEAD, k);
            return;
        }
        props::tuft(body, at, 0.28, spread, 8, 0.035, STEM, k);
        for j in 0..7 {
            let r = |n| hash(self.seed.wrapping_add(k * 97 + j), n);
            let off = Vec3::new(r(1) - 0.5, 0.0, r(2) - 0.5) * spread * 2.4;
            let head = at + off + Vec3::Y * (0.18 + 0.14 * r(3));
            let surf = cloth(CLOTHS[(k + j / 3).rem_euclid(4) as usize]);
            body.cuboid(
                head,
                Vec3::new(0.1, 0.06, 0.1),
                Quat::from_euler(EulerRot::YXZ, r(4) * TAU, r(5) - 0.5, 0.3),
                surf,
            );
        }
    }

    /// A small stone lamp with its panes.
    fn lamp(&mut self, at: Vec3) {
        if !self.whole {
            return;
        }
        let body = &mut self.parts.body;
        body.block(
            at + Vec3::new(-0.13, 0.0, -0.13),
            at + Vec3::new(0.13, 0.08, 0.13),
            DRESSED,
        );
        body.lathe(
            at + Vec3::Y * 0.3,
            &[(0.0, 0.0), (0.19, 0.0), (0.0, 0.14)],
            4,
            DRESSED.shade(0.7),
        );
        for x in [-0.09, 0.09] {
            for z in [-0.09, 0.09] {
                let foot = at + Vec3::new(x, 0.08, z);
                body.beam(foot, foot + Vec3::Y * 0.23, 0.02, 0.02, Vec3::Z, BLACK);
            }
        }
        if self.worn {
            return;
        }
        for (i, w) in wall::Wall::around(0.16, 0.16).iter().enumerate() {
            let p = |u: f32, v: f32| at + w.at(u, v + 0.08, 0.0);
            wall::pane(
                &mut self.parts.glass,
                [p(0.0, 0.0), p(0.16, 0.0), p(0.16, 0.22), p(0.0, 0.22)],
                i,
            );
        }
    }

    /// An iron bowl of coals on a stone.
    fn fire_bowl(&mut self, at: Vec3) {
        if !self.whole {
            return;
        }
        let body = &mut self.parts.body;
        body.lathe(
            at,
            &[(0.0, 0.0), (0.22, 0.0), (0.14, 0.9), (0.0, 0.9)],
            6,
            DARK_ROCK,
        );
        let bowl = at + Vec3::Y * 0.9;
        body.lathe(
            bowl,
            &[
                (0.0, 0.0),
                (0.18, 0.0),
                (0.42, 0.26),
                (0.36, 0.26),
                (0.0, 0.1),
            ],
            8,
            BLACK,
        );
        if !self.worn {
            self.parts.embers.lathe(
                bowl,
                &[(0.34, 0.2), (0.2, 0.3), (0.0, 0.36)],
                8,
                Surf::new(Scan::Chips, 0.5, [1.2, 0.5, 0.2]),
            );
            self.parts.smoke.get_or_insert(bowl + Vec3::Y * 0.5);
        }
    }

    /// A strip or flag of cloth hanging from the line `a` to `b`, seen from
    /// both sides.
    fn hanging(&mut self, a: Vec3, b: Vec3, drop: f32, tint: Vec3, k: i32) {
        if !self.whole || (self.worn && self.rand(k, 51) < 0.45) {
            return;
        }
        let along = b - a;
        let out = along.cross(Vec3::Y).normalize_or(Vec3::Z);
        let sway = out * (self.rand(k, 52) - 0.5) * 0.25;
        let (drop, tint) = if self.worn {
            (drop * 0.6, tint.lerp(Vec3::splat(1.3), 0.6))
        } else {
            (drop * (0.8 + 0.35 * self.rand(k, 53)), tint)
        };
        let low = sway - Vec3::Y * drop;
        self.parts.body.leaf([a, a + low, b + low, b], cloth(tint));
    }

    /// Cloth strips along a rail from `a` to `b`.
    fn strips(&mut self, a: Vec3, b: Vec3, drop: f32, dyes: &[Vec3], when: u16, k: i32) {
        if !self.has(when) {
            return;
        }
        self.parts.body.beam(a, b, 0.09, 0.09, Vec3::Y, SILVERED);
        let n = (a.distance(b) / 0.24).floor() as i32;
        for j in 0..n {
            let from = a.lerp(b, (j as f32 + 0.1) / n as f32) - Vec3::Y * 0.04;
            let to = a.lerp(b, (j as f32 + 0.8) / n as f32) - Vec3::Y * 0.04;
            let dye = dyes[(self.rand(k + j, 54) * dyes.len() as f32) as usize % dyes.len()];
            self.hanging(from, to, drop, dye, k * 40 + j);
        }
    }

    /// Flat stones where offerings lie, one at each place.
    fn slabs(&mut self, places: &[Vec3], surf: Surf, when: u16) {
        if !self.has(when) {
            return;
        }
        for (k, p) in places.iter().enumerate() {
            let turn = Quat::from_rotation_y(-p.x.atan2(-p.z));
            self.parts.body.cuboid(
                p.with_y((p.y - 0.01) * 0.5),
                Vec3::new(0.55, p.y - 0.01, 0.45),
                turn,
                surf.shade(0.85 + 0.3 * self.rand(k as i32, 61)),
            );
        }
    }

    /// Posts, plates and a four-sided roof with a closed underside.
    fn roofed(&mut self, half: f32, eave: f32, rise: f32, wood: Surf, cover: Surf) {
        for (k, (x, z)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            self.post(
                Vec3::new(x * half, 0.0, z * half),
                eave,
                0.2,
                wood,
                480 + k as u16 * 30,
            );
        }
        if self.has(640) {
            for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let mid = Vec3::new(x * half, eave, z * half);
                let way = Vec3::new(z, 0.0, x) * (half + 0.1);
                self.parts
                    .body
                    .beam(mid - way, mid + way, 0.16, 0.16, Vec3::Y, wood);
            }
        }
        // The cover goes on in three courses.
        let wide = (half + 0.45) * std::f32::consts::SQRT_2;
        for k in 0..3 {
            if !self.has(720 + k * 90) || (self.worn && k == 2) {
                continue;
            }
            let at = |t: f32| (wide * (1.0 - t), eave - 0.08 + rise * t);
            let (low, high) = (k as f32 / 3.0, (k + 1) as f32 / 3.0);
            let mut course = Shell::default();
            course.lathe(
                Vec3::ZERO,
                &[(0.0, at(low).1), at(low), at(high), (0.0, at(high).1)],
                4,
                cover.shade(1.0 - 0.12 * f32::from(k % 2)),
            );
            let square = Quat::from_rotation_y(PI / 4.0);
            self.parts
                .body
                .place(&course, Transform::from_rotation(square));
        }
        if self.has(900) && !self.worn {
            let top = eave - 0.08 + rise;
            self.parts.body.lathe(
                Vec3::Y * (top - 0.08),
                &[(0.0, 0.0), (0.17, 0.0), (0.11, 0.25), (0.0, 0.3)],
                6,
                wood,
            );
        }
    }

    /// The carved stone: a shaft with swelling bands and a hollow cup.
    fn carved(&mut self, high: f32, surf: Surf) {
        let shares = [
            (0.42, 0.0),
            (0.34, 0.2),
            (0.29, 0.42),
            (0.36, 0.47),
            (0.27, 0.53),
            (0.25, 0.72),
            (0.33, 0.77),
            (0.24, 0.83),
            (0.3, 0.96),
            (0.2, 1.0),
            (0.0, 0.93),
        ];
        // Set up one band at a time.
        let bands = 2 + 8 * usize::from(self.done.saturating_sub(250).min(330)) / 330;
        if !self.has(250) {
            return;
        }
        let mut profile = vec![(0.0, -0.1)];
        profile.extend(
            shares[..=bands.min(shares.len() - 2)]
                .iter()
                .map(|&(r, y)| (r, y * high)),
        );
        if bands >= 9 {
            profile.push((0.0, shares[10].1 * high));
        } else {
            profile.push((0.0, shares[bands].1 * high));
        }
        self.parts.body.lathe(Vec3::ZERO, &profile, 9, surf);
    }

    fn valley(&mut self, heart: Heart) {
        match heart {
            Heart::Trust => {
                let gap = 1.1;
                self.ring(1.62, gap, Vec3::new(0.46, 0.34, 0.34), ROCK, 0, 240);
                self.carved(1.55, DRESSED.shade(1.2));
                if self.has(940) && self.whole {
                    // A cloth somebody has tied round it.
                    self.parts.body.lathe(
                        Vec3::Y * 0.9,
                        &[(0.0, 0.0), (0.29, 0.0), (0.285, 0.2), (0.0, 0.2)],
                        9,
                        cloth(CLOTHS[if self.worn { 0 } else { 1 }]),
                    );
                }
                self.roofed(1.12, 2.3, 1.25, OAK.shade(1.3), THATCH);
                if self.has(880) {
                    // Garlands swung between the posts, front and sides.
                    let c = [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)]
                        .map(|(x, z)| Vec3::new(x * 1.12, 2.18, z * 1.12));
                    for side in 0..3 {
                        for k in 0..6 {
                            let sag = |t: f32| {
                                c[side].lerp(c[side + 1], t) - Vec3::Y * 1.0 * t * (1.0 - t)
                            };
                            let (a, b) = (sag(k as f32 / 6.0), sag((k + 1) as f32 / 6.0));
                            let n = (side * 6 + k) as i32;
                            self.hanging(a, b, 0.24, CLOTHS[n as usize % 4], n);
                        }
                    }
                }
                for k in 0..11 {
                    let turn = 0.75 + (TAU - 1.5) * k as f32 / 10.0;
                    self.flowers(round(1.95, turn, -0.03), 0.18, k);
                }
                for turn in [-0.62, 0.62, -2.4, 2.4] {
                    self.lamp(round(1.62, turn, 0.3));
                }
            }
            Heart::Fear => {
                self.ring(1.75, 0.9, Vec3::new(0.55, 0.6, 0.45), DARK_ROCK, 0, 180);
                self.carved(2.35, DARK_ROCK.shade(1.6));
                self.roofed(1.25, 3.0, 2.1, BLACK.shade(1.6), SOOTED);
                // Boards to the eaves on three sides and half the front.
                for k in 0..36 {
                    let side = k / 9;
                    let j = k % 9;
                    let u = -1.11 + 0.2775 * j as f32;
                    let high = 2.95 - 0.12 * self.rand(k, 71);
                    let at = match side {
                        0 => Vec3::new(u, 0.0, 1.25),
                        1 => Vec3::new(1.25, 0.0, u),
                        2 => Vec3::new(-1.25, 0.0, u),
                        _ => Vec3::new(u, 0.0, -1.25),
                    };
                    let slit = side == 3 && (3..=5).contains(&j);
                    if slit
                        || !self.has(560 + k as u16 * 4)
                        || (self.worn && self.rand(k, 72) < 0.1)
                    {
                        continue;
                    }
                    let size = if side == 1 || side == 2 {
                        Vec3::new(0.06, high, 0.255)
                    } else {
                        Vec3::new(0.255, high, 0.06)
                    };
                    self.parts.body.cuboid(
                        at.with_y(high * 0.5),
                        size,
                        Quat::IDENTITY,
                        BLACK.shade(0.8 + 0.7 * self.rand(k, 73)),
                    );
                }
                self.stakes(2.55, 1.5, 2.7, 24, 420);
                self.ring(
                    3.55,
                    0.0,
                    Vec3::new(0.62, 0.7, 0.42),
                    DARK_ROCK.shade(1.3),
                    60,
                    380,
                );
                self.strips(
                    Vec3::new(-1.2, 2.85, -1.45),
                    Vec3::new(1.2, 2.85, -1.45),
                    0.9,
                    &DREAD,
                    920,
                    3,
                );
                for x in [-1.9, 1.9] {
                    self.fire_bowl(Vec3::new(x, 0.0, -2.35));
                }
            }
        }
    }

    fn desert(&mut self, heart: Heart) {
        let fear = heart == Heart::Fear;
        let (brick, wood) = if fear {
            (SCORCHED, BLACK.shade(1.6))
        } else {
            (BRICK, PALM)
        };
        let steps: &[f32] = if fear {
            &[2.05, 1.8, 1.55, 1.3, 1.05]
        } else {
            &[1.75, 1.35, 0.95]
        };
        let rise = 0.34;
        // Brick by brick round the edge of each step, the core last.
        for (s, &half) in steps.iter().enumerate() {
            let when = s as u16 * (450 / steps.len() as u16);
            let y = rise * s as f32;
            let n = (half * 2.0 / 0.48).ceil() as i32;
            let each = half * 2.0 / n as f32;
            for side in 0..4 {
                let turn = Quat::from_rotation_y(side as f32 * PI * 0.5);
                for k in 0..n {
                    if !self.has(when + k as u16 * 8) {
                        continue;
                    }
                    let u = -half + each * (k as f32 + 0.5);
                    let shade = 0.82 + 0.36 * self.rand(k + side * 17, s as i32);
                    self.parts.body.cuboid(
                        turn * Vec3::new(u, y + rise * 0.5, -half + 0.15),
                        Vec3::new(each - 0.02, rise, 0.3),
                        turn,
                        brick.shade(shade),
                    );
                }
            }
            if self.has(when + 60) {
                let core = half - 0.28;
                self.parts.body.block(
                    Vec3::new(-core, y - 0.05, -core),
                    Vec3::new(core, y + rise - 0.015, core),
                    brick.shade(0.9),
                );
            }
        }
        let top = rise * steps.len() as f32;
        // The niche at the back of the top step.
        let (wide, high, back) = if fear {
            (1.9, 2.3, 0.65)
        } else {
            (1.5, 1.35, 0.55)
        };
        let courses = (high / 0.23) as i32;
        for k in 0..courses {
            if !self.has(450 + (k * 200 / courses) as u16) {
                continue;
            }
            let y = top + 0.23 * k as f32;
            let shade = brick.shade(0.85 + 0.3 * self.rand(k, 81));
            let body = &mut self.parts.body;
            body.block(
                Vec3::new(-wide * 0.5, y, back),
                Vec3::new(wide * 0.5, y + 0.22, back + 0.3),
                shade,
            );
            for x in [-1.0, 1.0] {
                body.block(
                    Vec3::new(x * wide * 0.5 - 0.17, y, back - 0.42),
                    Vec3::new(x * wide * 0.5 + 0.17, y + 0.22, back),
                    shade,
                );
            }
        }
        if self.has(660) {
            let lintel = top + 0.23 * courses as f32;
            self.parts.body.block(
                Vec3::new(-wide * 0.5 - 0.25, lintel, back - 0.5),
                Vec3::new(wide * 0.5 + 0.25, lintel + 0.3, back + 0.38),
                brick.shade(1.1),
            );
            // The dark of the niche.
            self.parts.body.block(
                Vec3::new(-wide * 0.5 + 0.17, top, back - 0.04),
                Vec3::new(wide * 0.5 - 0.17, lintel, back),
                brick.shade(0.3),
            );
        }
        match heart {
            Heart::Trust => {
                // Palm beams over the platform, fronds laid on them.
                let eave = 2.75;
                for (k, x) in [-1.55, 1.55].into_iter().enumerate() {
                    for (j, z) in [-1.55, 1.55].into_iter().enumerate() {
                        let when = 620 + (k * 2 + j) as u16 * 25;
                        self.post(Vec3::new(x, 0.0, z), eave, 0.19, PALM, when);
                    }
                    if self.has(740) {
                        props::log(
                            &mut self.parts.body,
                            Vec3::new(x, eave, -1.85),
                            Vec3::new(x, eave, 1.85),
                            0.11,
                        );
                    }
                }
                for k in 0..11 {
                    let z = -1.7 + 0.34 * k as f32;
                    if !self.has(770 + k * 12) || (self.worn && self.rand(k.into(), 82) < 0.3) {
                        continue;
                    }
                    props::log(
                        &mut self.parts.body,
                        Vec3::new(-1.85, eave + 0.16, z),
                        Vec3::new(1.85, eave + 0.16, z),
                        0.065,
                    );
                    let surf = if k % 2 == 0 { FROND } else { FROND.shade(1.35) };
                    if k < 10 && k % 3 != 1 {
                        self.parts.body.cuboid(
                            Vec3::new(0.0, eave + 0.25, z + 0.17),
                            Vec3::new(3.4, 0.035, 0.33),
                            Quat::from_rotation_y(0.03 * (self.rand(k.into(), 83) - 0.5)),
                            surf,
                        );
                    }
                }
                if self.has(860) {
                    for k in 0..12 {
                        let x = -1.6 + 3.2 * k as f32 / 12.0;
                        self.hanging(
                            Vec3::new(x, eave - 0.02, -1.62),
                            Vec3::new(x + 0.25, eave - 0.02, -1.62),
                            0.4,
                            CLOTHS[k % 3],
                            k as i32,
                        );
                    }
                    for (k, x) in [-0.3, 0.3].into_iter().enumerate() {
                        self.parts.body.lathe(
                            Vec3::new(x, top, 0.3),
                            &[
                                (0.0, 0.0),
                                (0.13, 0.0),
                                (0.22, 0.24),
                                (0.09, 0.46),
                                (0.12, 0.52),
                                (0.0, 0.52),
                            ],
                            8,
                            JAR.shade(1.0 + 0.3 * k as f32),
                        );
                    }
                }
                self.lamp(Vec3::new(0.0, top, 0.05));
                for (k, x) in [-0.7, 0.7].into_iter().enumerate() {
                    self.lamp(Vec3::new(x, top - rise, -1.12));
                    self.flowers(Vec3::new(x * 0.75, top, -0.5), 0.2, k as i32);
                }
                for k in 0..8 {
                    let turn = 0.9 + (TAU - 1.8) * k as f32 / 7.0;
                    self.flowers(round(2.35, turn, -0.03), 0.16, k + 3);
                }
            }
            Heart::Fear => {
                if self.has(700) {
                    // Planks shut the niche but for a slit.
                    for k in 0..7 {
                        if k == 3 || (self.worn && k == 5) {
                            continue;
                        }
                        let x = -0.72 + 0.24 * k as f32;
                        self.parts.body.cuboid(
                            Vec3::new(x, top + 1.1, 0.2),
                            Vec3::new(0.22, 2.2, 0.07),
                            Quat::IDENTITY,
                            BLACK.shade(1.0 + self.rand(k, 84)),
                        );
                    }
                }
                // A high screen behind, and palm trunks cut to points.
                for k in 0..17 {
                    if !self.has(600 + k * 14) {
                        continue;
                    }
                    let k = i32::from(k);
                    let turn = PI + (k - 8) as f32 * 0.22;
                    let high = 3.7 + 0.7 * self.rand(k, 85) + if k % 2 == 0 { 0.5 } else { 0.0 };
                    let high = if self.worn && k % 5 == 2 { 2.4 } else { high };
                    let foot = round(2.55, turn, -0.2);
                    let neck = foot.with_y(high - 0.55);
                    self.parts
                        .body
                        .beam(foot, neck, 0.34, 0.34, foot.with_y(0.0), wood);
                    self.parts
                        .body
                        .lathe(neck, &[(0.0, 0.0), (0.21, 0.0), (0.0, 0.6)], 5, BLACK);
                }
                self.stakes(2.95, 2.4, 1.7, 16, 500);
                // A low kerb of dark brick all round, spiked.
                for k in 0..30 {
                    if !self.has(100 + k * 10) || (self.worn && self.rand(k.into(), 86) < 0.07) {
                        continue;
                    }
                    let turn = TAU * (f32::from(k) + 0.5) / 30.0;
                    let q = Quat::from_rotation_y(-turn);
                    self.parts.body.cuboid(
                        round(3.6, turn, 0.3),
                        Vec3::new(0.72, 0.62, 0.34),
                        q,
                        SCORCHED.shade(0.75 + 0.3 * self.rand(k.into(), 87)),
                    );
                    self.parts.body.lathe(
                        round(3.6, turn, 0.6),
                        &[(0.0, 0.0), (0.09, 0.0), (0.0, 0.5)],
                        4,
                        BLACK,
                    );
                }
                self.strips(
                    Vec3::new(-1.2, top + 2.45, 0.1),
                    Vec3::new(1.2, top + 2.45, 0.1),
                    0.8,
                    &DREAD,
                    920,
                    5,
                );
                for x in [-1.7, 1.7] {
                    self.fire_bowl(Vec3::new(x, 0.0, -2.6));
                }
            }
        }
    }

    fn woods(&mut self, heart: Heart) {
        let fear = heart == Heart::Fear;
        let (high, r, bark) = if fear {
            (4.6, 1.15, CHARRED)
        } else {
            (3.3, 0.95, BARK)
        };
        // The hollow trunk: staves round a dark middle, open to the front.
        const STAVES: i32 = 15;
        for k in 0..STAVES {
            let turn = TAU * k as f32 / STAVES as f32;
            let front = turn.cos() > 0.82;
            let jag = self.rand(k, 91);
            let top = high * (0.82 + 0.3 * jag);
            // Over the mouth the wood begins higher up.
            let from = if front {
                if fear { 2.5 } else { 2.0 }
            } else {
                -0.1
            };
            // Grown in three lifts.
            let lifts = (1..=3).filter(|l| self.has(100 + l * 170)).count();
            if lifts == 0 {
                continue;
            }
            let up = from + (top - from) * lifts as f32 / 3.0;
            let foot = round(r + 0.12, turn, from.max(-0.1));
            let head = round(r - 0.06, turn, up);
            let wide = TAU * r / STAVES as f32 * 1.08;
            let out = round(1.0, turn, 0.0);
            let surf = bark.shade(0.85 + 0.3 * self.rand(k, 92));
            self.parts.body.beam(foot, head, wide, 0.24, out, surf);
            if !front {
                // Dark within, so that the mouth reads as a hollow.
                let inward = out * -0.13;
                self.parts.body.beam(
                    foot + inward,
                    head.lerp(foot, 0.08) + inward,
                    wide * 0.85,
                    0.04,
                    out,
                    HEARTWOOD.shade(0.3),
                );
            }
            if lifts == 3 && !self.worn {
                // A splinter, longer and sharper for fear.
                let spike = if fear { 0.9 } else { 0.3 } * self.rand(k, 93);
                let mut point = Shell::default();
                point.lathe(
                    Vec3::ZERO,
                    &[(0.0, 0.0), (0.16, 0.0), (0.0, 0.15 + spike)],
                    4,
                    surf,
                );
                self.parts
                    .body
                    .place(&point, Transform::from_translation(head - Vec3::Y * 0.04));
            }
        }
        if self.has(200) {
            // Black inside, and the floor of the hollow.
            self.parts.body.lathe(
                Vec3::ZERO,
                &[(0.0, -0.05), (r, -0.05), (r, 0.3), (0.0, 0.3)],
                STAVES as u32,
                HEARTWOOD,
            );
        }
        // Roots.
        for k in 0..7 {
            if !self.has(k as u16 * 14) {
                continue;
            }
            let turn = 0.75 + (TAU - 1.5) * k as f32 / 6.0;
            let reach = 1.75 + 0.2 * self.rand(k, 94);
            props::log(
                &mut self.parts.body,
                round(r - 0.1, turn, 0.45),
                round(reach, turn + 0.1, -0.08),
                0.15,
            );
        }
        // The shingle hood over the mouth.
        if self.has(760) {
            let y = if fear { 2.65 } else { 2.15 };
            let z = -r - 0.05;
            let courses = if self.worn { 2 } else { 3 };
            for side in [-1.0, 1.0] {
                for k in 0..courses {
                    let t = (k as f32 + 0.5) / 3.0;
                    let x = side * (1.0 - t) * 1.0;
                    let at = Vec3::new(x, y - 0.05 + t * 0.75, z - 0.22);
                    let slope = Quat::from_rotation_z(-side * 0.64);
                    self.parts.body.cuboid(
                        at,
                        Vec3::new(0.52, 0.09, 0.8),
                        slope,
                        if fear {
                            SHINGLE.shade(0.3)
                        } else {
                            SHINGLE.shade(1.3 - 0.15 * k as f32)
                        },
                    );
                }
            }
        }
        if fear {
            // The mouth barred, a high black screen of rails behind.
            if self.has(720) {
                for k in 0..5 {
                    let x = -0.48 + 0.24 * k as f32;
                    let z = -(r * r - x * x).sqrt() - 0.08;
                    let foot = Vec3::new(x, 0.0, z);
                    self.parts
                        .body
                        .beam(foot, foot.with_y(2.55), 0.08, 0.08, Vec3::Z, BLACK);
                }
            }
            for k in 0..5 {
                let turn = PI + (k - 2) as f32 * 0.62;
                let (a, b) = (round(2.3, turn - 0.27, 3.4), round(2.3, turn + 0.27, 3.4));
                let when = 560 + k as u16 * 30;
                for end in [a, b] {
                    self.post(end.with_y(0.0), 3.9, 0.16, BLACK.shade(1.5), when);
                }
                self.strips(a, b, 2.1, &DREAD, when.max(900), k + 7);
            }
            self.stakes(2.7, 1.7, 1.9, 22, 420);
            // A kerb of black logs on stumps, all round.
            for k in 0..14 {
                if !self.has(60 + k * 22) {
                    continue;
                }
                let turn = TAU * f32::from(k) / 14.0;
                let next = turn + TAU / 14.0;
                let a = round(3.6, turn, 0.55);
                let mut b = round(3.6, next, 0.55);
                if self.worn && k % 6 == 3 {
                    b.y = 0.1;
                }
                let body = &mut self.parts.body;
                body.beam(a.with_y(-0.2), a.with_y(0.72), 0.3, 0.3, Vec3::Z, CHARRED);
                body.beam(a, b, 0.26, 0.26, Vec3::Y, CHARRED.shade(1.3));
            }
            for x in [-1.75, 1.75] {
                self.fire_bowl(Vec3::new(x, 0.0, -2.35));
            }
        } else {
            // A rail on either side of the trunk, hung with bright strips.
            for (k, side) in [-1.0, 1.0].into_iter().enumerate() {
                let a = Vec3::new(side * 1.45, 1.75, -0.7);
                let b = Vec3::new(side * 2.65, 1.75, 0.15);
                let when = 650 + k as u16 * 60;
                for end in [a, b] {
                    self.post(end.with_y(0.0), 1.85, 0.12, SILVERED, when);
                }
                self.strips(a, b, 0.85, &CLOTHS, when.max(800), k as i32 + 1);
            }
            for k in 0..10 {
                let turn = 0.6 + (TAU - 1.2) * k as f32 / 9.0;
                self.flowers(round(1.65, turn, -0.03), 0.17, k);
            }
            for x in [-0.95, 0.95] {
                self.lamp(Vec3::new(x, 0.0, -1.35));
            }
            self.lamp(Vec3::new(0.0, 0.3, -0.75));
        }
    }

    /// An antler from `at`, rising and spreading to the side `side`.
    fn antler(&mut self, at: Vec3, side: f32, size: f32, surf: Surf) {
        let p = |x: f32, y: f32, z: f32| at + Vec3::new(x * side, y, z) * size;
        let beam = [
            p(0.0, 0.0, 0.0),
            p(0.45, 0.3, 0.05),
            p(0.75, 0.72, 0.02),
            p(0.68, 1.2, -0.1),
        ];
        let body = &mut self.parts.body;
        for (k, w) in beam.windows(2).enumerate() {
            let thick = (0.13 - 0.028 * k as f32) * size;
            body.beam(w[0], w[1], thick, thick, Vec3::Z, surf);
        }
        for (from, to) in [
            (beam[1], p(0.4, 0.75, -0.2)),
            (beam[2], p(1.15, 0.95, -0.05)),
            (beam[2], p(0.45, 1.05, 0.15)),
        ] {
            body.beam(from, to, 0.07 * size, 0.07 * size, Vec3::Z, surf);
        }
    }

    fn snow(&mut self, heart: Heart) {
        let fear = heart == Heart::Fear;
        let (high, r, rock) = if fear {
            (3.5, 1.3, DARK_ROCK.shade(1.25))
        } else {
            (2.25, 0.95, ROCK)
        };
        // The cairn, course by course.
        let courses = f32::ceil(high / 0.3) as i32;
        for k in 0..courses {
            if !self.has((k * 600 / courses) as u16) {
                continue;
            }
            let t = k as f32 / courses as f32;
            let wide = r * (1.0 - 0.7 * t);
            let y = high * t + 0.16;
            let n = ((wide * TAU / 0.55).round() as i32).max(3);
            for j in 0..n {
                let turn = TAU * (j as f32 + 0.5 * (k % 2) as f32) / n as f32;
                let at = round(wide * 0.68, turn, y);
                let size = Vec3::new(wide.min(0.66), 0.38, wide.min(0.55));
                self.stone(at, size, -turn, rock, k * 23 + j);
            }
        }
        if self.has(620) {
            let crown = Vec3::Y * (high - 0.1);
            self.stone(crown + Vec3::Y * 0.12, Vec3::splat(0.42), 0.5, rock, 997);
            let size = if fear { 1.25 } else { 0.85 };
            for side in [-1.0, 1.0] {
                let surf = if fear { ANTLER.shade(0.55) } else { ANTLER };
                self.antler(crown + Vec3::new(side * 0.1, 0.2, 0.0), side, size, surf);
                if fear {
                    let low = Vec3::new(side * 0.55, high * 0.62, -0.25);
                    self.antler(low, side, 0.9, surf);
                }
            }
        }
        // The windbreak of hides on poles, behind for trust, nearly all round
        // for fear.
        let (bays, step, at, tall) = if fear {
            (8, 0.63, 2.45, 2.6)
        } else {
            (4, 0.55, 2.05, 1.3)
        };
        for k in 0..bays {
            let turn = PI + (k as f32 - (bays - 1) as f32 * 0.5) * step;
            let a = round(at, turn - step * 0.5, 0.0);
            let b = round(at, turn + step * 0.5, 0.0);
            let when = 560 + k as u16 * 30;
            let wood = if fear { BLACK.shade(1.6) } else { SILVERED };
            for end in [a, b] {
                self.post(end, tall + 0.35, 0.11, wood, when);
            }
            if !self.has(when + 120) || (self.worn && k == 1) {
                continue;
            }
            let hide = if fear { DARK_HIDE } else { HIDE };
            let hide = hide.shade(0.8 + 0.4 * self.rand(k, 95));
            let slack = if self.worn { 0.3 } else { 0.0 };
            let up = |p: Vec3, t: f32, y: f32| p.lerp(a.lerp(b, 0.5), t).with_y(y);
            self.parts.body.leaf(
                [
                    up(a, 0.08, 0.18),
                    up(b, 0.08, 0.22),
                    up(b, 0.1, tall - slack),
                    up(a.lerp(b, 0.5), 0.0, tall + 0.18 - slack * 2.0),
                    up(a, 0.1, tall),
                ],
                hide,
            );
            self.parts.body.beam(
                a.with_y(tall + 0.24),
                b.with_y(tall + 0.24),
                0.06,
                0.06,
                Vec3::Y,
                wood,
            );
        }
        if fear {
            self.stakes(2.85, 2.0, 2.0, 20, 420);
            // A kerb of boulders all round.
            self.ring(3.6, 0.0, Vec3::new(0.7, 0.75, 0.55), DARK_ROCK, 80, 420);
            self.strips(
                Vec3::new(-0.9, 2.45, -1.35),
                Vec3::new(0.9, 2.45, -1.35),
                0.7,
                &DREAD,
                920,
                11,
            );
            for x in [-0.95, 0.95] {
                self.post(Vec3::new(x, 0.0, -1.35), 2.55, 0.14, BLACK, 900);
            }
            for x in [-1.85, 1.85] {
                self.fire_bowl(Vec3::new(x, 0.0, -2.35));
            }
        } else {
            self.ring(
                1.55,
                1.7,
                Vec3::new(0.34, 0.2, 0.28),
                ROCK.shade(1.2),
                0,
                200,
            );
            // Flags on lines from the crown to two poles.
            for (k, side) in [-1.0, 1.0].into_iter().enumerate() {
                let end = Vec3::new(side * 2.55, 1.35, -0.75);
                self.post(end.with_y(0.0), 1.4, 0.1, SILVERED, 800);
                if self.has(860) && self.tended() {
                    let top = Vec3::Y * (high + 0.1);
                    self.parts
                        .body
                        .beam(top, end, 0.025, 0.025, Vec3::Y, SILVERED);
                    for j in 1..9 {
                        let n = (k * 9 + j) as i32;
                        let a = top.lerp(end, j as f32 / 9.5);
                        let b = top.lerp(end, (j as f32 + 0.65) / 9.5);
                        self.hanging(a, b, 0.36, CLOTHS[(n as usize) % 4], n);
                    }
                }
            }
            for k in 0..9 {
                let turn = 1.0 + (TAU - 2.0) * k as f32 / 8.0;
                self.flowers(round(1.72, turn, -0.03), 0.14, k);
            }
            for x in [-0.95, 0.95] {
                self.lamp(Vec3::new(x * 1.5, 0.0, -1.1));
            }
        }
    }

    /// Stakes, cord and heaps of what it will be built of.
    fn site(&mut self, land: Homeland, heart: Heart) {
        let r = if heart == Heart::Fear { 3.9 } else { 2.6 };
        for k in 0..12 {
            let turn = TAU * k as f32 / 12.0;
            self.post(round(r + 0.3, turn, 0.0), 0.55, 0.09, SILVERED, 0);
            if heart == Heart::Trust || k % 2 == 0 {
                let a = round(r + 0.3, turn, 0.42);
                let b = round(r + 0.3, turn + TAU / 12.0, 0.42);
                self.parts
                    .body
                    .beam(a, b, 0.03, 0.03, Vec3::Y, SILVERED.shade(1.4));
            }
        }
        let body = &mut self.parts.body;
        let wood = Vec3::new(r + 1.1, 0.0, 0.6);
        for k in 0..5 {
            let y = if k < 3 { 0.13 } else { 0.34 };
            let x = wood.x + 0.25 * (k % 3) as f32 + if k < 3 { 0.0 } else { 0.12 };
            props::log(
                body,
                Vec3::new(x, y, wood.z - 1.1),
                Vec3::new(x, y, wood.z + 1.1),
                0.12,
            );
        }
        let stuff = match land {
            Homeland::Desert => BRICK,
            _ => ROCK,
        };
        for k in 0..14 {
            let off = Vec3::new(self.rand(k, 101) - 0.5, 0.0, self.rand(k, 102) - 0.5) * 1.5;
            let at = Vec3::new(-r - 1.2, 0.14 + 0.2 * f32::from(u8::from(k % 3 == 0)), 0.3) + off;
            self.stone(
                at,
                Vec3::new(0.44, 0.28, 0.34),
                self.rand(k, 103) * 3.0,
                stuff,
                k,
            );
        }
    }

    /// What grows and lies about a shrine nobody tends.
    fn weeds(&mut self, n: i32, far: f32) {
        for k in 0..n {
            let turn = TAU * self.rand(k, 111);
            let at = round(1.2 + (far - 1.2) * self.rand(k, 112), turn, -0.03);
            let surf = if k % 3 == 0 { DEAD } else { WEED };
            let tall = 0.25 + 0.3 * self.rand(k, 113);
            props::tuft(&mut self.parts.body, at, tall, 0.22, 9, 0.035, surf, k);
        }
    }

    fn ruin(&mut self, land: Homeland, heart: Heart) {
        let fear = heart == Heart::Fear;
        let dark = if fear { 0.7 } else { 1.0 };
        let (stone, wood) = match (land, heart) {
            (Homeland::Desert, _) => (BRICK.shade(dark * 0.85), PALM.shade(dark)),
            (_, Heart::Trust) => (ROCK.shade(0.75), SILVERED.shade(0.55)),
            (_, Heart::Fear) => (DARK_ROCK.shade(1.2), BLACK.shade(1.8)),
        };
        // The stump of what stood in the middle.
        match land {
            Homeland::Woods => {
                let bark = if fear { CHARRED } else { BARK };
                for k in 0..15 {
                    let turn = TAU * k as f32 / 15.0;
                    let up = 0.3 + 1.1 * self.rand(k, 121) * self.rand(k, 122);
                    let foot = round(1.1, turn, -0.1);
                    let head = round(1.0, turn, up);
                    self.parts.body.beam(
                        foot,
                        head,
                        0.42,
                        0.22,
                        round(1.0, turn, 0.0),
                        bark.shade(0.8),
                    );
                }
            }
            Homeland::Desert => {
                for k in 0..26 {
                    let x = 0.5 * (k % 6) as f32 - 1.25;
                    let z = 0.52 * (k / 6) as f32 - 1.0;
                    let high = 0.15 + 0.55 * self.rand(k, 123);
                    self.parts.body.block(
                        Vec3::new(x - 0.23, -0.05, z - 0.24),
                        Vec3::new(x + 0.23, high, z + 0.24),
                        stone.shade(0.8 + 0.4 * self.rand(k, 124)),
                    );
                }
            }
            _ => {
                for k in 0..16 {
                    let turn = TAU * self.rand(k, 125);
                    let out = 0.9 * self.rand(k, 126).sqrt();
                    let at = round(out, turn, 0.15 + 0.5 * (0.9 - out) * self.rand(k, 127));
                    self.stone(at, Vec3::new(0.55, 0.36, 0.45), turn * 2.0, stone, k);
                }
            }
        }
        // Fallen timbers.
        for k in 0..5 {
            let turn = TAU * (k as f32 + 0.6 * self.rand(k, 128)) / 5.0;
            let a = round(
                0.5 + self.rand(k, 129),
                turn,
                0.55 * self.rand(k, 130) + 0.1,
            );
            let b = round(2.6, turn + 0.5, 0.06);
            self.parts.body.beam(a, b, 0.17, 0.17, Vec3::Y, wood);
        }
        // Stumps of the stakes and what is left of the kerb.
        if fear {
            for k in 0..30 {
                if self.rand(k, 131) < 0.45 {
                    continue;
                }
                let turn = TAU * (k as f32 + 0.5) / 30.0;
                let at = round(3.6, turn, 0.16);
                self.stone(at, Vec3::new(0.62, 0.45, 0.4), -turn, stone, k + 200);
                if k % 2 == 0 {
                    let high = 0.3 + 0.7 * self.rand(k, 132);
                    self.post(round(2.8, turn, 0.0), high, 0.15, wood, 0);
                }
            }
        }
        for k in 0..18 {
            let turn = TAU * self.rand(k, 133);
            let at = round(1.0 + 1.0 * self.rand(k, 134), turn, 0.08);
            self.stone(at, Vec3::new(0.35, 0.22, 0.28), turn, stone, k + 300);
        }
        self.weeds(34, 3.4);
    }

    /// The same shape in a few boxes and cones: what tells the two hearts
    /// apart from far off.
    fn far(&mut self, land: Homeland, heart: Heart) {
        let fear = heart == Heart::Fear;
        let far = &mut self.parts.far;
        let cone = |far: &mut Shell, y: f32, r: f32, top: f32, sides: u32, surf: Surf| {
            far.lathe(Vec3::ZERO, &[(0.0, y), (r, y), (0.0, top)], sides, surf);
        };
        let post = |far: &mut Shell, at: Vec3, high: f32, wide: f32, surf: Surf| {
            far.cuboid(
                at.with_y(high * 0.5),
                Vec3::new(wide, high, wide),
                Quat::IDENTITY,
                surf,
            );
        };
        match land {
            Homeland::Valley => {
                let (half, eave, rise, roof) = if fear {
                    (1.25, 3.0, 2.1, SOOTED)
                } else {
                    (1.12, 2.3, 1.25, THATCH)
                };
                if fear {
                    far.block(
                        Vec3::new(-half, 0.0, -half),
                        Vec3::new(half, eave, half),
                        BLACK,
                    );
                } else {
                    post(far, Vec3::ZERO, 1.55, 0.6, DRESSED);
                    for (x, z) in [(-half, -half), (half, -half), (half, half), (-half, half)] {
                        post(far, Vec3::new(x, 0.0, z), eave, 0.2, OAK);
                    }
                }
                let mut top = Shell::default();
                cone(
                    &mut top,
                    eave - 0.08,
                    (half + 0.45) * std::f32::consts::SQRT_2,
                    eave + rise,
                    4,
                    roof,
                );
                far.place(
                    &top,
                    Transform::from_rotation(Quat::from_rotation_y(PI / 4.0)),
                );
            }
            Homeland::Desert => {
                let (half, top, brick) = if fear {
                    (2.05, 1.7, SCORCHED)
                } else {
                    (1.75, 1.0, BRICK)
                };
                far.block(
                    Vec3::new(-half, 0.0, -half),
                    Vec3::new(half, top * 0.5, half),
                    brick,
                );
                far.block(
                    Vec3::new(-half * 0.6, 0.0, -half * 0.6),
                    Vec3::new(half * 0.6, top, half * 0.6),
                    brick,
                );
                let niche = if fear { 2.55 } else { 1.65 };
                far.block(
                    Vec3::new(-1.0, top, 0.3),
                    Vec3::new(1.0, top + niche, 0.9),
                    brick,
                );
                if fear {
                    for k in 0..7 {
                        let turn = PI + (k - 3) as f32 * 0.55;
                        post(far, round(2.55, turn, 0.0), 4.4, 0.45, BLACK);
                    }
                } else {
                    far.block(Vec3::new(-1.8, 2.75, -1.7), Vec3::new(1.8, 3.0, 1.7), FROND);
                    for x in [-1.55, 1.55] {
                        post(far, Vec3::new(x, 0.0, -1.55), 2.75, 0.2, PALM);
                    }
                }
            }
            Homeland::Woods => {
                let (high, r, bark) = if fear {
                    (4.6, 1.2, CHARRED)
                } else {
                    (3.3, 1.0, BARK)
                };
                far.lathe(
                    Vec3::ZERO,
                    &[(0.0, 0.0), (r, 0.0), (r * 0.9, high), (0.0, high)],
                    8,
                    bark,
                );
                if fear {
                    for k in 0..5 {
                        let turn = PI + (k - 2) as f32 * 0.62;
                        let a = round(2.3, turn - 0.27, 3.4);
                        let b = round(2.3, turn + 0.27, 3.4);
                        let low = Vec3::Y * 2.0;
                        far.leaf([a, a - low, b - low, b], cloth(DREAD[(k % 2) as usize]));
                    }
                } else {
                    for side in [-1.0, 1.0] {
                        let a = Vec3::new(side * 1.45, 1.75, -0.7);
                        let b = Vec3::new(side * 2.65, 1.75, 0.15);
                        for (k, tint) in CLOTHS.into_iter().enumerate() {
                            let p = a.lerp(b, k as f32 / 4.0);
                            let q = a.lerp(b, (k + 1) as f32 / 4.0);
                            let low = Vec3::Y * 0.8;
                            far.leaf([p, p - low, q - low, q], cloth(tint));
                        }
                    }
                }
            }
            Homeland::Snow => {
                let (high, r, rock) = if fear {
                    (3.5, 1.3, DARK_ROCK)
                } else {
                    (2.25, 0.95, ROCK)
                };
                cone(far, 0.0, r, high + 0.3, 7, rock);
                let horn = if fear { 1.25 } else { 0.85 };
                for side in [-1.0, 1.0] {
                    far.beam(
                        Vec3::Y * high,
                        Vec3::new(side * horn * 0.8, high + horn, 0.0),
                        0.14,
                        0.14,
                        Vec3::Z,
                        ANTLER,
                    );
                }
                let (bays, step, at, tall, hide) = if fear {
                    (8, 0.63, 2.45, 2.6, DARK_HIDE)
                } else {
                    (4, 0.55, 2.05, 1.3, HIDE)
                };
                for k in 0..bays {
                    let turn = PI + (k as f32 - (bays - 1) as f32 * 0.5) * step;
                    let a = round(at, turn - step * 0.5, tall);
                    let b = round(at, turn + step * 0.5, tall);
                    far.leaf([a, a.with_y(0.2), b.with_y(0.2), b], hide);
                }
            }
        }
        if fear {
            let stake = match land {
                Homeland::Desert => SCORCHED,
                _ => DARK_ROCK,
            };
            for k in 0..12 {
                let turn = TAU * k as f32 / 12.0;
                far.cuboid(
                    round(3.6, turn, 0.3),
                    Vec3::new(1.7, 0.6, 0.35),
                    Quat::from_rotation_y(-turn),
                    stake,
                );
                if land != Homeland::Desert && k != 0 {
                    far.beam(
                        round(2.7, turn, 0.0),
                        round(3.1, turn, 2.2),
                        0.16,
                        0.16,
                        Vec3::Z,
                        BLACK,
                    );
                }
            }
        }
    }
}

/// One shrine, its front towards -z, on ground level 0, within [`REACH_M`].
pub fn shrine(land: Homeland, heart: Heart, shape: Shape, seed: u64) -> Parts {
    let (done, whole) = match shape {
        Shape::Rising(done) => (done.min(1000), false),
        _ => (1000, true),
    };
    let mut b = Builder {
        parts: Parts {
            body: Shell::default(),
            glass: Shell::default(),
            far: Shell::default(),
            embers: Shell::default(),
            smoke: None,
        },
        done,
        whole,
        worn: shape == Shape::Worn,
        // Both halves of the seed count.
        seed: (seed ^ (seed >> 32)) as i32,
    };
    if shape == Shape::Ruined {
        b.ruin(land, heart);
        return b.parts;
    }
    match land {
        Homeland::Valley => b.valley(heart),
        Homeland::Desert => b.desert(heart),
        Homeland::Woods => b.woods(heart),
        Homeland::Snow => b.snow(heart),
    }
    let places = offerings(land, heart);
    let slab = match (land, heart) {
        (Homeland::Desert, Heart::Trust) => BRICK,
        (_, Heart::Trust) => DRESSED,
        (_, Heart::Fear) => DARK_ROCK.shade(1.7),
    };
    b.slabs(&places, slab, 300);
    if !whole {
        b.site(land, heart);
        return b.parts;
    }
    if b.worn {
        b.weeds(16, 2.6);
        // Weathered and greened from the ground up.
        b.parts.body.stain(|p| {
            let damp = (1.0 - p.y / 1.6).clamp(0.0, 1.0);
            Vec3::new(0.82, 0.86, 0.8).lerp(Vec3::new(0.62, 0.8, 0.52), damp)
        });
    } else if heart == Heart::Fear {
        // Soot from the fires, thickest high up.
        b.parts.body.stain(|p| {
            let soot = (p.y / 3.5).clamp(0.0, 1.0);
            Vec3::splat(1.0 - 0.35 * soot)
        });
    }
    b.far(land, heart);
    b.parts
}

/// Where offerings lie, on flat stones: up to 12 places.
pub fn offerings(land: Homeland, heart: Heart) -> Vec<Vec3> {
    let (r, spread, n, y) = match (land, heart) {
        // Before the carved stone, inside the ring.
        (Homeland::Valley, Heart::Trust) => (1.3, 1.9, 4, 0.22),
        (Homeland::Desert, Heart::Trust) => (2.25, 1.1, 5, 0.3),
        (Homeland::Woods, Heart::Trust) => (1.85, 1.6, 6, 0.2),
        (Homeland::Snow, Heart::Trust) => (1.6, 1.3, 5, 0.22),
        // Outside the kerb, which nobody crosses.
        (_, Heart::Fear) => (4.15, 1.6, 7, 0.14),
    };
    (0..n)
        .map(|k| {
            let turn = spread * (k as f32 / (n - 1) as f32 - 0.5);
            round(r, turn, y)
        })
        .collect()
}

/// Where people stand to pray and which way they look: `(x, z)` and the turn
/// about +y that faces +z to the middle. Up to 24, the front ones first.
pub fn places(_land: Homeland, heart: Heart) -> Vec<(Vec2, f32)> {
    // Rows: how far out, how many, and how far round they reach.
    let rows: [(f32, i32, f32); 3] = match heart {
        Heart::Trust => [(2.9, 6, 2.0), (3.9, 8, 2.5), (5.0, 10, 2.8)],
        Heart::Fear => [(4.75, 8, 2.1), (5.55, 8, 2.2), (6.35, 8, 2.3)],
    };
    rows.into_iter()
        .flat_map(|(r, n, spread)| {
            (0..n).map(move |k| {
                let turn = spread * (k as f32 / (n - 1) as f32 - 0.5);
                let p = round(r, turn, 0.0);
                (Vec2::new(p.x, p.z), (-p.x).atan2(-p.z))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    const HEARTS: [Heart; 2] = [Heart::Trust, Heart::Fear];
    const SHAPES: [Shape; 7] = [
        Shape::Rising(0),
        Shape::Rising(500),
        Shape::Rising(1000),
        Shape::Standing,
        Shape::Worn,
        Shape::Ruined,
        Shape::Rising(u16::MAX),
    ];

    fn every() -> impl Iterator<Item = (Homeland, Heart)> {
        Homeland::ALL
            .into_iter()
            .flat_map(|land| HEARTS.map(|heart| (land, heart)))
    }

    fn corners(shell: Shell) -> Vec<Vec3> {
        match shell.mesh().attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => {
                p.iter().copied().map(Vec3::from).collect()
            }
            _ => Vec::new(),
        }
    }

    fn whole(land: Homeland, heart: Heart, shape: Shape) -> Parts {
        shrine(land, heart, shape, 7)
    }

    fn top(land: Homeland, heart: Heart, shape: Shape) -> f32 {
        whole(land, heart, shape).body.bounds().1.y
    }

    #[test]
    fn every_shrine_is_a_sound_mesh_within_reach_and_budget() {
        for (land, heart) in every() {
            for shape in SHAPES {
                let p = whole(land, heart, shape);
                let tag = format!("{land} {heart:?} {shape:?}");
                let triangles = p.body.triangles() + p.glass.triangles() + p.embers.triangles();
                println!("{tag}: {triangles} + far {}", p.far.triangles());
                assert!(p.body.triangles() > 100 && triangles < 12_000, "{tag}");
                let finished = matches!(shape, Shape::Standing | Shape::Worn);
                if finished {
                    assert!((8..900).contains(&p.far.triangles()), "{tag}");
                } else {
                    assert!(p.far.is_empty(), "{tag}");
                }
                for shell in [p.body, p.glass, p.far, p.embers] {
                    for at in corners(shell) {
                        assert!(at.is_finite(), "{tag}");
                        assert!(at.xz().length() <= REACH_M, "{tag}: {at}");
                        assert!(at.y > -0.8 && at.y < 8.0, "{tag}: {at}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_rising_shrine_only_grows_and_a_ruin_is_low() {
        for (land, heart) in every() {
            let (mut high, mut many) = (0.0, 0);
            for done in (0..=1000).step_by(25) {
                let body = whole(land, heart, Shape::Rising(done)).body;
                let (now, n) = (body.bounds().1.y, body.triangles());
                assert!(
                    now >= high - 1e-3,
                    "{land} {heart:?} {done}: {now} < {high}"
                );
                assert!(n >= many, "{land} {heart:?} {done}: loses parts");
                (high, many) = (now, n);
            }
            let standing = top(land, heart, Shape::Standing);
            assert!(top(land, heart, Shape::Rising(0)) < 1.0, "{land} {heart:?}");
            assert!(high > standing - 0.7, "{land} {heart:?}: {high} {standing}");
            let ruin = top(land, heart, Shape::Ruined);
            assert!(ruin < standing - 0.8, "{land} {heart:?}: {ruin} {standing}");
        }
    }

    #[test]
    fn fear_stands_higher_than_trust_and_darker() {
        let light = |shell: Shell| {
            let mesh = shell.mesh();
            let Some(VertexAttributeValues::Float32x4(c)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
            else {
                return 0.0;
            };
            c.iter().map(|c| c[0] + c[1] + c[2]).sum::<f32>() / c.len() as f32
        };
        for land in Homeland::ALL {
            let [trust, fear] = HEARTS.map(|h| top(land, h, Shape::Standing));
            assert!(fear > trust + 0.8, "{land}: {fear} {trust}");
            let [trust, fear] = HEARTS.map(|h| whole(land, h, Shape::Standing));
            assert!(fear.smoke.is_some() && trust.smoke.is_none(), "{land}");
            assert!(!trust.glass.is_empty() && fear.glass.is_empty(), "{land}");
            let (trust, fear) = (light(trust.body), light(fear.body));
            assert!(fear < trust * 0.65, "{land}: {fear} {trust}");
        }
    }

    #[test]
    fn people_and_offerings_are_clear_of_the_stones() {
        for (land, heart) in every() {
            let lie = offerings(land, heart);
            let stand = places(land, heart);
            assert!((1..=12).contains(&lie.len()));
            assert!((1..=24).contains(&stand.len()));
            for shape in [Shape::Standing, Shape::Worn] {
                let body = whole(land, heart, shape).body;
                let crosses = |a: Vec3, b: Vec3| body.hides(a, b) || body.hides(b, a);
                for (k, &(at, turn)) in stand.iter().enumerate() {
                    assert!((2.0..=6.5).contains(&at.length()), "{land} {heart:?} {at}");
                    let ahead = Quat::from_rotation_y(turn) * Vec3::Z;
                    assert!(ahead.xz().dot(-at.normalize()) > 0.999, "{land} {heart:?}");
                    for &(other, _) in &stand[..k] {
                        assert!(at.distance(other) > 0.55, "{land} {heart:?}: {at} {other}");
                    }
                    let foot = Vec3::new(at.x, 0.0, at.y);
                    for y in [0.45, 0.9, 1.4] {
                        for way in [Vec3::X, Vec3::Z, Vec3::new(0.7, 0.0, 0.7)] {
                            let mid = foot + Vec3::Y * y;
                            assert!(
                                !crosses(mid - way * 0.25, mid + way * 0.25),
                                "{land} {heart:?} {shape:?}: somebody in the stones at {at}"
                            );
                        }
                    }
                }
                for &at in &lie {
                    assert!(
                        !crosses(at + Vec3::Y * 0.02, at + Vec3::Y * 0.3),
                        "{land} {heart:?} {shape:?}: an offering buried at {at}"
                    );
                    // And there is a stone under it.
                    assert!(body.hides(at + Vec3::Y * 0.05, at - Vec3::Y * 0.05));
                }
            }
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_mesh() {
        for (land, heart) in every() {
            let at = |seed| corners(shrine(land, heart, Shape::Standing, seed).body);
            assert_eq!(at(3), at(3), "{land} {heart:?}");
            assert_ne!(at(3), at(4), "{land} {heart:?}");
        }
    }

    #[test]
    fn nothing_is_seen_through_from_behind() {
        for (land, heart) in every() {
            for shape in SHAPES {
                let p = whole(land, heart, shape);
                for shell in [p.body, p.far] {
                    // Whatever hides one end from the other does so both ways.
                    for k in 0..90 {
                        let turn = TAU * k as f32 / 90.0;
                        for (y, skew) in [(0.31, 0.0), (1.13, 0.4), (2.27, -0.3), (3.3, 0.15)] {
                            let a = round(8.0, turn, y);
                            let b = round(8.0, turn + PI + skew, y + 0.07);
                            assert_eq!(
                                shell.hides(a, b),
                                shell.hides(b, a),
                                "{land} {heart:?} {shape:?}: from {a} to {b}"
                            );
                        }
                    }
                }
            }
        }
    }
}
