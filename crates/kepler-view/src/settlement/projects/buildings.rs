//! What the works look like: each a footprint of one or more [`Bay`]s, walls
//! and roofs in the building tradition of the land, and the things that make
//! out its use. Staked ground, foundations, walls in their scaffolding, half a
//! roof and the ruin all follow from the same footprint.
//!
//! All of it is in the work's own frame: +z is the front, y up from its floor.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;
use kepler_sim::Homeland;
use kepler_sim::works::WorkKind;

use super::super::cottage::{ATTIC, DRESSED, OAK, RUBBLE, SILVERED, SINK_M, thatch_surf};
use super::super::desert::{self, Room};
use super::super::mesh::{Shell, Surf, hash};
use super::super::plan::Cover;
use super::super::props::{self, Prop};
use super::super::roof::Roof;
use super::super::wall::{self, Age, Hole, Trim, Wall};
use super::super::{snow, woods, works};
use crate::scans::Scan;

const STONE: Surf = Surf::new(Scan::DryStone, 1.5, [2.3, 3.0, 4.4]);
const MUD: Surf = Surf::new(Scan::Clay, 2.0, [2.2, 1.95, 1.95]);
const BRICK: Surf = Surf::new(Scan::Mud, 1.6, [2.6, 2.4, 2.45]);
const LOG: Surf = Surf::new(Scan::Planks, 2.0, [2.0, 1.75, 1.4]);
const TURF: Surf = Surf::new(Scan::Turf, 1.6, [0.46, 0.58, 0.33]);
const BOARDS: Surf = Surf::new(Scan::Planks, 2.0, [1.9, 1.7, 1.45]);
const CARVED: Surf = Surf::new(Scan::Planks, 1.4, [2.6, 1.1, 0.7]);
const SHINGLE: Surf = Surf::new(Scan::Shingles, 2.1, [0.52, 0.47, 0.43]);
const SLATE: Surf = Surf::new(Scan::Shingles, 2.1, [0.3, 0.3, 0.33]);
const TILE: Surf = Surf::new(Scan::Tiles, 1.7, [0.62, 0.85, 1.1]);
/// The hall's roof is seen from far: larger tiles and less busy.
const HALL_TILE: Surf = Surf::new(Scan::Tiles, 3.2, [0.6, 0.83, 1.08]);
const PALM_WOOD: Surf = Surf::new(Scan::Planks, 1.4, [2.6, 2.1, 1.5]);
const FROND: Surf = Surf::new(Scan::Reed, 1.3, [1.0, 1.1, 0.75]);
const HAY: Surf = Surf::new(Scan::Thatch, 0.9, [3.2, 2.7, 1.4]);
const HERB: Surf = Surf::new(Scan::Thatch, 0.7, [0.8, 1.5, 0.55]);
const BLOOM: Surf = Surf::new(Scan::Thatch, 0.5, [2.6, 1.6, 3.4]);
const SACK: Surf = Surf::new(Scan::Clay, 0.6, [2.3, 2.9, 3.6]);
const IRON: Surf = Surf::new(Scan::Planks, 1.0, [0.22, 0.2, 0.19]);
const COAL: Surf = Surf::new(Scan::Chips, 0.8, [0.12, 0.12, 0.13]);
const BRONZE: Surf = Surf::new(Scan::Clay, 0.6, [1.6, 1.3, 0.55]);
const CORD: Surf = Surf::new(Scan::Planks, 0.5, [3.6, 3.2, 2.4]);
const MILLSTONE: Surf = Surf::new(Scan::OldStone, 1.0, [1.3, 1.25, 1.15]);

/// The most a work reaches from its middle, metres, its stacks and yard
/// included.
pub const PLOT_HALF_M: f32 = 14.0;

/// How the top of a bay is closed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Top {
    /// A pitched roof with its ridge along x, at this pitch in degrees.
    Gable(f32),
    /// A flat roof behind a parapet.
    Flat,
    /// Barrel vaults side by side.
    Vaults,
    /// A dome on a flat roof.
    Dome,
}

/// One rectangle of building.
#[derive(Clone, Copy, Debug)]
pub struct Bay {
    /// Its middle, x and z.
    pub at: Vec2,
    pub half: Vec2,
    /// Height of its floor, and of its walls above that.
    pub base: f32,
    pub high: f32,
    pub top: Top,
}

impl Bay {
    fn centre(&self) -> Vec3 {
        Vec3::new(self.at.x, self.base, self.at.y)
    }

    fn walls(&self) -> [Wall; 4] {
        Wall::around(self.half.x * 2.0, self.half.y * 2.0)
    }

    fn rise(&self) -> f32 {
        match self.top {
            Top::Gable(pitch) => self.half.y * pitch.to_radians().tan(),
            _ => 0.0,
        }
    }
}

/// The footprint of a work of this kind in this land. Clearings and channels
/// are no buildings; theirs is the sluice.
pub fn plan(kind: WorkKind, land: Homeland) -> Vec<Bay> {
    use Homeland::{Desert, Snow, Woods};
    let bay = |x: f32, z: f32, hx: f32, hz: f32, base: f32, high: f32, top: Top| Bay {
        at: Vec2::new(x, z),
        half: Vec2::new(hx, hz),
        base,
        high,
        top,
    };
    let gable = |pitch: f32| match land {
        Desert => Top::Flat,
        Snow => Top::Gable(37.0),
        _ => Top::Gable(pitch),
    };
    vec![match kind {
        WorkKind::Storehouse => match land {
            Desert => bay(0.0, 0.0, 5.4, 3.6, 0.9, 3.4, Top::Vaults),
            Woods => bay(0.0, -0.6, 4.6, 3.3, 1.7, 3.0, gable(46.0)),
            Snow => bay(0.0, -0.6, 5.0, 3.3, 1.1, 2.7, gable(37.0)),
            _ => bay(0.0, -0.6, 5.0, 3.3, 1.2, 4.0, gable(46.0)),
        },
        WorkKind::Mill => match land {
            Desert => bay(0.0, 0.4, 3.3, 2.9, 0.3, 3.6, Top::Dome),
            _ => bay(0.0, 0.4, 3.6, 2.9, 0.35, 3.4, gable(48.0)),
        },
        WorkKind::Smithy => bay(0.6, -2.2, 3.6, 2.3, 0.0, 2.8, gable(40.0)),
        WorkKind::Healer => match land {
            Desert => bay(0.6, -2.6, 4.2, 2.7, 0.3, 3.1, Top::Flat),
            _ => bay(0.6, -2.6, 4.2, 2.7, 0.3, 2.5, gable(48.0)),
        },
        WorkKind::Barn => match land {
            Desert => bay(0.0, -1.0, 7.4, 4.2, 0.0, 4.2, Top::Flat),
            Snow => bay(0.0, -1.0, 7.0, 4.4, 0.0, 1.5, Top::Gable(44.0)),
            _ => bay(0.0, -1.0, 7.4, 4.3, 0.0, 3.2, gable(52.0)),
        },
        WorkKind::Hall => match land {
            Desert => bay(0.0, -0.6, 6.6, 5.2, 0.6, 5.0, Top::Dome),
            Snow => bay(0.0, -0.6, 7.4, 4.8, 0.3, 2.8, Top::Gable(43.0)),
            _ => bay(0.0, -0.6, 7.4, 4.8, 0.5, 4.2, gable(52.0)),
        },
        WorkKind::Channel => bay(0.0, 0.0, 2.1, 1.3, 0.0, 1.3, Top::Flat),
        WorkKind::Clearing => bay(0.0, 0.0, 6.0, 6.0, 0.0, 0.0, Top::Flat),
        // What only the villages of a planet build is never in a land that is seen.
        _ => bay(0.0, 0.0, 2.1, 1.3, 0.0, 1.3, Top::Flat),
    }]
}

/// Where a finished work stands and what its users need to know of it.
pub struct Finished {
    /// Walls, roofs and what never moves.
    pub body: Shell,
    pub glass: Shell,
    /// The same building in a few dozen triangles.
    pub far: Shell,
    /// Fire that shows while somebody works, and where its smoke leaves.
    pub embers: Shell,
    pub smoke: Option<Vec3>,
}

fn age(bumps: f32, seed: usize) -> Age {
    Age {
        bumps,
        seed: seed as f32 * 3.7,
    }
}

