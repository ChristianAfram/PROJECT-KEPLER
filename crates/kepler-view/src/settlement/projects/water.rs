//! Water led where it is wanted: the channel's ditch with its sluice, the race
//! that feeds a mill, and the wheel. The ditch follows the ground as it lies;
//! the sim knows that the fields are watered, not which way the water runs.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use kepler_sim::Homeland;
use kepler_sim::valley::Valley;
use kepler_sim::works::WorkKind;

use super::super::cottage::{DRESSED, OAK, RUBBLE, SILVERED};
use super::super::mesh::{Shell, Surf, hash, noise};
use super::super::plan;
use super::super::props::{self, Prop};
use super::super::snow;
use super::{Look, buildings};
use crate::scans::Scan;
use crate::space;

const STONE: Surf = Surf::new(Scan::DryStone, 1.4, [2.6, 3.2, 3.8]);
const PLANKS: Surf = Surf::new(Scan::Planks, 1.8, [1.8, 1.6, 1.3]);
const SPOIL: Surf = Surf::new(Scan::Chips, 1.3, [0.95, 0.85, 0.75]);
const TURF: Surf = Surf::new(Scan::Turf, 1.6, [0.46, 0.58, 0.33]);
const MUD: Surf = Surf::new(Scan::Mud, 1.6, [2.0, 1.8, 1.7]);
const JAR: Surf = Surf::new(Scan::Tiles, 1.3, [0.95, 1.25, 1.5]);

/// Metres from the middle of the river where led water leaves it.
const INTAKE_M: f32 = 14.0;
/// Nearer the river than this its own shores are the banks.
const SHORE_M: f32 = 30.0;
/// Height of the water above the ground, and how deep the shader takes it to
/// be.
const FILL_M: f32 = 0.11;
const DEPTH_M: f32 = 0.35;

/// The nearest point of the river's centre line.
pub fn river_point(valley: &Valley, from: [f32; 2]) -> Vec2 {
    let p = Vec2::from(from);
    valley
        .river
        .windows(2)
        .map(|s| {
            let (a, b) = (Vec2::from(s[0]), Vec2::from(s[1]));
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            a + ab * t
        })
        .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
        .unwrap_or(p)
}

/// Ground a ditch goes round: houses and their gardens, workshops, the square
/// and what stands on it, and the sites of the village's own buildings.
fn obstacles(valley: &Valley) -> Vec<(Vec2, f32)> {
    let square = plan::Square::new(valley);
    let mut out: Vec<(Vec2, f32)> = vec![
        (valley.square.into(), plan::SQUARE_R + 8.0),
        (square.barn.into(), 14.0),
        (square.silo.into(), 14.0),
    ];
    out.extend(valley.homes.iter().map(|&h| (h.into(), 15.0)));
    out.extend(valley.workshops.iter().map(|&w| (w.into(), 13.0)));
    let built = [
        WorkKind::Storehouse,
        WorkKind::Smithy,
        WorkKind::Healer,
        WorkKind::Barn,
        WorkKind::Hall,
    ];
    out.extend(built.map(|kind| (valley.site(kind, 0).into(), 17.0)));
    out
}

/// Side of a cell of the grid on which a way is looked for, metres.
const CELL_M: f32 = 6.0;
/// How far round its two ends a way may be looked for, metres.
const ROOM_M: f32 = 240.0;

