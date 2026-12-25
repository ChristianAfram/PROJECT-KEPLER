//! Water led where it is wanted: the channel's ditch with its sluice, the race
//! that feeds a mill, and the wheel. The ditch follows the ground as it lies;
//! the sim knows that the fields are watered, not which way the water runs.

use std::f32::consts::TAU;

use bevy::prelude::*;
use kepler_sim::Homeland;
use kepler_sim::valley::Valley;
use kepler_sim::works::WorkKind;

use super::super::cottage::{DRESSED, OAK, RUBBLE, SILVERED};
use super::super::mesh::{Shell, Surf, hash, noise};
use super::super::plan;
use super::super::props::{self, Prop};
use super::super::snow;
use super::Look;
use crate::scans::Scan;
use crate::space;

const STONE: Surf = Surf::new(Scan::DryStone, 1.4, [2.6, 3.2, 3.8]);
const PLANKS: Surf = Surf::new(Scan::Planks, 1.8, [1.8, 1.6, 1.3]);
const SPOIL: Surf = Surf::new(Scan::Chips, 1.3, [0.95, 0.85, 0.75]);
const TURF: Surf = Surf::new(Scan::Turf, 1.6, [0.46, 0.58, 0.33]);
const MUD: Surf = Surf::new(Scan::Mud, 1.6, [2.0, 1.8, 1.7]);
const JAR: Surf = Surf::new(Scan::Tiles, 1.3, [0.95, 1.25, 1.5]);
const WATER: Surf = Surf::new(Scan::Clay, 2.0, [1.0, 1.0, 1.0]);

/// Metres from the middle of the river where led water leaves it.
const INTAKE_M: f32 = 14.0;
/// Nearer the river than this its own shores are the banks.
const SHORE_M: f32 = 30.0;
const LONGEST_M: f32 = 800.0;
/// Height of the water above the ground.
const FILL_M: f32 = 0.16;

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

/// The channel: out of the river, through the sluice, to the nearest field.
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
    let long = sluice.distance(end).min(LONGEST_M);
    let way = (end - sluice).normalize_or(inland);
    let mut out = vec![river + inland * INTAKE_M, sluice];
    let steps = (long / 12.0).ceil().max(1.0) as usize;
    let side = way.perp();
    for k in 1..=steps {
        let t = k as f32 / steps as f32;
        let sway = 7.0 * (t * TAU).sin() * (t * std::f32::consts::PI).sin();
        out.push(sluice + way * long * t + side * sway);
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

/// What a ditch is lined with.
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

/// Banks into `earth`, the water or the dry bed into `water`, along `line` in
/// valley metres; both in the frame `into` turns render space into.
pub fn ditch(
    earth: &mut Shell,
    water: &mut Shell,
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
    let points = stations(line, 4.0);
    let dug = ((points.len() - 1) as f32 * d.dug).ceil() as usize;
    let across = |i: usize| {
        let (a, b) = (
            points[i.saturating_sub(1)],
            points[(i + 1).min(points.len() - 1)],
        );
        (b - a).normalize_or(Vec2::X).perp()
    };
    for i in 0..dug {
        let (a, b) = (points[i], points[i + 1]);
        let (na, nb) = (across(i), across(i + 1));
        let surface = [
            at(a - na * d.half, FILL_M),
            at(b - nb * d.half, FILL_M),
            at(b + nb * d.half, FILL_M),
            at(a + na * d.half, FILL_M),
        ];
        if wet {
            water.face(surface, WATER);
        } else {
            earth.face(surface, MUD.shade(0.55));
        }
        if a.distance(river_point(valley, a.to_array())) < SHORE_M {
            continue;
        }
        for side in [-1.0, 1.0f32] {
            if d.broken && hash(i as i32, side as i32 + 2) < 0.3 {
                continue;
            }
            let tall = if d.broken { d.bank * 0.55 } else { d.bank };
            // Out from the water's edge: (across, up).
            let profile = [
                (d.half - 0.02, -0.1),
                (d.half + 0.12, tall),
                (d.half + 0.55, tall - 0.03),
                (d.half + 1.15, -0.15),
            ];
            let p = |end: Vec2, n: Vec2, (out, up): (f32, f32)| {
                let lump = 0.06 * noise(end.x * 0.4, end.y * 0.4 + out);
                at(end + n * side * out, up + if up > 0.0 { lump } else { 0.0 })
            };
            for (k, pair) in profile.windows(2).enumerate() {
                let quad = [
                    p(a, na, pair[0]),
                    p(b, nb, pair[0]),
                    p(b, nb, pair[1]),
                    p(a, na, pair[1]),
                ];
                let quad = if side < 0.0 {
                    quad
                } else {
                    [quad[1], quad[0], quad[3], quad[2]]
                };
                let surf = [lining(land), lining(land).shade(1.15), SPOIL][k];
                earth.face(quad, surf.shade(0.85 + 0.3 * hash(i as i32, k as i32)));
            }
        }
        if d.broken && i % 3 == 0 {
            put(earth, Prop::Weeds, at(a, 0.0), hash(i as i32, 4) * 6.0);
        }
    }
    // Stakes where it is still to be dug.
    for i in (dug..points.len()).step_by(3) {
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