/// The openings of a bay, wall by wall, the door of the front first.
fn openings(kind: WorkKind, bay: &Bay) -> [Vec<Hole>; 4] {
    let (w, d, high) = (bay.half.x * 2.0, bay.half.y * 2.0, bay.high);
    let window = |u: f32, wide: f32, v: f32, tall: f32| Hole::new(u, wide, v, tall);
    let slit = |u: f32| Hole::new(u, 0.28, high - 1.2, 0.6);
    let low = high.min(2.5);
    match kind {
        WorkKind::Storehouse => {
            let door = Hole::new(w * 0.5, 2.0, 0.0, low - 0.15);
            [
                vec![door, slit(1.3), slit(2.8), slit(w - 2.8), slit(w - 1.3)],
                vec![slit(d * 0.3), slit(d * 0.7)],
                vec![slit(2.0), slit(w - 2.0)],
                vec![slit(d * 0.3), slit(d * 0.7)],
            ]
        }
        WorkKind::Mill => [
            vec![
                Hole::new(w * 0.34, 1.1, 0.0, 2.0),
                window(w * 0.72, 0.8, 1.1, 0.9),
            ],
            vec![window(d * 0.5, 0.7, 1.2, 0.8)],
            Vec::new(),
            vec![window(d * 0.5, 0.7, 1.2, 0.8)],
        ],
        WorkKind::Smithy => [
            vec![
                Hole::new(w * 0.62, 2.6, 0.0, 2.2),
                window(w * 0.16, 0.6, 1.1, 0.7),
            ],
            vec![window(d * 0.5, 0.6, 1.2, 0.6)],
            Vec::new(),
            Vec::new(),
        ],
        WorkKind::Healer => [
            vec![
                Hole::new(w * 0.5, 1.0, 0.0, 1.95),
                window(w * 0.2, 0.9, 0.9, 0.9),
                window(w * 0.8, 0.9, 0.9, 0.9),
            ],
            vec![window(d * 0.5, 0.8, 0.9, 0.9)],
            vec![window(w * 0.3, 0.7, 1.0, 0.8)],
            vec![window(d * 0.5, 0.8, 0.9, 0.9)],
        ],
        WorkKind::Barn => [
            vec![Hole::new(
                w * 0.5,
                3.6,
                0.0,
                if high < 2.0 { high } else { 3.0 },
            )],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ],
        WorkKind::Hall => {
            let tall = (high - 1.6).clamp(0.8, 2.0);
            let sill = (high - tall - 0.5).max(0.8);
            let lights = |length: f32, at: &[f32]| {
                at.iter()
                    .map(|s| window(length * s, 0.8, sill, tall))
                    .collect::<Vec<_>>()
            };
            let mut front = vec![Hole::new(w * 0.5, 2.2, 0.0, (high - 0.2).min(2.8))];
            front.extend(lights(w, &[0.1, 0.26, 0.74, 0.9]));
            [
                front,
                lights(d, &[0.3, 0.7]),
                lights(w, &[0.2, 0.5, 0.8]),
                lights(d, &[0.3, 0.7]),
            ]
        }
        _ => Default::default(),
    }
}

/// Two broad leaves of planks, one ajar, before a dark floor.
fn great_doors(s: &mut Shell, front: &Wall, h: &Hole, paint: Surf) {
    let (wide, high) = ((h.u1 - h.u0) * 0.5, h.v1 - 0.06);
    let p = |u, v| front.at(u, v, 0.7);
    s.face(
        [p(h.u0, 0.0), p(h.u1, 0.0), p(h.u1, h.v1), p(h.u0, h.v1)],
        ATTIC.shade(0.5),
    );
    for (side, edge, open) in [(-1.0f32, h.u0, 0.0), (1.0, h.u1, 0.5f32)] {
        let hinge = front.at(edge, 0.0, -0.08);
        let turn = Quat::from_rotation_y(side * open);
        let toward = turn * (front.right * -side);
        let boards = (wide / 0.3).round() as i32;
        for k in 0..boards {
            let each = wide / boards as f32;
            let centre = hinge + toward * (each * (k as f32 + 0.5)) + Vec3::Y * high * 0.5;
            let shade = 0.75 + 0.45 * hash(k, side as i32 + 9);
            let size = Vec3::new(each - 0.02, high, 0.07);
            s.cuboid(centre, size, turn, paint.shade(shade));
        }
        for y in [0.4, high - 0.35] {
            let centre = hinge + toward * wide * 0.5 + Vec3::Y * y + turn * Vec3::Z * 0.06;
            s.cuboid(centre, Vec3::new(wide * 0.95, 0.14, 0.04), turn, OAK);
        }
    }
    s.beam(
        front.at(h.u0 - 0.25, h.v1 + 0.12, -0.1),
        front.at(h.u1 + 0.25, h.v1 + 0.12, -0.1),
        0.28,
        0.24,
        front.out,
        OAK,
    );
}

/// Walls of a bay from its floor up, with openings and what closes them.
fn walls(s: &mut Shell, glass: &mut Shell, kind: WorkKind, land: Homeland, bay: &Bay, worn: bool) {
    let holes = openings(kind, bay);
    let sides = bay.walls();
    let (w, d, high) = (bay.half.x * 2.0, bay.half.y * 2.0, bay.high);
    let great = matches!(kind, WorkKind::Barn);
    let is_door = |side: usize, k: usize, h: &Hole| side == 0 && k == 0 && h.v0 < 0.1;
    let mut body = Shell::default();
    let mut panes = Shell::default();
    let trim = |frame: Surf, sill: Surf| Trim {
        depth: 0.18,
        frame,
        sill,
        shutter: matches!(kind, WorkKind::Healer | WorkKind::Mill).then_some(CARVED.shade(0.8)),
        ruin: worn,
    };
    let mut pane = kind as usize;
    let (frame, paint) = match land {
        Homeland::Desert => (PALM_WOOD.shade(0.7), PALM_WOOD.shade(0.55)),
        Homeland::Snow => (CARVED.shade(1.3), SILVERED.shade(0.55)),
        _ => (OAK.shade(1.3), BOARDS.shade(0.8)),
    };
    match land {
        Homeland::Valley => {
            let stone = match kind {
                WorkKind::Storehouse | WorkKind::Hall => DRESSED.shade(0.92),
                _ => RUBBLE,
            };
            for (i, (side, holes)) in sides.iter().zip(&holes).enumerate() {
                wall::surface(
                    &mut body,
                    side,
                    [-0.05, high],
                    holes,
                    stone,
                    0.0,
                    age(0.035, i),
                );
                for (k, h) in holes.iter().enumerate() {
                    if is_door(i, k, h) {
                        continue;
                    }
                    pane += 3;
                    wall::window(
                        &mut body,
                        &mut panes,
                        side,
                        h,
                        stone,
                        trim(frame, DRESSED),
                        pane,
                    );
                }
            }
            // Quoins of cut stone at the corners.
            for side in &sides {
                let mut v = 0.0;
                let mut k = 0;
                while v + 0.34 < high {
                    let long = if k % 2 == 0 { 0.62 } else { 0.38 };
                    for u in [long * 0.5, side.length - long * 0.5] {
                        let size = Vec3::new(long, 0.32, 0.1);
                        side.slab(&mut body, [u, v + 0.17], size, 0.05, DRESSED);
                    }
                    v += 0.34;
                    k += 1;
                }
            }
        }
        Homeland::Desert => {
            let room = Room {
                w,
                d,
                high,
                surf: MUD,
                seed: kind as u8 as f32 * 7.0,
                ruin: worn,
            };
            room.walls(&mut body, &holes, high - 0.5);
            for (i, (side, holes)) in sides.iter().zip(&holes).enumerate() {
                for (k, h) in holes.iter().enumerate() {
                    if is_door(i, k, h) {
                        continue;
                    }
                    pane += 3;
                    desert::small_window(&mut body, &mut panes, side, h, desert::trim(worn), pane);
                }
            }
            desert::beams(&mut body, w, d * 0.5 - 0.11, high - 0.66, kind as usize);
        }
        Homeland::Woods => {
            woods::log_walls(&mut body, w, d, high, &holes, LOG, 0.8);
            woods::openings(
                &mut body,
                &mut panes,
                w,
                d,
                &holes,
                trim(frame, frame),
                &mut pane,
            );
        }
        Homeland::Snow => {
            for (i, (side, holes)) in sides.iter().zip(&holes).enumerate() {
                if i == 0 {
                    works::boarding(&mut body, side, 0.0, |_| high, SILVERED.shade(0.65));
                    let p = |u, v| side.at(u, v, 0.02);
                    body.face([p(0.0, 0.0), p(w, 0.0), p(w, high), p(0.0, high)], ATTIC);
                } else {
                    wall::surface(
                        &mut body,
                        side,
                        [-0.05, high],
                        holes,
                        STONE,
                        0.0,
                        age(0.06, i),
                    );
                }
                for (k, h) in holes.iter().enumerate() {
                    if is_door(i, k, h) {
                        continue;
                    }
                    pane += 3;
                    let proud = Wall {
                        foot: side.foot + side.out * 0.08,
                        ..*side
                    };
                    wall::window(
                        &mut body,
                        &mut panes,
                        &proud,
                        h,
                        frame,
                        trim(frame, frame),
                        pane,
                    );
                }
            }
            // Banks of stone and sod against the weather sides.
            for (i, side) in sides.iter().enumerate().skip(1) {
                let tall = (high * 0.8).min(1.5);
                let (a, b) = (side.at(0.0, 0.0, 0.0), side.at(side.length, 0.0, 0.0));
                snow::bank(&mut body, a, b, tall, 3.0 + i as f32);
            }
        }
    }
    let front = sides[0];
    let proud = Wall {
        foot: front.foot + front.out * 0.12,
        ..front
    };
    if let Some(h) = holes[0].first().filter(|h| h.v0 < 0.1) {
        if great || matches!(kind, WorkKind::Storehouse | WorkKind::Hall) {
            great_doors(&mut body, &proud, h, paint);
        } else if kind == WorkKind::Smithy {
            // An open doorway into the dark of the forge.
            let p = |u, v| front.at(u, v, 0.8);
            body.face(
                [p(h.u0, 0.0), p(h.u1, 0.0), p(h.u1, h.v1), p(h.u0, h.v1)],
                ATTIC.shade(0.6),
            );
            front.timber(&mut body, [h.u0, h.v1], [h.u1, h.v1], 0.22, OAK);
        } else {
            wall::door(
                &mut body,
                &proud,
                h,
                paint,
                frame,
                DRESSED.shade(0.8),
                false,
            );
        }
    }
    if worn {
        // Holes where the face has fallen out, the stones below them.
        for (i, side) in sides.iter().enumerate() {
            let n = (side.length / 3.5) as i32 + 1;
            for k in 0..n {
                let r = |m| hash(i as i32 * 31 + k + kind as i32 * 101, m);
                let u = side.length * (k as f32 + 0.2 + 0.6 * r(1)) / n as f32;
                let v = 0.5 + r(2) * (high - 1.2).max(0.0);
                let near = |h: &Hole| u > h.u0 - 0.7 && u < h.u1 + 0.7;
                if holes[i].iter().any(near) {
                    continue;
                }
                let proud = if land == Homeland::Woods { -0.2 } else { -0.07 };
                let at = |du: f32, dv: f32| side.at(u + du, v + dv, proud);
                body.face(
                    [
                        at(-0.5 * r(3) - 0.2, -0.3 * r(4) - 0.1),
                        at(0.4 * r(5) + 0.15, -0.35),
                        at(0.5 * r(6) + 0.2, 0.3 * r(7) + 0.1),
                        at(-0.15, 0.45 * r(8) + 0.2),
                    ],
                    ATTIC.shade(1.6),
                );
                for j in 0..5 {
                    let foot = side.at(u + r(9 + j) - 0.5, 0.0, -0.45 - 0.5 * r(20 + j));
                    snow::rock(
                        &mut body,
                        foot.with_y(0.06 - bay.base),
                        Vec3::splat(0.22),
                        Quat::from_rotation_y(r(30 + j) * TAU),
                        rubble_of(land),
                        k * 7 + j,
                    );
                }
            }
        }
    }
    let to = Transform::from_translation(bay.centre());
    s.place(&body, to);
    glass.place(&panes, to);
    footing(s, land, bay);
}