/// The shortest way over a grid from `from` to `to` clear of the obstacles.
fn find(from: Vec2, to: Vec2, obstacles: &[(Vec2, f32)]) -> Option<Vec<Vec2>> {
    let low = from.min(to) - ROOM_M;
    let size = ((from.max(to) + ROOM_M - low) / CELL_M).ceil().as_ivec2();
    let index = |c: IVec2| (c.y * size.x + c.x) as usize;
    let centre = |c: IVec2| low + (c.as_vec2() + 0.5) * CELL_M;
    let cell = |p: Vec2| ((p - low) / CELL_M).floor().as_ivec2();
    let mut blocked = vec![false; (size.x * size.y) as usize];
    for &(at, r) in obstacles {
        let (a, b) = (cell(at - r - CELL_M), cell(at + r + CELL_M));
        for y in a.y.max(0)..=b.y.min(size.y - 1) {
            for x in a.x.max(0)..=b.x.min(size.x - 1) {
                let c = IVec2::new(x, y);
                if centre(c).distance(at) < r + 2.0 {
                    blocked[index(c)] = true;
                }
            }
        }
    }
    let (start, goal) = (cell(from), cell(to));
    let guess = |c: IVec2| {
        let d = (goal - c).abs();
        (10 * d.max_element() + 4 * d.min_element()) as u32
    };
    let mut cost = vec![u32::MAX; blocked.len()];
    let mut came = vec![start; blocked.len()];
    let mut open = BinaryHeap::from([Reverse((guess(start), 0, start.x, start.y))]);
    cost[index(start)] = 0;
    while let Some(Reverse((_, so_far, x, y))) = open.pop() {
        let here = IVec2::new(x, y);
        if here == goal {
            let mut way = vec![to];
            let mut c = came[index(goal)];
            while c != start {
                way.push(centre(c));
                c = came[index(c)];
            }
            way.push(from);
            way.reverse();
            return Some(way);
        }
        if so_far > cost[index(here)] {
            continue;
        }
        for (dx, dy) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x, y))) {
            let next = here + IVec2::new(dx, dy);
            let inside = next.cmpge(IVec2::ZERO).all() && next.cmplt(size).all();
            if next == here || !inside || (blocked[index(next)] && next != goal) {
                continue;
            }
            let step = if dx != 0 && dy != 0 { 14 } else { 10 };
            let total = so_far + step;
            if total < cost[index(next)] {
                cost[index(next)] = total;
                came[index(next)] = here;
                open.push(Reverse((total + guess(next), total, next.x, next.y)));
            }
        }
    }
    None
}

/// Cut the corners a grid makes: the farthest point in sight, again and again.
fn straightened(way: &[Vec2], obstacles: &[(Vec2, f32)]) -> Vec<Vec2> {
    let clear = |a: Vec2, b: Vec2| {
        obstacles
            .iter()
            .all(|&(at, r)| plan::off_segment(at.into(), a.into(), b.into()) >= r)
    };
    let mut out: Vec<Vec2> = way.first().copied().into_iter().collect();
    let mut i = 0;
    while i + 1 < way.len() {
        i = (i + 2..way.len())
            .rev()
            .find(|&k| clear(way[i], way[k]))
            .unwrap_or(i + 1);
        out.push(way[i]);
    }
    out
}

/// A run of points set every few metres along a line.
fn stations(line: &[Vec2], step: f32) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = line.first().copied().into_iter().collect();
    for pair in line.windows(2) {
        let n = (pair[0].distance(pair[1]) / step).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| pair[0].lerp(pair[1], k as f32 / n as f32)));
    }
    out
}

/// The line again with its points evenly `step` metres apart along it.
fn evened(line: &[Vec2], step: f32) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = line.first().copied().into_iter().collect();
    // How far along the present segment the next point lies.
    let mut next = step;
    for pair in line.windows(2) {
        let long = pair[0].distance(pair[1]);
        while next <= long {
            out.push(pair[0].lerp(pair[1], next / long));
            next += step;
        }
        next -= long;
    }
    out.extend(line.last().filter(|p| out.last() != Some(p)));
    out
}

/// Soften the bends of a line, keeping it out of the obstacles; the first
/// `held` points and the last stay where they are.
fn relax(line: &mut [Vec2], held: usize, obstacles: &[(Vec2, f32)]) {
    // The last passes only soften what pushing clear has left: the obstacles
    // have room to spare.
    for pass in 0..48 {
        for i in held..line.len().saturating_sub(1) {
            let mut p = (line[i - 1] + 2.0 * line[i] + line[i + 1]) * 0.25;
            for &(at, r) in obstacles.iter().filter(|_| pass < 36) {
                if p.distance(at) < r {
                    p = at + (p - at).normalize_or(Vec2::X) * r;
                }
            }
            line[i] = p;
        }
    }
}

