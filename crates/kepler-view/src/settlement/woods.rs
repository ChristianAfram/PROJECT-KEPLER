//! The clearing: log houses with notched corners and moss in the joints, under
//! shingle, plank or birch-bark roofs, with stone chimneys; split-rail fences,
//! much firewood, stumps, and a store raised on posts.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use super::cottage::{self, ATTIC, DRESSED, House, OAK, RUBBLE, SINK_M};
use super::lands::Bin;
use super::mesh::{Shell, Surf, hash, noise};
use super::plan::{Cover, Shape};
use super::props::{self, Prop};
use super::roof::Roof;
use super::wall::{self, Age, Hole, Trim, Wall};
use super::works::{self, CRIB_HALF};
use super::yard::{self, Item};
use crate::scans::Scan;

/// Round logs, peeled and weathered: new, brown and silvered.
const LOGS: [[f32; 3]; 3] = [[2.3, 2.0, 1.55], [1.5, 1.45, 1.4], [2.3, 2.35, 2.3]];
const END_GRAIN: Surf = Surf::new(Scan::Clay, 0.6, [1.7, 1.9, 2.1]);
const FRAME: Surf = Surf::new(Scan::Planks, 1.4, [2.6, 2.3, 1.9]);
const SPLIT: Surf = Surf::new(Scan::Planks, 1.6, [1.9, 1.8, 1.65]);
const SHINGLE: Surf = Surf::new(Scan::Shingles, 2.1, [0.5, 0.46, 0.42]);
const PLANK_ROOF: Surf = Surf::new(Scan::Planks, 2.4, [1.35, 1.25, 1.15]);
const BIRCH: Surf = Surf::new(Scan::Planks, 2.0, [3.6, 3.4, 3.0]);
const BARK: Surf = Surf::new(Scan::Bark, 0.9, [1.2, 1.15, 1.1]);
const WATER: Surf = Surf::new(Scan::Clay, 2.0, [0.08, 0.14, 0.18]);
/// The tint of moss on a grey or brown surface.
const MOSS: Vec3 = Vec3::new(0.6, 1.15, 0.4);

/// Thickness of a log, as it shows.
const LOG_M: f32 = 0.27;
/// How far log ends stand out past a corner.
const NOTCH_M: f32 = 0.24;
const DOOR_M: f32 = 1.85;