fn rubble_of(land: Homeland) -> Surf {
    match land {
        Homeland::Desert => BRICK,
        Homeland::Snow => STONE,
        _ => RUBBLE.shade(0.8),
    }
}

/// From deep in the ground up to the floor, and steps to the door.
fn footing(s: &mut Shell, land: Homeland, bay: &Bay) {
    let (c, h) = (bay.at, bay.half);
    let stone = rubble_of(land);
    let piers = land == Homeland::Woods && bay.base > 1.0;
    let top = if piers { 0.0 } else { bay.base };
    s.block(
        Vec3::new(c.x - h.x - 0.06, -SINK_M, c.y - h.y - 0.06),
        Vec3::new(c.x + h.x + 0.06, top - 0.01, c.y + h.y + 0.06),
        stone,
    );
    if piers {
        for i in 0..4 {
            for j in 0..3 {
                let x = c.x - h.x + 0.4 + (2.0 * h.x - 0.8) * i as f32 / 3.0;
                let z = c.y - h.y + 0.4 + (2.0 * h.y - 0.8) * j as f32 / 2.0;
                let ring = [
                    (0.5, -0.5),
                    (0.3, 1.1),
                    (0.55, 1.2),
                    (0.5, 1.4),
                    (0.0, 1.45),
                ];
                s.lathe(
                    Vec3::new(x, bay.base - 1.45, z),
                    &ring,
                    7,
                    DRESSED.shade(0.7),
                );
            }
        }
        s.block(
            Vec3::new(c.x - h.x - 0.15, bay.base - 0.22, c.y - h.y - 0.15),
            Vec3::new(c.x + h.x + 0.15, bay.base + 0.02, c.y + h.y + 0.15),
            OAK,
        );
    }
    let steps = (bay.base / 0.2).floor() as i32;
    for k in 0..steps {
        let y = bay.base - 0.2 * (k + 1) as f32;
        let z = c.y + h.y + 0.34 * k as f32;
        s.block(
            Vec3::new(c.x - 1.4, -0.4, z),
            Vec3::new(c.x + 1.4, y + 0.18, z + 0.36),
            stone.shade(1.15),
        );
    }
}

fn cover_of(kind: WorkKind, land: Homeland) -> (Cover, Surf) {
    if land == Homeland::Woods {
        return (Cover::Shingle, SHINGLE);
    }
    match kind {
        WorkKind::Storehouse => (Cover::Tile, TILE),
        WorkKind::Hall => (Cover::Tile, HALL_TILE),
        WorkKind::Smithy => (Cover::Shingle, SLATE),
        WorkKind::Mill => (Cover::Shingle, SHINGLE),
        _ => (Cover::Thatch, thatch_surf(kind as usize)),
    }
}

/// A pitched roof over a bay, its ridge along x, and the gables under it.
fn gabled(s: &mut Shell, kind: WorkKind, land: Homeland, bay: &Bay, worn: bool) {
    let (half, high, rise) = (bay.half, bay.high, bay.rise());
    let mut top = Shell::default();
    let sides = bay.walls();
    let gable_surf = if land == Homeland::Desert {
        MUD
    } else {
        BOARDS.shade(0.8)
    };
    for side in [1, 3] {
        let w = &sides[side];
        let slope = |u: f32| high + rise * (1.0 - (u / half.y - 1.0).abs());
        works::boarding(&mut top, w, high, slope, gable_surf);
        let p = |u, v| w.at(u, v, 0.03);
        top.face(
            [p(0.0, high), p(w.length, high), p(half.y, high + rise)],
            ATTIC,
        );
        w.timber(&mut top, [0.0, high], [w.length, high], 0.2, OAK);
    }
    if land == Homeland::Snow {
        let mut turf = Shell::default();
        let seed = 11.0 + kind as u8 as f32;
        snow::turf_roof(&mut turf, half.y * 2.0, half.x * 2.0, high, worn, seed);
        top.place(
            &turf,
            Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2)),
        );
    } else {
        let (cover, surf) = cover_of(kind, land);
        Roof {
            half_x: half.x,
            half_z: half.y,
            wall: high,
            rise,
            cover,
            surf: if worn { surf.shade(0.7) } else { surf },
            sag: if worn { 0.45 } else { 0.1 },
            ruin: worn,
            seed: 17.0 + kind as u8 as f32 * 3.0,
        }
        .build(&mut top);
    }
    s.place(&top, Transform::from_translation(bay.centre()));
}

/// The roof of a bay, whatever its kind of top.
fn roof(s: &mut Shell, kind: WorkKind, land: Homeland, bay: &Bay, worn: bool) {
    let (c, half) = (bay.centre(), bay.half);
    let eave = c.y + bay.high;
    match bay.top {
        Top::Gable(_) => gabled(s, kind, land, bay, worn),
        Top::Flat | Top::Dome => {
            let room = Room {
                w: half.x * 2.0,
                d: half.y * 2.0,
                high: bay.high,
                surf: MUD,
                seed: kind as u8 as f32 * 7.0,
                ruin: worn,
            };
            let mut top = Shell::default();
            room.roof(&mut top, bay.high - 0.5);
            s.place(&top, Transform::from_translation(c));
            if bay.top == Top::Dome {
                dome(
                    s,
                    Vec3::new(c.x, eave - 0.55, c.z),
                    half.min_element() * 0.82,
                    worn,
                );
            }
        }
        Top::Vaults => {
            let n = 3;
            let each = half.x * 2.0 / n as f32;
            let r = each * 0.5;
            for k in 0..n {
                let mid = c.x - half.x + each * (k as f32 + 0.5);
                let at = |i: usize, z: f32| {
                    let a = PI * i as f32 / 10.0;
                    Vec3::new(mid + r * a.cos(), eave - 0.45 + r * 1.15 * a.sin(), z)
                };
                let along = 8;
                s.sheet(
                    (10, along),
                    MUD.shade(1.08),
                    |i, j| {
                        let z = c.z - half.y + 2.0 * half.y * j as f32 / along as f32;
                        let shade = 0.9 + 0.2 * hash(i as i32 + k * 13, j as i32);
                        (at(i, z), Vec3::splat(shade))
                    },
                    |i, j| worn && k == 1 && (3..7).contains(&i) && (2..6).contains(&j),
                );
                for (z, front) in [(c.z + half.y, true), (c.z - half.y, false)] {
                    let mid_low = Vec3::new(mid, eave - 0.5, z);
                    for i in 0..10 {
                        let (a, b) = (at(i, z), at(i + 1, z));
                        let face = if front {
                            [mid_low, a, b]
                        } else {
                            [mid_low, b, a]
                        };
                        s.face(face, MUD.shade(0.95));
                        s.beam(a, b, 0.16, 0.2, Vec3::Z, BRICK.shade(1.1));
                    }
                }
            }
        }
    }
}