/// The channel: out of the river, through the sluice, to the nearest field,
/// round whatever stands in the way.
pub fn route(valley: &Valley) -> Vec<Vec2> {
    let sluice = Vec2::from(valley.site(WorkKind::Channel, 0));
    let river = river_point(valley, sluice.to_array());
    let inland = (sluice - river).normalize_or(Vec2::Y);
    let end = valley
        .fields
        .iter()
        .map(|f| Vec2::from(plan::nearest_in(f, sluice.to_array())))
        .min_by(|a, b| a.distance(sluice).total_cmp(&b.distance(sluice)))
        .unwrap_or(valley.square.into());
    // Straight through the sluice.
    let intake = river + inland * INTAKE_M;
    let lead = sluice + inland * 8.0;
    let obstacles = obstacles(valley);
    let way = find(lead, end, &obstacles).unwrap_or_else(|| vec![lead, end]);
    let mut out = stations(&[intake, sluice, lead], 4.0);
    let held = out.len() - 1;
    let mut rest = stations(&straightened(&way, &obstacles), 5.0);
    // A gentle wander, gone at both ends.
    let count = rest.len();
    for i in 1..count.saturating_sub(1) {
        let way = (rest[i + 1] - rest[i - 1]).normalize_or(Vec2::X);
        let ends = (i.min(count - 1 - i) as f32 / 6.0).min(1.0);
        rest[i] += way.perp() * 3.0 * ends * (i as f32 * 0.27).sin();
    }
    out.extend(rest.into_iter().skip(1));
    relax(&mut out, held, &obstacles);
    softened(out, 2)
}

/// The race of a mill standing at `frame`: out of the river, behind the mill
/// where the wheel is, and back.
pub fn race(valley: &Valley, frame: &Transform) -> Vec<Vec2> {
    let Some(z) = wheel_z(valley.homeland) else {
        return Vec::new();
    };
    let local = |x: f32, z: f32| {
        let at = frame.transform_point(Vec3::new(x, 0.0, z));
        Vec2::from(space::to_valley(valley, at))
    };
    // Out into the river at both ends, past the edge of the water.
    let behind = local(0.0, z);
    let river = river_point(valley, behind.to_array());
    let reach = behind.distance(river) - 16.0;
    let mut line = vec![
        local(-15.0, z - reach),
        local(-13.0, z - 9.0),
        local(-7.0, z),
        local(7.0, z),
        local(13.0, z - 9.0),
        local(15.0, z - reach),
    ];
    softened(line, 3)
}

/// Corners cut again and again until the bends are soft.
fn softened(mut line: Vec<Vec2>, times: usize) -> Vec<Vec2> {
    for _ in 0..times {
        let mut soft: Vec<Vec2> = line.first().copied().into_iter().collect();
        for pair in line.windows(2) {
            soft.push(pair[0].lerp(pair[1], 0.25));
            soft.push(pair[0].lerp(pair[1], 0.75));
        }
        soft.extend(line.last());
        line = soft;
    }
    line
}

/// Where behind the mill its wheel turns, in the mill's own frame.
pub fn wheel_z(land: Homeland) -> Option<f32> {
    let bay = buildings::plan(WorkKind::Mill, land).first().copied()?;
    Some(bay.at.y - bay.half.y - 1.35)
}

/// The surface of led water, drawn by the river's own shader: metres along and
/// share of the half width across, then half width and depth.
#[derive(Default)]
pub struct Flow {
    at: Vec<[f32; 3]>,
    along: Vec<[f32; 2]>,
    size: Vec<[f32; 2]>,
    index: Vec<u32>,
}

impl Flow {
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn mesh(self) -> Mesh {
        let count = self.at.len();
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; count])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0; 4]; count])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.along)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.size)
        .with_inserted_indices(Indices::U32(self.index))
    }
}

/// What the top of a bank is lined with here and there.
fn lining(land: Homeland) -> Surf {
    match land {
        Homeland::Woods => PLANKS,
        Homeland::Snow => TURF,
        Homeland::Desert => STONE.shade(1.15),
        Homeland::Valley => STONE,
    }
}

/// How a ditch is dug.
pub struct Ditch {
    /// Half the width of its water.
    pub half: f32,
    /// How high its banks stand.
    pub bank: f32,
    /// Share of its length that has been dug.
    pub dug: f32,
    pub broken: bool,
}