pub const WORKSHOP_SMOKE: Vec3 = Vec3::new(-3.0, 5.2, -1.7);
pub const BIN: Bin = Bin {
    half: Vec2::new(CRIB_HALF.x - 0.3, CRIB_HALF.y - 0.3),
    base: 1.7,
    height: 4.8,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Roofing {
    Shingle,
    Plank,
    Bark,
}

fn roofing(shape: Shape) -> Roofing {
    [
        Roofing::Shingle,
        Roofing::Plank,
        Roofing::Bark,
        Roofing::Shingle,
    ][(shape.variant / 3 + shape.variant) % 4]
}

fn timber(shape: Shape) -> Surf {
    let surf = Surf::new(Scan::Planks, 2.0, LOGS[shape.variant % 3]);
    if shape.lived() {
        surf
    } else {
        Surf::new(Scan::Planks, 2.0, [1.9, 2.0, 2.0])
    }
}

/// Half a round log from `a` to `b`, bulging towards `out`: dark in the joint
/// below, mossed above where it is damp.
fn half_log(s: &mut Shell, a: Vec3, b: Vec3, out: Vec3, r: f32, surf: Surf, moss: f32) {
    let long = a.distance(b);
    if long < 0.05 {
        return;
    }
    // (angle from the face upwards, shade)
    let ring = [(-1.25f32, 0.45), (-0.55, 0.85), (0.35, 1.1), (1.25, 0.8)];
    let pieces = (long / 2.2).ceil() as usize;
    for k in 0..pieces {
        let at = |i: usize| a.lerp(b, i as f32 / pieces as f32);
        let (p, q) = (at(k), at(k + 1));
        for (w, pair) in ring.windows(2).enumerate() {
            let corner = |end: Vec3, (angle, shade): (f32, f32)| {
                let normal = out * angle.cos() + Vec3::Y * angle.sin();
                let wet = noise(end.x * 1.3 + end.z * 1.7, end.y * 3.0);
                let green =
                    ((wet - 0.25) * 2.0).clamp(0.0, 1.0) * moss * f32::from(u8::from(w == 2));
                let tint = surf.shade(shade).mul(Vec3::ONE.lerp(MOSS, green));
                (end + normal * r, normal, tint)
            };
            let c = [
                corner(p, pair[0]),
                corner(q, pair[0]),
                corner(q, pair[1]),
                corner(p, pair[1]),
            ];
            let along = p.distance(q);
            let v0 = a.distance(p);
            let ids = c.map(|(at, normal, tint)| {
                // Grain along the log.
                let u = (at.y - p.y) + hash((p.y * 31.0) as i32, (out.x * 3.0) as i32) * 2.0;
                let v = v0
                    + if at.distance(p) < at.distance(q) {
                        0.0
                    } else {
                        along
                    };
                s.vertex(at, normal, Vec2::new(u, v), tint)
            });
            s.triangle(ids[0], ids[1], ids[2]);
            s.triangle(ids[0], ids[2], ids[3]);
        }
    }
}

/// The sawn end of a log, a hexagon facing `out`.
fn log_end(s: &mut Shell, at: Vec3, out: Vec3, r: f32) {
    let side = out.cross(Vec3::Y).normalize_or(Vec3::X);
    let p: [Vec3; 6] = std::array::from_fn(|k| {
        let a = k as f32 / 6.0 * TAU;
        at - side * a.cos() * r + Vec3::Y * a.sin() * r
    });
    s.face([p[0], p[1], p[2], p[3]], END_GRAIN.shade(0.8));
    s.face([p[0], p[3], p[4], p[5]], END_GRAIN.shade(0.8));
}

/// Log walls round a `w` by `d` room, with notched corners.
pub(super) fn log_walls(
    body: &mut Shell,
    w: f32,
    d: f32,
    high: f32,
    holes: &[Vec<Hole>; 4],
    surf: Surf,
    moss: f32,
) {
    let courses = (high / LOG_M).round() as usize;
    let each = high / courses as f32;
    let r = each * 0.54;
    for (side, (wall_at, holes)) in Wall::around(w, d).iter().zip(holes).enumerate() {
        // Every other wall lies half a log higher, so that the corners cross.
        let lift = if side % 2 == 0 { 0.5 } else { 0.0 };
        for k in 0..courses {
            let v = each * (k as f32 + lift) + 0.08;
            let own = surf.shade(0.82 + 0.3 * hash(k as i32 + side as i32 * 17, w as i32));
            let ends = NOTCH_M * (0.75 + 0.5 * hash(k as i32, side as i32 + 5));
            let mut cuts: Vec<(f32, f32)> = holes
                .iter()
                .filter(|h| v + r * 0.6 > h.v0 && v - r * 0.6 < h.v1)
                .map(|h| (h.u0, h.u1))
                .collect();
            cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut from = -ends;
            for (u0, u1) in cuts.into_iter().chain([(wall_at.length + ends, 0.0)]) {
                half_log(
                    body,
                    wall_at.at(from, v, 0.02),
                    wall_at.at(u0, v, 0.02),
                    wall_at.out,
                    r,
                    own,
                    moss,
                );
                from = u1;
            }
            for (u, way) in [(-ends, -1.0f32), (wall_at.length + ends, 1.0)] {
                log_end(body, wall_at.at(u, v, 0.02), wall_at.right * way, r);
            }
        }
        // Behind the logs: the chinking, in shadow.
        wall::surface(
            body,
            wall_at,
            [0.0, high],
            holes,
            surf.shade(0.3),
            -0.05,
            Age {
                bumps: 0.0,
                seed: side as f32,
            },
        );
    }
}

/// A square window whose frame and glass show between the logs.
pub(super) fn openings(
    body: &mut Shell,
    glass: &mut Shell,
    w: f32,
    d: f32,
    holes: &[Vec<Hole>; 4],
    trim: Trim,
    pane: &mut usize,
) {
    for (wall_at, holes) in Wall::around(w, d).iter().zip(holes) {
        for h in holes {
            if h.v0 < 0.1 {
                continue;
            }
            *pane += 3;
            // Set the reveal proud, among the logs.
            let proud = Wall {
                foot: wall_at.foot + wall_at.out * 0.1,
                ..*wall_at
            };
            wall::window(body, glass, &proud, h, FRAME, trim, *pane);
        }
    }
}

fn window(u: f32, wide: f32) -> Hole {
    Hole::new(u, wide, 0.95, 0.72)
}

fn main_openings(shape: Shape) -> [Vec<Hole>; 4] {
    let [w, d, ..] = shape.measures();
    let v = shape.variant;
    let size = shape.size.unwrap_or(0);
    let mid = w * 0.5;
    let door = Hole::new(mid + [0.0, -0.5, 0.55, 0.3][v % 4], 0.95, 0.0, DOOR_M);
    let wide = [0.66, 0.76, 0.58][v % 3];
    let front = vec![
        door,
        window(mid - w * 0.31, wide),
        window(mid + w * 0.31, wide),
    ];
    let right = if size == 0 {
        vec![window(d * 0.5, 0.55)]
    } else {
        Vec::new()
    };
    let back = vec![window(mid - w * 0.2, 0.55)];
    [front, right, back, Vec::new()]
}

/// Height of the walls and of the roof above them.
fn rise(shape: Shape) -> (f32, f32) {
    let [_, d, wall, _] = shape.measures();
    let pitch: f32 = match roofing(shape) {
        Roofing::Shingle => 45.0,
        Roofing::Plank => 34.0,
        Roofing::Bark => 37.0,
    };
    (wall + 0.15, d * 0.5 * pitch.to_radians().tan())
}

fn chimney_top(shape: Shape) -> Vec3 {
    let [w, ..] = shape.measures();
    let (high, rise) = rise(shape);
    Vec3::new(0.55 - w * 0.5, high + rise + 0.75, 0.0)
}

pub fn smoke(shape: Shape) -> Vec3 {
    chimney_top(shape) + Vec3::Y * 0.25
}

fn roof_of(shape: Shape, w: f32, d: f32, high: f32, rise: f32) -> Roof {
    let ruin = !shape.lived();
    let surf = match roofing(shape) {
        Roofing::Shingle => SHINGLE,
        Roofing::Plank => PLANK_ROOF,
        Roofing::Bark => BIRCH,
    };
    Roof {
        half_x: w * 0.5 + 0.1,
        half_z: d * 0.5 + 0.1,
        wall: high,
        rise,
        cover: Cover::Shingle,
        surf: if ruin { surf.shade(0.6) } else { surf },
        sag: if ruin { 0.25 } else { 0.07 },
        ruin,
        seed: shape.variant as f32 * 7.3 + w,
    }
}

/// Long poles that hold the sheets of birch bark down, and battens on planks.
fn weights(body: &mut Shell, shape: Shape, w: f32, d: f32, high: f32, rise: f32) {
    if roofing(shape) == Roofing::Shingle || !shape.lived() {
        return;
    }
    let bark = roofing(shape) == Roofing::Bark;
    let (hw, out) = (w * 0.5 + 0.3, d * 0.5 + 0.45);
    let drop = rise * out / (d * 0.5 + 0.1);
    let n = if bark {
        (2.0 * hw / 0.8) as i32
    } else {
        (2.0 * hw / 0.45) as i32
    };
    for front in [1.0f32, -1.0] {
        for k in 0..=n {
            let x = -hw + 0.1 + (2.0 * hw - 0.2) * k as f32 / n as f32;
            let top = Vec3::new(
                x + 0.05 * (hash(k, 3) - 0.5),
                high + rise + 0.2,
                front * 0.02,
            );
            let low = Vec3::new(
                x + 0.08 * (hash(k, 4) - 0.5),
                high + rise + 0.19 - drop,
                front * out,
            );
            let surf = SPLIT.shade(0.7 + 0.4 * hash(k, 5));
            if bark {
                body.beam(top, low, 0.09, 0.08, Vec3::new(0.0, 1.0, front), surf);
            } else {
                body.beam(top, low, 0.07, 0.04, Vec3::new(0.0, 1.0, front), surf);
            }
        }
    }
}

/// Upright weathered boards in the two gables.
fn gables(body: &mut Shell, w: f32, d: f32, high: f32, rise: f32, surf: Surf, both: bool) {
    let walls = Wall::around(w, d);
    for side in [1, 3].into_iter().take(if both { 2 } else { 1 }) {
        works::boarding(
            body,
            &walls[side],
            high,
            |u| high + rise * (1.0 - (u / d * 2.0 - 1.0).abs()) + 0.05,
            surf,
        );
    }
}

/// A stack of rough stones up through the roof.
fn chimney(body: &mut Shell, shape: Shape) {
    let ruin = !shape.lived();
    let top = chimney_top(shape) - Vec3::Y * if ruin { 0.8 } else { 0.0 };
    let (high, _) = rise(shape);
    let courses = ((top.y - high) / 0.33).ceil() as i32;
    let each = (top.y - high) / courses as f32;
    for k in 0..courses {
        let r = |n| hash(k + shape.variant as i32 * 9, n) - 0.5;
        body.cuboid(
            Vec3::new(
                top.x + 0.05 * r(1),
                high + each * (k as f32 + 0.5),
                0.05 * r(2),
            ),
            Vec3::new(0.66 + 0.1 * r(3), each + 0.02, 0.58 + 0.1 * r(4)),
            Quat::from_rotation_y(0.12 * r(5)),
            RUBBLE.shade(0.85 + 0.4 * r(6)),
        );
    }
    if !ruin {
        body.cuboid(
            top + Vec3::Y * 0.06,
            Vec3::new(0.82, 0.1, 0.74),
            Quat::from_rotation_y(0.05),
            DRESSED.shade(0.8),
        );
    }
}

/// One log room under its roof, about its own middle.
struct Room {
    w: f32,
    d: f32,
    high: f32,
    rise: f32,
    holes: [Vec<Hole>; 4],
    both_gables: bool,
}

impl Room {
    fn build(&self, body: &mut Shell, glass: &mut Shell, shape: Shape, pane: &mut usize) {
        let surf = timber(shape);
        let moss = if shape.lived() { 0.8 } else { 1.0 };
        log_walls(body, self.w, self.d, self.high, &self.holes, surf, moss);
        let trim = Trim {
            depth: 0.14,
            frame: FRAME,
            sill: FRAME,
            shutter: shape.variant.is_multiple_of(2).then_some(SPLIT.shade(0.9)),
            ruin: !shape.lived(),
        };
        openings(body, glass, self.w, self.d, &self.holes, trim, pane);
        let front = Wall::around(self.w, self.d)[0];
        if let Some(h) = self.holes[0].iter().find(|h| h.v0 < 0.1) {
            let proud = Wall {
                foot: front.foot + front.out * 0.1,
                ..front
            };
            wall::door(
                body,
                &proud,
                h,
                SPLIT.shade(0.75),
                FRAME,
                DRESSED.shade(0.7),
                !shape.lived(),
            );
        }
        let (x, z) = (self.w * 0.5 - 0.05, self.d * 0.5 - 0.05);
        body.face(
            [
                Vec3::new(-x, self.high - 0.03, z),
                Vec3::new(x, self.high - 0.03, z),
                Vec3::new(x, self.high - 0.03, -z),
                Vec3::new(-x, self.high - 0.03, -z),
            ],
            ATTIC,
        );
        gables(
            body,
            self.w,
            self.d,
            self.high,
            self.rise,
            surf.shade(0.85),
            self.both_gables,
        );
        // Corner stones that keep the lowest logs off the wet ground.
        body.block(
            Vec3::new(-self.w * 0.5 + 0.02, -SINK_M, -self.d * 0.5 + 0.02),
            Vec3::new(self.w * 0.5 - 0.02, 0.06, self.d * 0.5 - 0.02),
            RUBBLE.shade(0.5),
        );
        for sx in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                body.cuboid(
                    Vec3::new(sx * self.w * 0.5, -0.05, sz * self.d * 0.5),
                    Vec3::new(0.55, 0.34, 0.5),
                    Quat::from_rotation_y(sx * 0.3 + sz),
                    RUBBLE.shade(0.8),
                );
            }
        }
        roof_of(shape, self.w, self.d, self.high, self.rise).build(body);
        weights(body, shape, self.w, self.d, self.high, self.rise);
    }

    fn far(&self, shell: &mut Shell, shape: Shape) {
        let surf = timber(shape).shade(0.85);
        for (w, holes) in Wall::around(self.w, self.d).iter().zip(&self.holes) {
            shell.face(
                [
                    w.at(0.0, -0.3, 0.0),
                    w.at(w.length, -0.3, 0.0),
                    w.at(w.length, self.high, 0.0),
                    w.at(0.0, self.high, 0.0),
                ],
                surf,
            );
            for h in holes {
                let p = |u, v| w.at(u, v, -0.03);
                shell.face(
                    [p(h.u0, h.v0), p(h.u1, h.v0), p(h.u1, h.v1), p(h.u0, h.v1)],
                    ATTIC,
                );
            }
        }
        let walls = Wall::around(self.w, self.d);
        for side in [1, 3] {
            let w = &walls[side];
            shell.face(
                [
                    w.at(0.0, self.high, 0.0),
                    w.at(w.length, self.high, 0.0),
                    w.at(w.length * 0.5, self.high + self.rise, 0.0),
                ],
                surf,
            );
        }
        roof_of(shape, self.w, self.d, self.high, self.rise).build_far(shell);
    }
}