/// A dome of mud with a finial.
fn dome(s: &mut Shell, foot: Vec3, r: f32, worn: bool) {
    let (around, up) = (20, 7);
    s.lathe(
        foot,
        &[(r * 1.08, 0.0), (r * 1.06, 0.6)],
        around as u32,
        MUD,
    );
    let at = foot + Vec3::Y * 0.6;
    s.sheet(
        (around, up),
        MUD.shade(1.12),
        |i, j| {
            let a = TAU * i as f32 / around as f32;
            let b = FRAC_PI_2 * j as f32 / up as f32;
            let p = Vec3::new(a.cos() * b.cos(), b.sin() * 0.9, -a.sin() * b.cos()) * r;
            (at + p, Vec3::splat(0.92 + 0.16 * hash(i as i32, j as i32)))
        },
        |i, j| worn && (3..8).contains(&i) && (1..5).contains(&j),
    );
    if worn {
        s.lathe(at, &[(r * 0.9, 0.0), (0.0, r * 0.55)], 12, ATTIC);
    } else {
        let ring = [
            (0.3, 0.0),
            (0.1, 0.3),
            (0.24, 0.55),
            (0.06, 0.75),
            (0.0, 1.0),
        ];
        s.lathe(at + Vec3::Y * r * 0.88, &ring, 7, BRONZE);
    }
}

/// The bare frame of the roof of a bay.
fn rafters(s: &mut Shell, bay: &Bay, from_x: f32) {
    let (c, half, rise) = (bay.centre(), bay.half, bay.rise());
    let eave = c.y + bay.high;
    let n = (half.x * 2.0 / 0.9) as i32;
    for k in 0..=n {
        let x = -half.x + 2.0 * half.x * k as f32 / n as f32;
        if x < from_x {
            continue;
        }
        let x = c.x + x;
        match bay.top {
            Top::Gable(_) => {
                for side in [-1.0, 1.0] {
                    let low = Vec3::new(x, eave - 0.05, c.z + side * (half.y + 0.3));
                    let high = Vec3::new(x, eave + rise, c.z);
                    s.beam(low, high, 0.11, 0.13, Vec3::X, PALM_WOOD);
                }
                let tie = |z| Vec3::new(x, eave + rise * 0.5, c.z + z);
                s.beam(
                    tie(-half.y * 0.5),
                    tie(half.y * 0.5),
                    0.09,
                    0.1,
                    Vec3::X,
                    OAK,
                );
            }
            Top::Vaults => {
                let at = |i: i32| {
                    let a = PI * i as f32 / 8.0;
                    Vec3::new(x, eave - 0.45 + 1.8 * a.sin(), c.z + half.y * a.cos())
                };
                for i in 0..8 {
                    s.beam(at(i), at(i + 1), 0.09, 0.09, Vec3::X, PALM_WOOD);
                }
            }
            Top::Flat | Top::Dome => {
                let end = |z| Vec3::new(x, eave - 0.45, c.z + z);
                props::log(s, end(-half.y - 0.3), end(half.y + 0.3), 0.09);
            }
        }
    }
    if let Top::Gable(_) = bay.top {
        let end = |x: f32| Vec3::new(c.x + x, eave + rise, c.z);
        s.beam(
            end(from_x.max(-half.x)),
            end(half.x),
            0.14,
            0.16,
            Vec3::Z,
            OAK,
        );
    }
}

/// Uncovered thick walls up to the height `up` gives along each, with the
/// openings left out: foundations, walls in building and what a ruin leaves.
fn courses(
    s: &mut Shell,
    land: Homeland,
    bay: &Bay,
    holes: &[Vec<Hole>; 4],
    up: impl Fn(usize, f32) -> f32,
) {
    let (course, long) = match land {
        Homeland::Desert => (0.22, 0.46),
        Homeland::Woods => (0.27, 1.5),
        _ => (0.3, 0.6),
    };
    let c = bay.centre();
    for (i, side) in bay.walls().iter().enumerate() {
        let side = Wall {
            foot: side.foot + c,
            ..*side
        };
        let n = (side.length / long).ceil().max(1.0) as usize;
        let each = side.length / n as f32;
        let mut k = 0;
        loop {
            let v = course * k as f32;
            if v > bay.high + 0.01 {
                break;
            }
            // Courses break joint.
            let shift = if k % 2 == 0 { 0.0 } else { each * 0.5 };
            for j in 0..=n {
                let u0 = (each * j as f32 - shift).max(0.0);
                let u1 = (each * (j + 1) as f32 - shift).min(side.length);
                let u = (u0 + u1) * 0.5;
                let inside = |h: &Hole| u > h.u0 && u < h.u1 && v >= h.v0 - 0.1 && v < h.v1;
                if u1 - u0 < 0.1 || v > up(i, u) || holes[i].iter().any(inside) {
                    continue;
                }
                let own = 0.8 + 0.4 * hash(j as i32 + k * 37, i as i32);
                let mid = v + course * 0.5;
                if land == Homeland::Woods {
                    let a = side.at(u0, mid, 0.05);
                    let b = side.at(u1, mid, 0.05);
                    props::log(s, a, b, course * 0.52);
                } else {
                    let surf = match land {
                        Homeland::Desert => BRICK,
                        Homeland::Snow if k % 3 == 2 => TURF,
                        Homeland::Snow => STONE,
                        _ => RUBBLE,
                    };
                    let size = Vec3::new(u1 - u0 - 0.025, course - 0.015, 0.42);
                    side.slab(s, [u, mid], size, 0.02, surf.shade(own));
                }
            }
            k += 1;
        }
    }
    footing(s, land, bay);
}

/// Stakes and cord round the ground to be built on, and its turned earth.
fn stakes(s: &mut Shell, bay: &Bay) {
    let (c, h) = (bay.at, bay.half + Vec2::splat(0.2));
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, z)| Vec3::new(c.x + x * h.x, 0.0, c.y + z * h.y));
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let n = (a.distance(b) / 2.6).ceil() as i32;
        for k in 0..n {
            let p = a.lerp(b, k as f32 / n as f32);
            let lean = Vec3::new(hash(k, i as i32) - 0.5, 0.0, hash(i as i32, k) - 0.5) * 0.12;
            s.beam(
                p - Vec3::Y * 0.4,
                p + Vec3::Y * 0.9 + lean,
                0.11,
                0.11,
                Vec3::Z,
                SILVERED,
            );
        }
        let y = Vec3::Y * 0.7;
        s.beam(a + y, b + y, 0.035, 0.035, Vec3::Y, CORD);
        // The trench that has been started.
        let flat = Vec3::Y * 0.04;
        s.beam(
            a + flat,
            b + flat,
            0.5,
            0.06,
            Vec3::Y,
            Surf::new(Scan::Chips, 1.0, [0.8, 0.7, 0.6]),
        );
    }
}