/// Banks into `earth` and, when it runs, water into `water`, along `line` in
/// valley metres; both in the frame `into` turns render space into.
pub fn ditch(
    earth: &mut Shell,
    water: &mut Flow,
    valley: &Valley,
    into: &Transform,
    line: &[Vec2],
    d: &Ditch,
    wet: bool,
) {
    let land = valley.homeland;
    let back = into.rotation.inverse();
    let at = |p: Vec2, lift: f32| {
        back * (space::ground(valley, p.to_array()) + Vec3::Y * lift - into.translation)
    };
    let points = evened(line, 3.0);
    let last = points.len().saturating_sub(1);
    let dug = (last as f32 * d.dug).ceil() as usize;
    // At each station: across, half width, and height of either bank.
    let mut run = 0.0;
    let section: Vec<_> = (0..=last)
        .map(|i| {
            let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(last)]);
            let across = (b - a).normalize_or(Vec2::X).perp();
            run += points[i].distance(a);
            let half = d.half * (0.85 + 0.3 * noise(run * 0.11, 3.0));
            let crest = [0.0, 1.0].map(|side| {
                let lumps = 0.6 + 0.9 * noise(run * 0.19, side * 7.0 + 1.0);
                let broken = d.broken && noise(run * 0.23, side + 9.0) < 0.35;
                d.bank * lumps * if broken { 0.3 } else { 1.0 }
            });
            (across, half, crest, run)
        })
        .collect();
    let wet_earth = SPOIL.shade(0.45);
    let turf = TURF.shade(if land == Homeland::Desert { 1.7 } else { 1.0 });
    for i in 0..dug {
        let ends = [i, i + 1];
        let surface = |i: usize, share: f32| {
            let (across, half, ..) = section[i];
            at(points[i] + across * share * half, FILL_M)
        };
        if wet {
            let first = water.at.len() as u32;
            for i in ends {
                for share in [-1.25, 0.0, 1.25] {
                    water.at.push(surface(i, share).to_array());
                    water.along.push([section[i].3, share]);
                    water.size.push([section[i].1, DEPTH_M]);
                }
            }
            for k in [0, 1] {
                let a = first + k;
                water.index.extend([a, a + 3, a + 4, a, a + 4, a + 1]);
            }
        } else {
            let bed = [
                surface(i, -1.0),
                surface(i + 1, -1.0),
                surface(i + 1, 1.0),
                surface(i, 1.0),
            ];
            earth.face(bed, wet_earth.shade(1.3));
        }
        if points[i].distance(river_point(valley, points[i].to_array())) < SHORE_M {
            continue;
        }
        for (k, side) in [-1.0, 1.0f32].into_iter().enumerate() {
            // Out from the water's edge: across and up.
            let profile = |i: usize| {
                let (_, half, crest, run) = section[i];
                let top = crest[k];
                let wide = 0.3 + 0.35 * noise(run * 0.13, side * 3.0);
                [
                    (half - 0.02, 0.02),
                    (half + 0.16, top),
                    (half + 0.16 + wide, top * 0.85),
                    (half + 0.75 + wide, -0.08),
                ]
            };
            let ends = [profile(i), profile(i + 1)];
            let p = |end: usize, j: usize| {
                let (out, up) = ends[end][j];
                at(points[i + end] + section[i + end].0 * side * out, up)
            };
            for j in 0..3 {
                let quad = [p(0, j), p(1, j), p(1, j + 1), p(0, j + 1)];
                let quad = if side < 0.0 {
                    quad
                } else {
                    [quad[1], quad[0], quad[3], quad[2]]
                };
                let patch = noise(section[i].3 * 0.09 + j as f32 * 4.0, side);
                let surf = match j {
                    0 => wet_earth,
                    _ if patch > 0.62 => SPOIL.shade(0.85),
                    _ => turf,
                };
                earth.face(quad, surf.shade(0.85 + 0.3 * hash(i as i32, j as i32)));
            }
            let seed = i as i32 * 2 + k as i32;
            let r = |m| hash(seed, m);
            // Stones bedded along the lip, in stretches.
            if noise(section[i].3 * 0.07, side * 11.0) > 0.52 {
                let (out, up) = ends[0][1];
                let p = at(points[i] + section[i].0 * side * out, up - 0.04);
                let turn = Quat::from_euler(EulerRot::YXZ, r(1) * TAU, r(2) - 0.5, r(3) - 0.5);
                let size = Vec3::new(0.55, 0.22, 0.4) * (0.6 + 0.7 * r(4));
                snow::rock(
                    earth,
                    p,
                    size,
                    turn,
                    lining(land).shade(0.8 + 0.4 * r(5)),
                    seed,
                );
            }
            // Grass at the edge.
            if i % 2 == k && (land != Homeland::Desert || r(6) > 0.6) {
                let (out, up) = ends[0][2];
                let p = at(
                    points[i] + section[i].0 * side * (out + 0.5 * r(7) - 0.3),
                    up - 0.06,
                );
                let tall = 0.18 + 0.3 * r(8);
                props::tuft(earth, p, tall, 0.22, 6, 0.025, turf.shade(1.5), seed);
            }
        }
        if d.broken && i % 5 == 0 {
            put(
                earth,
                Prop::Weeds,
                at(points[i], 0.0),
                hash(i as i32, 4) * 6.0,
            );
        }
    }
    // Stakes where it is still to be dug.
    for i in (dug..points.len()).step_by(4) {
        let p = at(points[i], 0.0);
        earth.beam(
            p - Vec3::Y * 0.3,
            p + Vec3::Y * 0.8,
            0.1,
            0.1,
            Vec3::Z,
            SILVERED,
        );
    }
}