fn rooms(shape: Shape) -> Vec<(Room, Vec3)> {
    let [w, d, ..] = shape.measures();
    let (high, up) = rise(shape);
    let main = Room {
        w,
        d,
        high,
        rise: up,
        holes: main_openings(shape),
        both_gables: true,
    };
    let mut rooms = vec![(main, Vec3::ZERO)];
    if shape.size.unwrap_or(0) >= 1 {
        let (long, deep) = (3.4, d - 1.3);
        let wing = Room {
            w: long,
            d: deep,
            high: high - 0.3,
            rise: up * deep / d,
            holes: [
                vec![window(long * 0.5, 0.55)],
                vec![window(deep * 0.5, 0.55)],
                Vec::new(),
                Vec::new(),
            ],
            both_gables: false,
        };
        // Clear of the notched ends of the main house.
        rooms.push((wing, Vec3::new(w * 0.5 + long * 0.5 + 0.02, 0.0, -0.25)));
    }
    rooms
}

/// A lean-to of boards behind, for the largest households.
fn shed(body: &mut Shell, shape: Shape) {
    let [w, d, ..] = shape.measures();
    let (x0, x1) = (-w * 0.5 + 0.3, -w * 0.5 + 3.4);
    let (near, far) = (-d * 0.5, -d * 0.5 - 1.9);
    for i in 0..12 {
        let x = x0 + (x1 - x0) * (i as f32 + 0.5) / 12.0;
        let high = 1.5 + 0.05 * hash(i, 13);
        body.block(
            Vec3::new(x - 0.115, -0.3, far),
            Vec3::new(x + 0.115, high, far + 0.05),
            SPLIT.shade(0.6 + 0.4 * hash(i, 8)),
        );
    }
    for x in [x0, x1] {
        body.block(
            Vec3::new(x - 0.04, -0.3, far),
            Vec3::new(x + 0.04, 1.5, near),
            SPLIT.shade(0.6),
        );
    }
    for i in 0..11 {
        let at = x0 - 0.2 + (x1 - x0 + 0.4) * (i as f32 + 0.5) / 11.0;
        let lift = 0.02 * (i % 2) as f32;
        body.beam(
            Vec3::new(at, 2.25 + lift, near),
            Vec3::new(at, 1.5 + lift, far - 0.3),
            (x1 - x0 + 0.4) / 11.0,
            0.04,
            Vec3::Y,
            PLANK_ROOF.shade(0.75 + 0.4 * hash(i, 21)),
        );
    }
}