/// Heaps of what it is built of, round the site. `share` is how much is left.
fn heaps(s: &mut Shell, land: Homeland, bay: &Bay, share: f32) {
    let (c, h) = (bay.at, bay.half);
    let limit = PLOT_HALF_M - 1.6;
    let spot = |x: f32, z: f32| Vec3::new(x.clamp(-limit, limit), 0.0, z.clamp(-limit, limit));
    // Stone or mud bricks.
    let foot = spot(c.x - h.x - 1.6, c.y + h.y + 1.4);
    if land == Homeland::Desert {
        let rows = (5.0 * share).ceil() as i32;
        for k in 0..rows {
            for j in 0..6 - k {
                for i in 0..3 {
                    let at = foot
                        + Vec3::new(
                            0.44 * j as f32 + 0.22 * k as f32 - 1.3,
                            0.08 + 0.15 * k as f32,
                            0.3 * i as f32 - 0.3,
                        );
                    let own = 0.85 + 0.3 * hash(j + 7 * k, i);
                    s.cuboid(
                        at,
                        Vec3::new(0.4, 0.14, 0.24),
                        Quat::IDENTITY,
                        BRICK.shade(own),
                    );
                }
            }
        }
    } else {
        for k in 0..(34.0 * share) as i32 {
            let r = |m| hash(k, m + 40);
            let out = 1.5 * r(1).sqrt();
            let a = r(2) * TAU;
            let at = foot
                + Vec3::new(
                    a.cos() * out,
                    0.1 + (1.5 - out) * 0.45 * r(3),
                    a.sin() * out,
                );
            let turn = Quat::from_euler(EulerRot::YXZ, r(4) * TAU, r(5) - 0.5, r(6) - 0.5);
            snow::rock(
                s,
                at,
                Vec3::new(0.45, 0.3, 0.35),
                turn,
                rubble_of(land).shade(0.8 + 0.5 * r(7)),
                k,
            );
        }
    }
    // Timber.
    let foot = spot(c.x + h.x + 1.7, c.y + 0.5);
    let rows = (4.0 * share).ceil() as i32;
    for k in 0..rows {
        for j in 0..5 - k {
            let x = foot.x - 0.7 + 0.34 * j as f32 + 0.17 * k as f32;
            let y = 0.14 + 0.28 * k as f32;
            let slip = hash(j, k) * 0.5;
            props::log(
                s,
                Vec3::new(x, y, foot.z - 2.2 + slip),
                Vec3::new(x, y, foot.z + 2.0 + slip),
                0.16,
            );
        }
    }
    // Stuff for the roof.
    let foot = spot(c.x + h.x * 0.4, c.y + h.y + 2.4);
    let (surf, size) = match land {
        Homeland::Desert => (FROND, Vec3::new(2.4, 0.12, 0.35)),
        Homeland::Woods => (SHINGLE, Vec3::new(0.7, 0.14, 0.45)),
        Homeland::Snow => (TURF, Vec3::new(0.8, 0.16, 0.5)),
        Homeland::Valley => (thatch_surf(1), Vec3::new(1.3, 0.28, 0.32)),
    };
    for k in 0..(18.0 * share).ceil() as i32 {
        let (col, row) = (k % 3, k / 3);
        let at = foot
            + Vec3::new(
                (col - 1) as f32 * (size.x + 0.06),
                size.y * (row as f32 + 0.5),
                (hash(k, 3) - 0.5) * 0.15,
            );
        s.cuboid(
            at,
            size,
            Quat::from_rotation_y((hash(k, 4) - 0.5) * 0.3),
            surf.shade(0.85 + 0.3 * hash(k, 5)),
        );
    }
}

/// Poles, walkways and a ladder about a bay in building.
fn scaffold(s: &mut Shell, bay: &Bay) {
    let (c, h) = (bay.at, bay.half + Vec2::splat(0.7));
    let top = bay.base + bay.high + 0.7;
    let deck = bay.base + (bay.high - 1.0).max(0.6);
    let corners = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]
        .map(|(x, z)| Vec3::new(c.x + x * h.x, 0.0, c.y + z * h.y));
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let n = (a.distance(b) / 2.4).ceil() as i32;
        for k in 0..n {
            let p = a.lerp(b, k as f32 / n as f32);
            let lean = Vec3::new(hash(k, i as i32 + 4) - 0.5, 0.0, 0.0) * 0.18;
            props::log(s, p - Vec3::Y * 0.4, p + Vec3::Y * top + lean, 0.07);
        }
        let inward = (Vec3::new(c.x, 0.0, c.y) - (a + b) * 0.5).normalize_or_zero();
        for (y, wide) in [(deck, 0.55), (top - 0.15, 0.1)] {
            let lift = Vec3::Y * y + inward * wide * 0.4;
            s.beam(
                a + lift,
                b + lift,
                wide,
                0.07,
                Vec3::Y,
                PALM_WOOD.shade(0.8),
            );
        }
    }
    let foot = Vec3::new(c.x - h.x * 0.5, -0.1, c.y + h.y + 1.3);
    let head = Vec3::new(c.x - h.x * 0.5, deck + 0.4, c.y + h.y + 0.1);
    for side in [-0.28, 0.28] {
        let off = Vec3::X * side;
        props::log(s, foot + off, head + off, 0.045);
    }
    for k in 1..(deck * 3.0) as i32 {
        let t = k as f32 / (deck * 3.0).floor();
        let p = foot.lerp(head, t);
        props::log(s, p - Vec3::X * 0.3, p + Vec3::X * 0.3, 0.025);
    }
}

/// A prop of the yard set down.
fn put(s: &mut Shell, prop: Prop, x: f32, z: f32, yaw: f32) {
    let at = Transform::from_xyz(x, 0.0, z).with_rotation(Quat::from_rotation_y(yaw));
    s.place(&prop.shell(), at);
}

/// A lean-to before a wall at `z`, `deep` metres out, on posts.
fn porch(
    s: &mut Shell,
    land: Homeland,
    [x0, x1]: [f32; 2],
    z: f32,
    deep: f32,
    [high, low]: [f32; 2],
) {
    let n = ((x1 - x0) / 2.4).ceil() as i32;
    for k in 0..=n {
        let x = x0 + 0.15 + (x1 - x0 - 0.3) * k as f32 / n as f32;
        let foot = Vec3::new(x, -0.4, z + deep);
        props::log(s, foot, Vec3::new(x, low, z + deep), 0.11);
        props::log(
            s,
            Vec3::new(x, high, z),
            Vec3::new(x, low + 0.02, z + deep + 0.3),
            0.07,
        );
    }
    props::log(
        s,
        Vec3::new(x0, low, z + deep),
        Vec3::new(x1, low, z + deep),
        0.1,
    );
    let surf = match land {
        Homeland::Desert => FROND,
        Homeland::Snow => TURF,
        Homeland::Woods => SHINGLE,
        Homeland::Valley => thatch_surf(2),
    };
    let strips = ((x1 - x0) / 0.45).round() as i32;
    for k in 0..strips {
        let each = (x1 - x0 + 0.3) / strips as f32;
        let x = x0 - 0.15 + each * (k as f32 + 0.5);
        let lift = 0.1 + 0.03 * (k % 2) as f32;
        s.beam(
            Vec3::new(x, high + lift, z - 0.05),
            Vec3::new(x, low + lift, z + deep + 0.45),
            each + 0.02,
            0.09,
            Vec3::Y,
            surf.shade(0.8 + 0.3 * hash(k, 6)),
        );
    }
}

/// A heap of hay: a lumpy mound with straws standing out of it.
fn hay(s: &mut Shell, at: Vec3, r: f32, high: f32) {
    let (around, up) = (14, 6);
    s.sheet(
        (around, up),
        HAY,
        |i, j| {
            let a = TAU * i as f32 / around as f32;
            let h = j as f32 / up as f32;
            // Wrapped, so that the seam closes.
            let lump = hash(i as i32 % around as i32, j as i32 + (at.x * 7.0) as i32);
            let wide = r * (1.0 - h * h).sqrt() * (0.82 + 0.34 * lump);
            let p = Vec3::new(a.cos() * wide, high * h, -a.sin() * wide);
            (at + p, Vec3::splat(0.62 + 0.3 * h + 0.3 * lump))
        },
        |_, _| false,
    );
    for k in 0..16 {
        let a = TAU * k as f32 / 16.0 + hash(k, 31);
        let h = 0.15 + 0.7 * hash(k, 32);
        let out = r * (1.0 - h * h).sqrt() * 0.9;
        let foot = at + Vec3::new(a.cos() * out, high * h, a.sin() * out);
        props::tuft(s, foot, 0.4, 0.3, 5, 0.025, HAY, k);
    }
}

fn sacks(s: &mut Shell, at: Vec3, n: i32) {
    for k in 0..n {
        let p = at + Vec3::new(0.55 * (k % 3) as f32, 0.0, 0.3 * (k / 3) as f32);
        let ring = [
            (0.22, 0.0),
            (0.3, 0.25),
            (0.2, 0.55),
            (0.07, 0.66),
            (0.11, 0.74),
        ];
        s.lathe(p, &ring, 8, SACK.shade(0.8 + 0.35 * hash(k, 77)));
    }
}