fn put(s: &mut Shell, prop: Prop, at: Vec3, yaw: f32) {
    let to = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw));
    s.place(&prop.shell(), to);
}

/// The sluice astride the ditch, which runs along z: two piers, a gate that
/// is wound up and down, and a plank to cross by.
pub fn sluice(land: Homeland, look: Look) -> Shell {
    let mut s = Shell::default();
    let stone = match land {
        Homeland::Woods => PLANKS,
        Homeland::Desert => MUD,
        Homeland::Snow => STONE,
        Homeland::Valley => RUBBLE,
    };
    let ruined = look == Look::Ruined;
    let high = match look {
        Look::Site(0) => 0.0,
        Look::Site(1) => 0.6,
        Look::Site(2) => 1.2,
        Look::Ruined => 0.8,
        _ => 1.6,
    };
    for side in [-1.0, 1.0f32] {
        let x = side * 1.75;
        if high > 0.0 {
            let tall = if ruined && side > 0.0 {
                high * 0.5
            } else {
                high
            };
            s.block(
                Vec3::new(x - 0.55, -0.9, -1.0),
                Vec3::new(x + 0.55, tall, 1.0),
                stone,
            );
            if !ruined && high >= 1.6 {
                s.block(
                    Vec3::new(x - 0.65, tall, -1.1),
                    Vec3::new(x + 0.65, tall + 0.14, 1.1),
                    DRESSED,
                );
            }
        }
    }
    if look == Look::Site(0) {
        for (x, z) in [(-2.3, -1.0), (2.3, -1.0), (2.3, 1.0), (-2.3, 1.0)] {
            s.beam(
                Vec3::new(x, -0.3, z),
                Vec3::new(x, 0.9, z),
                0.11,
                0.11,
                Vec3::Z,
                SILVERED,
            );
        }
    }
    if matches!(look, Look::Whole | Look::Worn | Look::Site(3)) {
        // Frame, gate and windlass.
        for side in [-1.2, 1.2f32] {
            s.beam(
                Vec3::new(side, -0.5, 0.0),
                Vec3::new(side, 3.2, 0.0),
                0.24,
                0.26,
                Vec3::Z,
                OAK,
            );
        }
        s.beam(
            Vec3::new(-1.6, 3.1, 0.0),
            Vec3::new(1.6, 3.1, 0.0),
            0.22,
            0.24,
            Vec3::Z,
            OAK,
        );
        let gate = if look == Look::Site(3) { 1.5 } else { 0.55 };
        for k in 0..5 {
            if look == Look::Worn && k == 3 {
                continue;
            }
            let y = gate + 0.27 * k as f32;
            s.block(
                Vec3::new(-1.15, y - 0.12, -0.06),
                Vec3::new(1.15, y + 0.12, 0.06),
                PLANKS.shade(0.7 + 0.08 * k as f32),
            );
        }
        for side in [-0.5, 0.5f32] {
            s.beam(
                Vec3::new(side, gate, 0.0),
                Vec3::new(side, 3.45, 0.0),
                0.08,
                0.08,
                Vec3::Z,
                OAK,
            );
        }
        let hub = Vec3::new(1.55, 3.45, 0.0);
        props::log(&mut s, Vec3::new(-1.3, 3.45, 0.0), hub, 0.09);
        for k in 0..4 {
            let a = k as f32 * TAU / 8.0;
            let arm = Vec3::new(0.0, a.cos(), a.sin()) * 0.55;
            s.beam(hub - arm, hub + arm, 0.07, 0.07, Vec3::X, OAK.shade(1.4));
        }
        for z in [0.55, 0.9] {
            s.beam(
                Vec3::new(-2.2, 1.78, z),
                Vec3::new(2.2, 1.78, z),
                0.32,
                0.08,
                Vec3::Y,
                SILVERED.shade(0.7),
            );
        }
    }
    if matches!(look, Look::Site(_)) {
        for k in 0..18 {
            let r = |m| hash(k, m + 12);
            let at = Vec3::new(3.6 + r(1) * 1.6, 0.12 + r(2) * 0.3, (r(3) - 0.5) * 3.0);
            snow::rock(
                &mut s,
                at,
                Vec3::new(0.45, 0.3, 0.35),
                Quat::from_rotation_y(r(4) * TAU),
                RUBBLE,
                k,
            );
        }
        props::log(
            &mut s,
            Vec3::new(-3.6, 0.2, -2.0),
            Vec3::new(-3.4, 0.2, 2.0),
            0.18,
        );
        props::log(
            &mut s,
            Vec3::new(-4.0, 0.2, -1.8),
            Vec3::new(-3.9, 0.2, 2.2),
            0.18,
        );
    }
    if ruined {
        s.beam(
            Vec3::new(-1.4, 0.2, 0.3),
            Vec3::new(1.0, 0.0, 1.4),
            0.24,
            0.2,
            Vec3::Y,
            OAK,
        );
        for (x, z) in [(-2.4, 1.3), (2.5, -1.0), (0.4, 0.2)] {
            put(&mut s, Prop::Weeds, Vec3::new(x, 0.0, z), x);
        }
    }
    s
}