pub fn house(shape: Shape) -> House {
    let (mut near, mut glass) = (Shell::default(), Shell::default());
    let mut far = Shell::default();
    let mut pane = shape.variant;
    for (room, at) in rooms(shape) {
        let (mut body, mut panes, mut simple) =
            (Shell::default(), Shell::default(), Shell::default());
        room.build(&mut body, &mut panes, shape, &mut pane);
        room.far(&mut simple, shape);
        let to = Transform::from_translation(at);
        near.place(&body, to);
        glass.place(&panes, to);
        far.place(&simple, to);
    }
    chimney(&mut near, shape);
    if shape.size.unwrap_or(0) >= 2 {
        shed(&mut near, shape);
    }
    if !shape.lived() {
        cottage::wreckage(&mut near, shape);
    }
    let top = chimney_top(shape);
    let (high, _) = rise(shape);
    far.block(
        Vec3::new(top.x - 0.32, high, -0.28),
        Vec3::new(
            top.x + 0.32,
            top.y - if shape.lived() { 0.0 } else { 0.8 },
            0.28,
        ),
        RUBBLE,
    );
    House { near, far, glass }
}

// ---- what the village holds in common --------------------------------------

/// The great log barn.
pub fn barn() -> Shell {
    let mut s = Shell::default();
    let (w, d, high) = (10.8, 6.8, 3.5);
    let entry = Hole::new(w * 0.5, 3.0, 0.0, 2.9);
    let holes = [vec![entry], Vec::new(), Vec::new(), Vec::new()];
    let surf = Surf::new(Scan::Planks, 2.0, LOGS[1]);
    log_walls(&mut s, w, d, high, &holes, surf, 0.8);
    let front = Wall::around(w, d)[0];
    let p = |u, v| front.at(u, v, 0.4);
    s.face(
        [
            p(entry.u0, 0.0),
            p(entry.u1, 0.0),
            p(entry.u1, entry.v1),
            p(entry.u0, entry.v1),
        ],
        ATTIC.shade(0.5),
    );
    // Two leaves of broad planks, one ajar.
    for (side, open) in [(-1.0, 0.0), (1.0, 0.6f32)] {
        let hinge = Vec3::new(side * 1.5, 0.0, d * 0.5);
        let turn = Quat::from_rotation_y(side * open);
        let toward = turn * Vec3::X * -side;
        for k in 0..5 {
            let centre = hinge + toward * (0.15 + 0.3 * k as f32) + Vec3::Y * 1.45;
            s.cuboid(
                centre,
                Vec3::new(0.28, 2.85, 0.07),
                turn,
                SPLIT.shade(0.6 + 0.35 * hash(k, side as i32 + 3)),
            );
        }
        for y in [0.5, 2.4] {
            s.cuboid(
                hinge + toward * 0.75 + Vec3::Y * y + turn * Vec3::Z * 0.06,
                Vec3::new(1.4, 0.14, 0.05),
                turn,
                OAK,
            );
        }
    }
    let rise = d * 0.5 * 44f32.to_radians().tan();
    gables(&mut s, w, d, high, rise, SPLIT.shade(0.7), true);
    Roof {
        half_x: w * 0.5 + 0.15,
        half_z: d * 0.5 + 0.1,
        wall: high,
        rise,
        cover: Cover::Shingle,
        surf: SHINGLE.shade(0.9),
        sag: 0.18,
        ruin: false,
        seed: 29.0,
    }
    .build(&mut s);
    s.block(
        Vec3::new(-w * 0.5, -SINK_M, -d * 0.5),
        Vec3::new(w * 0.5, 0.06, d * 0.5),
        RUBBLE.shade(0.5),
    );
    for (x, z) in [(-4.3, 4.4), (-3.5, 4.3), (4.2, 4.4)] {
        props::barrel(&mut s, Vec3::new(x, -0.05, z));
    }
    s
}