/// A bell hung in a little open turret, its foot at `at`.
fn belfry(s: &mut Shell, land: Homeland, at: Vec3) {
    let (post, surf) = match land {
        Homeland::Desert => (MUD, MUD.shade(1.1)),
        Homeland::Woods => (OAK, SHINGLE),
        _ => (OAK, TILE),
    };
    s.block(
        at + Vec3::new(-0.95, -0.9, -0.95),
        at + Vec3::new(0.95, 0.15, 0.95),
        post,
    );
    for x in [-0.72, 0.72] {
        for z in [-0.72, 0.72] {
            s.block(
                at + Vec3::new(x - 0.11, 0.15, z - 0.11),
                at + Vec3::new(x + 0.11, 1.9, z + 0.11),
                post,
            );
        }
    }
    s.beam(
        at + Vec3::new(-0.75, 1.7, 0.0),
        at + Vec3::new(0.75, 1.7, 0.0),
        0.14,
        0.14,
        Vec3::Z,
        OAK,
    );
    let bell = [
        (0.42, 0.0),
        (0.34, 0.1),
        (0.24, 0.45),
        (0.12, 0.6),
        (0.0, 0.64),
    ];
    s.lathe(at + Vec3::Y * 1.02, &bell, 12, BRONZE);
    let cap: &[(f32, f32)] = if land == Homeland::Desert {
        &[(1.0, 0.0), (0.85, 0.5), (0.45, 0.88), (0.0, 1.0)]
    } else {
        &[(1.3, 0.0), (0.4, 0.9), (0.0, 1.8)]
    };
    let sides = if land == Homeland::Desert { 12 } else { 4 };
    s.block(
        at + Vec3::new(-0.95, 1.85, -0.95),
        at + Vec3::new(0.95, 2.0, 0.95),
        post,
    );
    s.lathe(at + Vec3::Y * 2.0, cap, sides, surf);
    let ball = [(0.05, 0.0), (0.16, 0.14), (0.05, 0.3), (0.0, 0.55)];
    s.lathe(
        at + Vec3::Y * (2.0 + cap[cap.len() - 1].1 - 0.1),
        &ball,
        8,
        BRONZE,
    );
}

/// Crossed gable beams that curl into heads, at both ends of a ridge.
fn carved_gables(s: &mut Shell, bay: &Bay) {
    let (c, half, rise) = (bay.centre(), bay.half, bay.rise());
    let eave = c.y + bay.high;
    let slope = Vec2::new(half.y, rise).normalize();
    for end in [-1.0, 1.0] {
        let x = c.x + end * (half.x + 0.46);
        for side in [-1.0, 1.0] {
            let low = Vec3::new(x, eave - 0.1, c.z + side * (half.y + 0.55));
            let apex = Vec3::new(x, eave + rise + 0.45, c.z);
            let tip = apex + Vec3::new(0.0, slope.y, -side * slope.x) * 2.0;
            s.beam(low, tip, 0.2, 0.34, Vec3::X, CARVED);
            let mut at = tip;
            let mut way = (tip - apex).normalize();
            for k in 0..4 {
                way = Quat::from_rotation_x(-side * 0.62) * way;
                let next = at + way * (0.55 - 0.09 * k as f32);
                s.beam(at, next, 0.18, 0.28 - 0.05 * k as f32, Vec3::X, CARVED);
                at = next;
            }
        }
        // A carved board hanging from the point of the gable.
        s.block(
            Vec3::new(x - 0.06, eave + rise - 1.3, c.z - 0.22),
            Vec3::new(x + 0.06, eave + rise, c.z + 0.22),
            CARVED.shade(1.3),
        );
    }
}

/// What shows what a finished work is for.
fn gear(
    s: &mut Shell,
    embers: &mut Shell,
    kind: WorkKind,
    land: Homeland,
    bay: &Bay,
) -> Option<Vec3> {
    let (c, h) = (bay.centre(), bay.half);
    let front = c.z + h.y;
    let eave = c.y + bay.high;
    let ridge = eave + bay.rise();
    match kind {
        WorkKind::Storehouse => {
            // The hoist over the door, a sack on its rope.
            let y = eave + if land == Homeland::Desert { 0.5 } else { 0.1 };
            let tip = Vec3::new(c.x, y, front + 1.5);
            s.beam(
                Vec3::new(c.x, y, front - 0.4),
                tip,
                0.22,
                0.24,
                Vec3::Y,
                OAK,
            );
            s.beam(
                Vec3::new(c.x, y - 1.0, front),
                tip - Vec3::Z * 0.4,
                0.13,
                0.13,
                Vec3::X,
                OAK,
            );
            let hook = Vec3::new(c.x, c.y + bay.high * 0.45, front + 1.4);
            s.beam(
                tip - Vec3::Z * 0.1,
                hook,
                0.035,
                0.035,
                Vec3::X,
                CORD.shade(0.5),
            );
            sacks(s, hook - Vec3::Y * 0.72, 1);
            // A landing before the loading door.
            s.block(
                Vec3::new(c.x - 1.8, c.y - 0.16, front),
                Vec3::new(c.x + 1.8, c.y + 0.02, front + 1.0),
                OAK.shade(1.3),
            );
            for x in [-1.7, 1.7] {
                props::log(
                    s,
                    Vec3::new(c.x + x, -0.3, front + 0.85),
                    Vec3::new(c.x + x, c.y - 0.1, front + 0.85),
                    0.12,
                );
            }
            sacks(s, Vec3::new(c.x + 2.2, 0.0, front + 1.0), 5);
            for k in 0..3 {
                props::barrel(
                    s,
                    Vec3::new(c.x - 2.4 - 0.75 * k as f32, -0.05, front + 0.8),
                );
            }
            props::crate_box(s, Vec3::new(c.x - 2.8, -0.05, front + 1.7), 0.7);
            if matches!(bay.top, Top::Vaults) || land == Homeland::Valley {
                // Buttresses against the weight of the grain.
                for x in [-h.x, -h.x * 0.4, h.x * 0.4, h.x] {
                    let z = c.z - h.y - 0.35;
                    s.block(
                        Vec3::new(c.x + x - 0.32, -SINK_M, z - 0.35),
                        Vec3::new(c.x + x + 0.32, eave - 1.3, z + 0.4),
                        rubble_of(land),
                    );
                }
            }
        }
        WorkKind::Mill => {
            // Spare stones against the wall, sacks of meal and the cart.
            for (k, x) in [1.6, 2.4f32].into_iter().enumerate() {
                let at = Vec3::new(
                    c.x + x,
                    0.62 - 0.1 * k as f32,
                    front + 0.3 + 0.22 * k as f32,
                );
                let mut stone = Shell::default();
                let ring = [
                    (0.0, -0.13),
                    (0.68 - 0.1 * k as f32, -0.12),
                    (0.66 - 0.1 * k as f32, 0.12),
                    (0.12, 0.14),
                    (0.1, 0.0),
                ];
                stone.lathe(Vec3::ZERO, &ring, 14, MILLSTONE);
                s.place(
                    &stone,
                    Transform::from_translation(at)
                        .with_rotation(Quat::from_rotation_x(FRAC_PI_2 - 0.2)),
                );
            }
            sacks(s, Vec3::new(c.x - 3.3, 0.0, front + 1.0), 6);
            let mut cart = Shell::default();
            props::cart(&mut cart);
            s.place(
                &cart,
                Transform::from_xyz(c.x + 5.6, 0.0, front + 0.6)
                    .with_rotation(Quat::from_rotation_y(2.2)),
            );
        }
        WorkKind::Smithy => return Some(smithy(s, embers, land, bay)),
        WorkKind::Healer => {
            let low = eave - 0.35;
            porch(
                s,
                land,
                [c.x - h.x, c.x + h.x],
                front,
                2.1,
                [eave - 0.02, low],
            );
            // Bunches of herbs hung up to dry.
            for k in 0..11 {
                let x = c.x - h.x + 0.45 + (2.0 * h.x - 0.9) * k as f32 / 10.0;
                if (x - c.x).abs() < 0.8 {
                    continue;
                }
                let at = Vec3::new(x, low - 0.12, front + 2.1);
                s.beam(at, at - Vec3::Y * 0.2, 0.02, 0.02, Vec3::Z, CORD);
                let ring = [(0.02, -0.5), (0.13, -0.32), (0.05, -0.15), (0.0, -0.12)];
                s.lathe(at, &ring, 6, HERB.shade(0.7 + 0.5 * hash(k, 8)));
            }
            put(s, Prop::Bench, c.x - 2.2, front + 0.6, 0.0);
            // The garden: beds of herbs in flower behind a fence.
            let garden = front + 4.2;
            for (k, x) in [-4.4, -1.4, 2.0, 5.0f32].into_iter().enumerate() {
                for row in 0..2 {
                    let at = Vec3::new(c.x + x - 0.6, 0.0, garden + 2.0 * row as f32);
                    put(s, Prop::VegBed, at.x, at.z, 0.02 * k as f32);
                    for j in 0..9 {
                        let r = |m| hash(k as i32 * 41 + row * 13 + j, m);
                        let p = at + Vec3::new(2.4 * r(1) - 1.2, 0.06, 1.6 * r(2) - 0.8);
                        let surf = if j % 3 == 0 { BLOOM } else { HERB };
                        props::tuft(s, p, 0.3 + 0.35 * r(3), 0.1, 7, 0.03, surf, j + row * 9);
                    }
                }
            }
            let (z0, z1) = (front + 2.9, (front + 7.6).min(PLOT_HALF_M - 0.3));
            let wide = c.x + 6.6;
            for k in 0..7 {
                let x = c.x - 6.3 + 1.8 * k as f32;
                if (x - c.x).abs() > 1.0 {
                    put(s, Prop::Fence, x, z0, 0.0);
                }
                put(s, Prop::Fence, x, z1, 0.0);
            }
            for x in [c.x - 7.2, wide - 0.1] {
                for k in 0..((z1 - z0) / 1.8) as i32 {
                    put(s, Prop::Fence, x, z0 + 0.9 + 1.8 * k as f32, FRAC_PI_2);
                }
            }
            props::barrel(s, Vec3::new(c.x + h.x + 0.5, -0.05, front - 0.4));
        }
        WorkKind::Barn => {
            for (x, z, r) in [(-9.6, 2.6, 1.7), (-9.8, -2.0, 1.4), (9.5, 3.4, 1.9)] {
                hay(s, Vec3::new(x, -0.1, z), r, r * 1.7);
                props::log(s, Vec3::new(x, r, z), Vec3::new(x, r * 2.15, z), 0.08);
            }
            hay(s, Vec3::new(c.x + 0.8, 0.0, front - 0.45), 1.0, 1.5);
            if land == Homeland::Desert {
                // Fodder dried and stacked on the flat roof.
                for k in 0..7 {
                    let r = |m| hash(k, m + 3);
                    let at = Vec3::new(
                        c.x - h.x + 1.4 + 1.9 * k as f32,
                        eave - 0.55,
                        c.z + (r(1) - 0.5) * h.y,
                    );
                    hay(s, at, 1.0 + 0.3 * r(2), 1.3 + 0.5 * r(3));
                }
                porch(s, land, [c.x - h.x, c.x - 2.4], front, 3.0, [3.2, 2.6]);
                porch(s, land, [c.x + 2.4, c.x + h.x], front, 3.0, [3.2, 2.6]);
            } else {
                // The loft door in each gable, hay spilling from it.
                for end in [-1.0, 1.0] {
                    let x = c.x + end * (h.x + 0.05);
                    let y = eave + 0.5;
                    s.block(
                        Vec3::new(x - 0.05, y, c.z - 0.75),
                        Vec3::new(x + 0.05, y + 1.3, c.z + 0.75),
                        ATTIC,
                    );
                    hay(s, Vec3::new(x, y, c.z), 0.6, 0.8);
                    s.beam(
                        Vec3::new(x - end * 0.3, y + 1.6, c.z),
                        Vec3::new(x + end * 1.0, y + 1.6, c.z),
                        0.18,
                        0.2,
                        Vec3::Y,
                        OAK,
                    );
                }
            }
            for k in 0..5 {
                put(s, Prop::Fence, -4.6 - 1.8 * k as f32 * 0.55, 8.6, 0.0);
                put(s, Prop::Fence, 4.6 + 1.8 * k as f32, 8.6, 0.0);
            }
            put(s, Prop::Trough, 6.0, 6.2, 0.0);
        }
        WorkKind::Hall => {
            if matches!(land, Homeland::Woods | Homeland::Snow) {
                carved_gables(s, bay);
            }
            match land {
                Homeland::Desert => {
                    // A tower for the bell at the front corner.
                    let x = c.x - h.x + 1.1;
                    let z = front - 1.1;
                    s.block(
                        Vec3::new(x - 1.15, -0.4, z - 1.15),
                        Vec3::new(x + 1.15, eave + 2.4, z + 1.15),
                        MUD.shade(1.06),
                    );
                    belfry(s, land, Vec3::new(x, eave + 3.0, z));
                    for k in 0..9 {
                        let x = c.x - h.x + 3.0 + 1.25 * k as f32;
                        let ring = [(0.2, 0.0), (0.12, 0.3), (0.0, 0.5)];
                        s.lathe(Vec3::new(x, eave - 0.05, front - 0.2), &ring, 5, MUD);
                    }
                }
                Homeland::Snow => {
                    // The bell on a gallows of driftwood beside the door.
                    let at = Vec3::new(c.x + 4.6, 0.0, front + 3.0);
                    for x in [-0.9, 0.9] {
                        props::log(
                            s,
                            at + Vec3::new(x, -0.4, 0.0),
                            at + Vec3::new(x * 0.8, 3.3, 0.0),
                            0.14,
                        );
                    }
                    props::log(
                        s,
                        at + Vec3::new(-1.1, 3.1, 0.0),
                        at + Vec3::new(1.1, 3.1, 0.0),
                        0.13,
                    );
                    let bell = [
                        (0.42, 0.0),
                        (0.34, 0.1),
                        (0.24, 0.45),
                        (0.12, 0.6),
                        (0.0, 0.64),
                    ];
                    s.lathe(at + Vec3::Y * 2.3, &bell, 12, BRONZE);
                }
                _ => belfry(s, land, Vec3::new(c.x, ridge + 0.25, c.z)),
            }
            put(s, Prop::Bench, c.x - 3.0, front + 0.7, 0.0);
            put(s, Prop::Bench, c.x + 3.0, front + 0.7, 0.0);
        }
        _ => {}
    }
    None
}