/// A water wheel about its own hub, turning about z, `r` metres. In the
/// desert it lifts the water in pots.
pub fn wheel(land: Homeland, r: f32, worn: bool) -> Shell {
    let mut s = Shell::default();
    let wide = 0.45;
    let turns = 24;
    let rim = |k: i32, radius: f32, z: f32| {
        let a = TAU * k as f32 / turns as f32;
        Vec3::new(a.cos() * radius, a.sin() * radius, z)
    };
    for z in [-wide, wide] {
        for k in 0..turns {
            for (radius, deep) in [(r - 0.12, 0.16), (r * 0.72, 0.1)] {
                s.beam(
                    rim(k, radius, z),
                    rim(k + 1, radius, z),
                    deep,
                    0.11,
                    Vec3::Z,
                    OAK.shade(0.85),
                );
            }
        }
        for k in 0..4 {
            s.beam(
                rim(k * 3, r - 0.1, z),
                rim(k * 3 + 12, r - 0.1, z),
                0.14,
                0.1,
                Vec3::Z,
                OAK,
            );
        }
    }
    for k in 0..turns {
        if worn && k % 7 == 2 {
            continue;
        }
        let out = rim(k, 1.0, 0.0);
        let turn = Quat::from_rotation_z(TAU * k as f32 / turns as f32);
        s.cuboid(
            out * (r - 0.04),
            Vec3::new(0.34, 0.05, wide * 2.0 + 0.12),
            turn,
            PLANKS.shade(0.6 + 0.4 * hash(k, 5)),
        );
        if land == Homeland::Desert && k % 2 == 0 {
            let mut jar = Shell::default();
            let ring = [
                (0.1, -0.2),
                (0.17, -0.04),
                (0.14, 0.14),
                (0.08, 0.2),
                (0.11, 0.24),
            ];
            jar.lathe(Vec3::ZERO, &ring, 8, JAR.shade(0.85 + 0.3 * hash(k, 6)));
            s.place(
                &jar,
                Transform::from_translation(out * r + Vec3::Z * (wide + 0.22)).with_rotation(turn),
            );
        }
    }
    props::log(
        &mut s,
        Vec3::new(0.0, 0.0, -wide - 0.45),
        Vec3::new(0.0, 0.0, wide + 0.9),
        0.2,
    );
    s
}