/// The store: raised on posts out of reach of mice, its log slats wide apart.
pub fn loft() -> Shell {
    let mut s = Shell::default();
    let (x, z) = (CRIB_HALF.x, CRIB_HALF.y);
    let top = BIN.base + BIN.height;
    for px in [-x + 0.25, 0.0, x - 0.25] {
        for pz in [-z + 0.25, z - 0.25] {
            props::log(
                &mut s,
                Vec3::new(px, -0.6, pz),
                Vec3::new(px, BIN.base - 0.35, pz),
                0.17,
            );
            // A flat stone on the post that no mouse gets past.
            s.lathe(
                Vec3::new(px, BIN.base - 0.38, pz),
                &[(0.34, 0.0), (0.36, 0.1), (0.0, 0.14)],
                7,
                DRESSED.shade(0.75),
            );
        }
    }
    s.block(
        Vec3::new(-x, BIN.base - 0.24, -z),
        Vec3::new(x, BIN.base - 0.02, z),
        OAK,
    );
    for px in [-x, 0.0, x] {
        for pz in [-z, z] {
            s.block(
                Vec3::new(px - 0.1, BIN.base - 0.1, pz - 0.1),
                Vec3::new(px + 0.1, top + 0.25, pz + 0.1),
                OAK,
            );
        }
    }
    let slats = 11;
    for k in 1..=slats {
        let y = BIN.base + BIN.height * k as f32 / (slats as f32 + 0.6);
        for (a, b) in [
            (
                Vec3::new(-x - 0.2, y, z + 0.1),
                Vec3::new(x + 0.2, y, z + 0.1),
            ),
            (
                Vec3::new(-x - 0.2, y, -z - 0.1),
                Vec3::new(x + 0.2, y, -z - 0.1),
            ),
            (
                Vec3::new(x + 0.1, y + 0.1, -z - 0.2),
                Vec3::new(x + 0.1, y + 0.1, z + 0.2),
            ),
            (
                Vec3::new(-x - 0.1, y + 0.1, -z - 0.2),
                Vec3::new(-x - 0.1, y + 0.1, z + 0.2),
            ),
        ] {
            props::log(&mut s, a, b, 0.055);
        }
    }
    for quarter in 1..=4 {
        let y = BIN.base + BIN.height * quarter as f32 / 4.0;
        for px in [-x, x] {
            for pz in [-z - 0.1, z + 0.1] {
                s.block(
                    Vec3::new(px - 0.17, y - 0.07, pz - 0.1),
                    Vec3::new(px + 0.17, y + 0.07, pz + 0.1),
                    BIRCH.shade(1.2),
                );
            }
        }
    }
    let rise = z * 46f32.to_radians().tan();
    let walls = Wall::around(x * 2.0, z * 2.0);
    for side in [1, 3] {
        let slope = |u: f32| top + 0.3 + rise * (1.0 - (u / z - 1.0).abs());
        works::boarding(&mut s, &walls[side], top + 0.05, slope, SPLIT.shade(0.7));
    }
    Roof {
        half_x: x + 0.1,
        half_z: z + 0.1,
        wall: top + 0.3,
        rise,
        cover: Cover::Shingle,
        surf: SHINGLE,
        sag: 0.06,
        ruin: false,
        seed: 71.0,
    }
    .build(&mut s);
    // A notched log for a ladder.
    props::log(
        &mut s,
        Vec3::new(1.3, -0.1, z + 1.1),
        Vec3::new(1.3, BIN.base + 0.25, z + 0.15),
        0.15,
    );
    s
}