/// An open forge under a lean-to before the closed house, and the tall stack.
fn smithy(s: &mut Shell, embers: &mut Shell, land: Homeland, bay: &Bay) -> Vec3 {
    let (c, h) = (bay.centre(), bay.half);
    let front = c.z + h.y;
    let stone = match land {
        Homeland::Desert => BRICK,
        Homeland::Snow => STONE,
        _ => RUBBLE.shade(0.85),
    };
    porch(
        s,
        land,
        [c.x - h.x - 0.2, c.x + h.x + 0.2],
        front,
        3.4,
        [c.y + bay.high - 0.05, 2.35],
    );
    // The stack stands free at the gable end and tops everything.
    let x = c.x - h.x - 0.65;
    let z = front - 0.4;
    let top = c.y + bay.high + bay.rise() + 2.6;
    s.block(
        Vec3::new(x - 0.85, -SINK_M, z - 0.8),
        Vec3::new(x + 0.85, 2.4, z + 0.8),
        stone,
    );
    s.block(
        Vec3::new(x - 0.58, 2.4, z - 0.55),
        Vec3::new(x + 0.58, top, z + 0.55),
        stone,
    );
    s.block(
        Vec3::new(x - 0.72, top - 0.3, z - 0.69),
        Vec3::new(x + 0.72, top, z + 0.69),
        DRESSED,
    );
    for k in [-0.28, 0.28] {
        s.block(
            Vec3::new(x + k - 0.16, top, z - 0.2),
            Vec3::new(x + k + 0.16, top + 0.4, z + 0.2),
            ATTIC.shade(1.6),
        );
    }
    // The hearth under its hood, the coals glowing.
    let hearth = Vec3::new(x + 1.6, 0.0, front + 0.9);
    s.block(
        hearth + Vec3::new(-0.7, -0.3, -0.6),
        hearth + Vec3::new(0.7, 0.85, 0.6),
        stone,
    );
    s.lathe(
        hearth + Vec3::Y * 1.75,
        &[(0.85, 0.0), (0.25, 0.75), (0.22, 1.2)],
        4,
        IRON,
    );
    for k in 0..26 {
        let r = |m| hash(k, m + 90) - 0.5;
        let at = hearth + Vec3::new(r(1) * 0.9, 0.88, r(2) * 0.75);
        let turn = Quat::from_rotation_y(r(3) * 6.0);
        s.cuboid(at, Vec3::splat(0.14), turn, COAL);
        if k < 14 {
            let glow = Vec3::new(r(4) * 0.6, 0.97, r(5) * 0.5);
            embers.cuboid(hearth + glow, Vec3::splat(0.1), turn, COAL);
        }
    }
    // The anvil on its stump.
    let anvil = hearth + Vec3::new(1.9, 0.0, 0.9);
    props::log(s, anvil - Vec3::Y * 0.2, anvil + Vec3::Y * 0.55, 0.32);
    for (y, wide, deep) in [(0.62, 0.34, 0.2), (0.74, 0.18, 0.14), (0.85, 0.7, 0.2)] {
        s.block(
            anvil + Vec3::new(-wide * 0.5, y - 0.07, -deep * 0.5),
            anvil + Vec3::new(wide * 0.5, y + 0.05, deep * 0.5),
            IRON,
        );
    }
    // Charcoal, the quenching trough, a grindstone and finished rims.
    let coal = Vec3::new(c.x + h.x + 1.8, -0.05, front - 0.8);
    s.lathe(coal, &[(1.25, 0.0), (0.7, 0.6), (0.0, 1.05)], 9, COAL);
    put(s, Prop::Trough, c.x + 1.0, front + 4.2, 0.0);
    let wheel = Vec3::new(c.x + h.x + 0.4, 0.75, front + 2.6);
    for side in [-0.3, 0.3] {
        s.beam(
            wheel + Vec3::new(side, -1.0, 0.5),
            wheel + Vec3::new(side, 0.05, 0.0),
            0.1,
            0.1,
            Vec3::X,
            OAK,
        );
        s.beam(
            wheel + Vec3::new(side, -1.0, -0.5),
            wheel + Vec3::new(side, 0.05, 0.0),
            0.1,
            0.1,
            Vec3::X,
            OAK,
        );
    }
    let mut stone_wheel = Shell::default();
    let ring = [(0.0, -0.09), (0.5, -0.08), (0.5, 0.08), (0.0, 0.09)];
    stone_wheel.lathe(Vec3::ZERO, &ring, 14, MILLSTONE);
    s.place(
        &stone_wheel,
        Transform::from_translation(wheel).with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
    );
    for k in 0..3 {
        let hub = Vec3::new(
            c.x + h.x + 0.12 + 0.09 * k as f32,
            0.62,
            front - 2.4 + 0.3 * k as f32,
        );
        let rim = |i: i32| {
            let a = TAU * i as f32 / 14.0;
            hub + Vec3::new(0.0, a.sin(), a.cos()) * 0.6
        };
        for i in 0..14 {
            s.beam(rim(i), rim(i + 1), 0.07, 0.05, Vec3::X, IRON);
        }
    }
    props::barrel(s, Vec3::new(x + 0.2, -0.05, front + 2.6));
    props::woodstack(s, Vec3::new(c.x, 0.0, c.z - h.y - 0.7), 3.0);
    Vec3::new(x, top + 0.4, z)
}

