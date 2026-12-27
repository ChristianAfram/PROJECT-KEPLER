//! Where the people of an evening stand. The simulation knows who is beside whom
//! and at what hour; the ground they stand on is the viewer's (`approximate`).

use std::collections::BTreeMap;

use bevy::prelude::*;
use kepler_sim::PersonId;
use kepler_sim::valley::{Field, Valley};

use crate::settlement::plan::Square;

/// How far from any roof a group stands, so that the eye behind it stays clear.
const ROOF_CLEAR_M: f32 = 17.0;
const FIELD_CLEAR_M: f32 = 9.0;
const RIVER_CLEAR_M: f32 = 45.0;
/// Rings and places on each that are tried for open ground, and how far apart the
/// rings are.
const RINGS: u32 = 40;
const AROUND: u32 = 24;
const RING_M: f32 = 3.0;

/// How far behind the middle, and to its side, whoever is lived in stands.
const MINE_BACK_M: f32 = 2.2;
const MINE_SIDE_M: f32 = 2.6;
/// The others stand in a loose half circle about the middle, turned to whoever is
/// lived in: how far out it reaches ahead and to the sides, how much farther the next
/// one is, and the most on one. Deeper than wide, or from a low eye it reads as a row.
const DEEP_M: f32 = 4.4;
const WIDE_M: f32 = 3.0;
const NEXT_M: f32 = 1.4;
const ON_ONE: usize = 6;
/// Where the half circle begins and ends, radians from straight ahead, the eye's
/// left first. The left end stops short, so that nobody stands behind me.
const FROM: f32 = -1.15;
const TO: f32 = 1.75;
/// How far from the circle somebody may stand.
const LOOSE_M: f32 = 0.35;

/// A place and the way to face there, east and north.
pub(crate) type Stand = ([f32; 2], [f32; 2]);

fn off_field(field: &Field, at: [f32; 2]) -> f32 {
    let along = Vec2::from_angle(-field.angle).rotate(Vec2::from(at) - Vec2::from(field.centre));
    let out = along.abs() - Vec2::from(field.size) / 2.0;
    out.max(Vec2::ZERO).length()
}

fn off_line(line: &[[f32; 2]], at: Vec2) -> f32 {
    let parts = line.windows(2).map(|p| {
        let (a, b) = (Vec2::from(p[0]), Vec2::from(p[1]));
        let along = ((at - a).dot(b - a) / (b - a).length_squared().max(1e-3)).clamp(0.0, 1.0);
        at.distance(a.lerp(b, along))
    });
    parts.fold(f32::INFINITY, f32::min)
}

fn is_open(valley: &Valley, roofs: &[[f32; 2]], at: [f32; 2]) -> bool {
    let p = Vec2::from(at);
    roofs
        .iter()
        .all(|r| p.distance(Vec2::from(*r)) >= ROOF_CLEAR_M)
        && valley
            .fields
            .iter()
            .all(|f| off_field(f, at) >= FIELD_CLEAR_M)
        && off_line(&valley.river, p) >= RIVER_CLEAR_M
}

/// Open ground as near to `from` as there is, or else `from` itself.
pub(crate) fn open_ground(valley: &Valley, from: [f32; 2]) -> [f32; 2] {
    let square = Square::new(valley);
    let roofs: Vec<[f32; 2]> = valley
        .homes
        .iter()
        .chain(&valley.workshops)
        .copied()
        .chain([square.barn, square.silo])
        .collect();
    let rings = (0..RINGS).flat_map(|ring| {
        (0..AROUND).map(move |n| {
            let angle = std::f32::consts::TAU * n as f32 / AROUND as f32;
            let out = ring as f32 * RING_M;
            [from[0] + out * angle.cos(), from[1] + out * angle.sin()]
        })
    });
    rings
        .into_iter()
        .find(|at| is_open(valley, &roofs, *at))
        .unwrap_or(from)
}

/// Whoever is lived in near the eye, the others in rows beyond, turned to them.
/// `ahead` is the way the eye looks, of unit length.
pub(crate) fn arrange(
    middle: [f32; 2],
    ahead: [f32; 2],
    me: PersonId,
    others: &[PersonId],
) -> BTreeMap<PersonId, Stand> {
    let (ahead, middle) = (Vec2::from(ahead), Vec2::from(middle));
    let right = Vec2::new(ahead.y, -ahead.x);
    let mine = middle - ahead * MINE_BACK_M - right * MINE_SIDE_M;
    let mut all = BTreeMap::from([(me, (mine.to_array(), ahead.to_array()))]);
    for (ring, of_ring) in others.chunks(ON_ONE).enumerate() {
        // Every other half circle stands in the gaps of the one before.
        let shift = if ring % 2 == 1 { 0.5 } else { 0.0 };
        let step = (TO - FROM) / of_ring.len() as f32;
        for (n, who) in of_ring.iter().enumerate() {
            let angle = FROM + (n as f32 + 0.5 + shift * 0.6) * step;
            // The same person always a little off in the same way.
            let loose = ((who.0 * 37) % 11) as f32 / 10.0 - 0.5;
            let out = ring as f32 * NEXT_M + 2.0 * LOOSE_M * loose;
            let at = middle
                + ahead * angle.cos() * (DEEP_M + out)
                + right * angle.sin() * (WIDE_M + out);
            let facing = (mine - at).normalize_or(-ahead);
            all.insert(*who, (at.to_array(), facing.to_array()));
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::Sim;

    #[test]
    fn everybody_stands_apart_on_open_ground() {
        let sim = Sim::new(7);
        let valley = Valley::generate_in(sim.world().homeland, 7);
        let at = open_ground(&valley, valley.homes[0]);
        let homes = valley.homes.iter();
        let near = homes.map(|h| Vec2::from(*h).distance(Vec2::from(at)));
        assert!(near.fold(f32::INFINITY, f32::min) >= ROOF_CLEAR_M);

        let others: Vec<PersonId> = (1..16).map(PersonId).collect();
        let all = arrange(at, [1.0, 0.0], PersonId(0), &others);
        assert_eq!(all.len(), 16);
        for (a, one) in &all {
            for (b, two) in &all {
                let apart = Vec2::from(one.0).distance(Vec2::from(two.0));
                assert!(a == b || apart > 0.9, "{a} {b} {apart}");
            }
        }
        let mine = all[&PersonId(0)].0[0];
        assert!(others.iter().all(|p| all[p].0[0] > mine), "beyond me");
        for (at, facing) in others.iter().map(|p| all[p]) {
            let to_me = Vec2::from(all[&PersonId(0)].0) - Vec2::from(at);
            assert!(
                to_me.normalize().dot(Vec2::from(facing)) > 0.99,
                "turned to me"
            );
        }
    }
}