/// A log shed open to the front.
pub fn workshop(kind: usize) -> Shell {
    let mut s = Shell::default();
    let (w, d, high) = works::SHOP;
    let surf = Surf::new(Scan::Planks, 2.0, LOGS[1 + kind]);
    let courses = (high / LOG_M).round() as usize;
    for (side, wall_at) in Wall::around(w, d).iter().enumerate().skip(1) {
        let lift = if side % 2 == 0 { 0.5 } else { 0.0 };
        for k in 0..courses {
            let v = high / courses as f32 * (k as f32 + lift) + 0.05;
            let own = surf.shade(0.8 + 0.3 * hash(k as i32, side as i32));
            let (a, b) = (
                wall_at.at(-NOTCH_M, v, 0.02),
                wall_at.at(wall_at.length + NOTCH_M, v, 0.02),
            );
            half_log(&mut s, a, b, wall_at.out, 0.14, own, 0.7);
            log_end(&mut s, a, -wall_at.right, 0.14);
            log_end(&mut s, b, wall_at.right, 0.14);
        }
        let inner = |u, v| wall_at.at(u, v, 0.14);
        s.face(
            [
                inner(wall_at.length, -0.2),
                inner(0.0, -0.2),
                inner(0.0, high),
                inner(wall_at.length, high),
            ],
            surf.shade(0.4),
        );
    }
    for k in 0..4 {
        let x = -w * 0.5 + 0.12 + (w - 0.24) * k as f32 / 3.0;
        props::log(
            &mut s,
            Vec3::new(x, -0.3, d * 0.5 - 0.1),
            Vec3::new(x, high, d * 0.5 - 0.1),
            0.13,
        );
    }
    props::log(
        &mut s,
        Vec3::new(-w * 0.5, high, d * 0.5 - 0.1),
        Vec3::new(w * 0.5, high, d * 0.5 - 0.1),
        0.14,
    );
    let rise = d * 0.5 * 40f32.to_radians().tan();
    gables(&mut s, w, d, high, rise, SPLIT.shade(0.65), true);
    Roof {
        half_x: w * 0.5,
        half_z: d * 0.5,
        wall: high,
        rise,
        cover: Cover::Shingle,
        surf: if kind == 0 {
            SHINGLE
        } else {
            PLANK_ROOF.shade(0.8)
        },
        sag: 0.12,
        ruin: false,
        seed: 5.0 + kind as f32 * 11.0,
    }
    .build(&mut s);
    works::fittings(&mut s, kind, WORKSHOP_SMOKE, RUBBLE, DRESSED);
    s
}