/// The work as it stands.
pub fn finished(kind: WorkKind, land: Homeland, worn: bool) -> Finished {
    let mut out = Finished {
        body: Shell::default(),
        glass: Shell::default(),
        far: Shell::default(),
        embers: Shell::default(),
        smoke: None,
    };
    for bay in plan(kind, land) {
        walls(&mut out.body, &mut out.glass, kind, land, &bay, worn);
        roof(&mut out.body, kind, land, &bay, worn);
        out.smoke = gear(&mut out.body, &mut out.embers, kind, land, &bay);
        far(&mut out.far, kind, land, &bay);
    }
    out
}

fn far(s: &mut Shell, kind: WorkKind, land: Homeland, bay: &Bay) {
    let c = bay.centre();
    let (surf, roofing) = match land {
        Homeland::Desert => (MUD, MUD),
        Homeland::Woods => (LOG, SHINGLE),
        Homeland::Snow => (STONE, TURF),
        Homeland::Valley => (RUBBLE, cover_of(kind, land).1),
    };
    for w in bay.walls() {
        let p = |u, v: f32| w.at(u, v, 0.0) + c;
        let low = -c.y - 0.3;
        s.face(
            [
                p(0.0, low),
                p(w.length, low),
                p(w.length, bay.high),
                p(0.0, bay.high),
            ],
            surf,
        );
    }
    match bay.top {
        Top::Gable(_) => {
            let mut top = Shell::default();
            let (cover, _) = cover_of(kind, land);
            Roof {
                half_x: bay.half.x,
                half_z: bay.half.y,
                wall: bay.high,
                rise: bay.rise(),
                cover,
                surf: roofing,
                sag: 0.1,
                ruin: false,
                seed: 17.0,
            }
            .build_far(&mut top);
            for w in [bay.walls()[1], bay.walls()[3]] {
                top.face(
                    [
                        w.at(0.0, bay.high, 0.0),
                        w.at(w.length, bay.high, 0.0),
                        w.at(w.length * 0.5, bay.high + bay.rise(), 0.0),
                    ],
                    BOARDS.shade(0.8),
                );
            }
            s.place(&top, Transform::from_translation(c));
        }
        _ => {
            let (x, z) = (bay.half.x, bay.half.y);
            let y = bay.high - 0.3;
            let p = |x, z| c + Vec3::new(x, y, z);
            s.face([p(-x, z), p(x, z), p(x, -z), p(-x, -z)], MUD.shade(1.15));
            let r = bay.half.min_element() * 0.82;
            match bay.top {
                Top::Dome => s.lathe(
                    c + Vec3::Y * y,
                    &[(r, 0.0), (r * 0.7, r * 0.65), (0.0, r * 0.95)],
                    8,
                    MUD.shade(1.1),
                ),
                Top::Vaults => s.block(p(-x, -z), p(x, z) + Vec3::Y * 1.3, MUD.shade(1.05)),
                _ => {}
            }
        }
    }
}

/// The work while it is built: staked out, founded, walled, half roofed.
pub fn rising(kind: WorkKind, land: Homeland, step: u8) -> Shell {
    let mut s = Shell::default();
    for bay in plan(kind, land) {
        let holes = openings(kind, &bay);
        match step {
            0 => {
                stakes(&mut s, &bay);
                heaps(&mut s, land, &bay, 1.0);
            }
            1 => {
                courses(&mut s, land, &bay, &holes, |i, u| {
                    0.45 + 0.4 * hash((u * 0.8) as i32, i as i32)
                });
                heaps(&mut s, land, &bay, 1.0);
            }
            2 => {
                courses(&mut s, land, &bay, &holes, |i, u| {
                    bay.high - 0.45 * hash((u * 0.7) as i32, i as i32 + 3)
                });
                scaffold(&mut s, &bay);
                heaps(&mut s, land, &bay, 0.6);
            }
            _ => {
                let mut glass = Shell::default();
                walls(&mut s, &mut glass, kind, land, &bay, false);
                let mut top = Shell::default();
                roof(&mut top, kind, land, &bay, false);
                // Covered from one end as far as the middle.
                let middle = bay.at.x + 0.3;
                top.keep(|p| p.x < middle);
                s.place(&top, Transform::default());
                rafters(&mut s, &bay, 0.0);
                scaffold(&mut s, &bay);
                heaps(&mut s, land, &bay, 0.3);
            }
        }
    }
    s
}

/// Low broken walls, fallen timbers and weeds.
pub fn ruin(kind: WorkKind, land: Homeland) -> Shell {
    let mut s = Shell::default();
    for bay in plan(kind, land) {
        let holes = openings(kind, &bay);
        let seed = kind as i32;
        courses(&mut s, land, &bay, &holes, |i, u| {
            let jag = hash((u * 1.6) as i32, i as i32 + seed);
            let broad = hash((u * 0.45) as i32, i as i32 * 5 + seed);
            (0.15 + 1.9 * broad * broad + 0.35 * jag).min(bay.high * 0.6)
        });
        let (c, h) = (bay.centre(), bay.half);
        for k in 0..7 {
            let r = |m| hash(k + seed * 17, m + 60) - 0.5;
            let a = c + Vec3::new(r(1) * h.x * 1.6, 0.15, r(2) * h.y * 1.6);
            let b = a + Vec3::new(r(3) * 4.0, (r(4) + 0.5) * 1.4, r(5) * 3.0);
            s.beam(a, b, 0.16, 0.18, Vec3::Y, ATTIC.shade(2.5 + r(6)));
        }
        for k in 0..30 {
            let r = |m| hash(k + seed * 29, m + 70);
            let round = TAU * r(1);
            let at = Vec3::new(
                bay.at.x + round.cos() * (h.x + 0.3) * (0.6 + 0.7 * r(2)),
                0.05,
                bay.at.y + round.sin() * (h.y + 0.3) * (0.6 + 0.7 * r(3)),
            );
            snow::rock(
                &mut s,
                at + Vec3::Y * bay.base * f32::from(u8::from(r(2) < 0.5)),
                Vec3::new(0.4, 0.28, 0.32),
                Quat::from_euler(EulerRot::YXZ, r(4) * TAU, r(5) - 0.5, r(6) - 0.5),
                rubble_of(land),
                k,
            );
        }
        for k in 0..16 {
            let r = |m| hash(k + seed * 7, m + 80) - 0.5;
            let at = Vec3::new(
                bay.at.x + r(1) * (h.x * 2.0 + 2.0),
                0.0,
                bay.at.y + r(2) * (h.y * 2.0 + 2.0),
            );
            let y = if at.x.abs() < h.x && (at.z - bay.at.y).abs() < h.y {
                bay.base
            } else {
                0.0
            };
            put(&mut s, Prop::Weeds, at.x, at.z, r(3) * 6.0);
            if y > 0.3 {
                props::tuft(&mut s, at.with_y(y), 0.5, 0.3, 9, 0.04, HERB, k);
            }
        }
    }
    s
}