/// A well curbed with notched logs, under a little roof.
pub fn well() -> Shell {
    let mut s = Shell::default();
    for k in 0..4 {
        let y = 0.02 + 0.22 * k as f32;
        for side in [-1.0, 1.0] {
            props::log(
                &mut s,
                Vec3::new(-1.1, y, side * 0.85),
                Vec3::new(1.1, y, side * 0.85),
                0.12,
            );
            let y = y + 0.11;
            props::log(
                &mut s,
                Vec3::new(side * 0.85, y, -1.1),
                Vec3::new(side * 0.85, y, 1.1),
                0.12,
            );
        }
    }
    s.face(
        [
            Vec3::new(-0.8, 0.45, 0.8),
            Vec3::new(0.8, 0.45, 0.8),
            Vec3::new(0.8, 0.45, -0.8),
            Vec3::new(-0.8, 0.45, -0.8),
        ],
        WATER,
    );
    s.lathe(
        Vec3::ZERO,
        &[(2.1, -0.2), (1.95, 0.02), (1.2, 0.05)],
        14,
        RUBBLE.shade(0.7),
    );
    for x in [-1.05, 1.05] {
        s.beam(
            Vec3::new(x, -0.2, 0.0),
            Vec3::new(x, 2.3, 0.0),
            0.16,
            0.16,
            Vec3::Z,
            OAK,
        );
    }
    props::log(
        &mut s,
        Vec3::new(-1.1, 1.6, 0.0),
        Vec3::new(1.1, 1.6, 0.0),
        0.1,
    );
    s.beam(
        Vec3::new(0.2, 1.55, 0.1),
        Vec3::new(0.2, 1.1, 0.12),
        0.025,
        0.025,
        Vec3::Z,
        BIRCH.shade(0.6),
    );
    let bucket = Vec3::new(0.2, 0.88, 0.12);
    s.lathe(
        bucket,
        &[(0.13, 0.0), (0.18, 0.28), (0.15, 0.28), (0.11, 0.05)],
        9,
        SPLIT,
    );
    Roof {
        half_x: 1.15,
        half_z: 0.8,
        wall: 2.2,
        rise: 0.8,
        cover: Cover::Shingle,
        surf: SHINGLE,
        sag: 0.03,
        ruin: false,
        seed: 17.0,
    }
    .build(&mut s);
    s
}

// ---- the yard ---------------------------------------------------------------

/// A panel of split-rail fence along x, zigzag as it is laid.
pub fn rail_fence(s: &mut Shell, broken: bool) {
    let half = props::PANEL_M * 0.5;
    let lean = 0.22;
    for k in 0..4 {
        let y = 0.18 + 0.25 * k as f32;
        let fallen = broken && hash(k, 61) > 0.4;
        let (a, mut b) = (
            Vec3::new(-half - 0.2, y + if k % 2 == 0 { 0.0 } else { 0.1 }, -lean),
            Vec3::new(half + 0.2, y + if k % 2 == 0 { 0.1 } else { 0.0 }, lean),
        );
        if fallen {
            b.y = 0.03;
        }
        let out = Vec3::new(-2.0 * lean, 0.0, 2.0 * half).normalize_or_zero();
        s.beam(
            a,
            b,
            0.09,
            0.06 + 0.02 * hash(k, 62),
            out,
            SPLIT.shade(0.65 + 0.45 * hash(k, 63)),
        );
    }
    for side in [-0.09, 0.09] {
        s.beam(
            Vec3::new(side - half, -0.3, -lean),
            Vec3::new(side * 0.6 - half, 1.2 + 0.1 * side, -lean),
            0.08,
            0.08,
            Vec3::Z,
            SPLIT.shade(0.55),
        );
    }
}

/// Where a tree was: roots still gripping, moss on the cut.
pub fn stump(s: &mut Shell) {
    for (x, z, r) in [(0.0, 0.0, 0.34), (0.75, 0.35, 0.2)] {
        let at = Vec3::new(x, 0.0, z);
        s.lathe(at, &[(r * 1.5, -0.1), (r, 0.12), (r * 0.9, 0.42)], 8, BARK);
        s.lathe(
            at,
            &[(r * 0.9, 0.42), (0.0, 0.47)],
            8,
            END_GRAIN.mul(MOSS).shade(0.6),
        );
        for k in 0..4 {
            let dir = Quat::from_rotation_y(k as f32 * PI * 0.55 + x) * Vec3::X;
            s.beam(
                at + dir * r + Vec3::Y * 0.1,
                at + dir * (r * 2.4) - Vec3::Y * 0.06,
                r * 0.35,
                r * 0.3,
                Vec3::Y,
                BARK,
            );
        }
    }
}

/// Split rails round the yard, wood everywhere.
pub fn yard(shape: Shape, plot: usize) -> Vec<Item> {
    let [w, d, ..] = shape.measures();
    let (hw, hd) = (w * 0.5, d * 0.5);
    let roll = |n: i32| hash(plot as i32, n + 100);
    let lived = shape.lived();
    let mut items = Vec::new();
    let fence = if lived {
        Prop::RailFence
    } else {
        Prop::BrokenRailFence
    };
    yard::enclose(&mut items, shape, plot, fence);
    let mut put = |prop, x: f32, z: f32, yaw: f32| {
        items.push(Item {
            prop,
            at: Vec2::new(x, z),
            yaw,
        });
    };
    if roll(31) < 0.6 {
        put(Prop::Stump, hw + 3.2, -hd - 3.6 + roll(32), roll(33) * 6.3);
    }
    if !lived {
        for k in 0..24 {
            let (a, b) = (roll(500 + k), roll(540 + k));
            let (x, z) = match k % 4 {
                0 => ((a - 0.5) * w, hd + 0.4 + b * 0.5),
                1 => ((a - 0.5) * w, -hd - 0.5 - b),
                2 => (hw + 0.5 + b, (a - 0.5) * d),
                _ => (-hw - 0.5 - b * 2.0, (a - 0.5) * (d + 6.0)),
            };
            put(Prop::Weeds, x, z, a * 6.3);
        }
        return items;
    }
    let size = shape.size.unwrap_or(0);
    put(Prop::Woodstack, 0.0, -hd - 0.8, (roll(3) - 0.5) * 0.1);
    if roll(21) < 0.6 {
        put(Prop::Woodstack, -hw - 1.0, 0.0, FRAC_PI_2);
    }
    put(Prop::ChoppingBlock, 2.0, -hd - 1.8, roll(4) * 6.3);
    let corner = if roll(5) < 0.5 { -1.0 } else { 1.0 };
    put(Prop::Barrel, corner * (hw - 0.3), hd + 0.55, roll(6) * 6.3);
    if roll(7) < 0.4 {
        put(Prop::Bench, -corner * (hw * 0.62), hd + 0.55, 0.0);
    }
    for k in 0..2 {
        if roll(8 + k) < 0.5 {
            put(
                Prop::VegBed,
                -hw - 0.4 + 3.1 * k as f32,
                -hd - 3.5,
                (roll(20 + k) - 0.5) * 0.12,
            );
        }
    }
    if roll(12) < 0.25 {
        put(Prop::Haycock, -hw - 2.2, -hd - 1.6, roll(13) * 6.3);
    }
    if roll(14) < 0.3 {
        put(Prop::Trough, -hw - 2.4, 1.6, FRAC_PI_2);
    }
    if size == 0 && roll(18) < 0.4 {
        put(Prop::Stump, hw + 1.4, 0.4, roll(19) * 6.3);
    }
    items
}
