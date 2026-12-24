//! What the village holds in common: workshops, the granary barn, the slatted
//! grain crib, the well, the footbridge and the lamps.

use bevy::prelude::*;
use kepler_sim::valley::Valley;

use super::cottage::{ATTIC, DRESSED, OAK, RUBBLE, SILVERED, SINK_M, thatch_surf};
use super::mesh::{Shell, Surf, hash, noise};
use super::plan::{self, Cover};
use super::props;
use super::roof::Roof;
use super::wall::{self, Age, Hole, Wall};
use crate::scans::Scan;
use crate::space;

/// The height of grain in a full crib.
pub const STORE_HEIGHT: f32 = 6.0;
/// The crib's floor above the ground, on its staddle stones.
pub const STORE_BASE: f32 = 0.85;
/// Half the crib's floor.
pub const CRIB_HALF: Vec2 = Vec2::new(2.8, 2.0);
pub const BARN_HALF: Vec2 = Vec2::new(5.8, 3.9);
pub const LAMP_HEIGHT: f32 = 3.3;
pub const WORKSHOP_CHIMNEY: Vec3 = Vec3::new(-3.0, 6.0, -1.7);

/// Width, depth and wall height of a workshop.
pub(super) const SHOP: (f32, f32, f32) = (8.4, 5.4, 2.5);

const SHINGLE: Surf = Surf::new(Scan::Shingles, 2.1, [0.55, 0.49, 0.45]);
const BOARDS: Surf = Surf::new(Scan::Planks, 2.0, [1.9, 1.7, 1.45]);
const PALE: Surf = Surf::new(Scan::Planks, 1.5, [4.2, 3.8, 3.0]);
const IRON: Surf = Surf::new(Scan::Planks, 1.0, [0.3, 0.3, 0.33]);
const EMBER: Surf = Surf::new(Scan::Chips, 0.8, [0.3, 0.2, 0.2]);
const GRAIN: Surf = Surf::new(Scan::Chips, 0.8, [6.2, 7.0, 6.5]);
const WATER: Surf = Surf::new(Scan::Clay, 2.0, [0.08, 0.14, 0.18]);

/// Upright boards with their gaps along a wall, from `v0` to `v1(u)`.
pub(super) fn boarding(s: &mut Shell, w: &Wall, v0: f32, v1: impl Fn(f32) -> f32, surf: Surf) {
    let n = (w.length / 0.26).round() as i32;
    let each = w.length / n as f32;
    for k in 0..n {
        let u = each * (k as f32 + 0.5);
        let top = v1(u) - 0.05 * hash(k, w.length as i32);
        let shade = 0.75 + 0.5 * hash(k, 17 + (w.out.x * 3.0 + w.out.z) as i32);
        let size = Vec3::new(each - 0.018, top - v0, 0.04);
        let proud = 0.02 + 0.015 * hash(k, 23);
        w.slab(s, [u, (v0 + top) * 0.5], size, proud, surf.shade(shade));
    }
}

fn age(seed: f32) -> Age {
    Age { bumps: 0.03, seed }
}

/// An open-fronted shed: a forge for `kind` 0, a woodwright's benches for 1.
pub fn workshop(kind: usize) -> Shell {
    let mut s = Shell::default();
    let (w, d, high) = SHOP;
    let walls = Wall::around(w, d);
    for wall_at in [1, 2, 3] {
        let side = &walls[wall_at];
        if kind == 0 {
            wall::surface(
                &mut s,
                side,
                [-0.2, high],
                &[],
                RUBBLE,
                0.0,
                age(wall_at as f32),
            );
        } else {
            wall::surface(
                &mut s,
                side,
                [-0.2, 0.9],
                &[],
                RUBBLE,
                0.04,
                age(wall_at as f32),
            );
            boarding(&mut s, side, 0.9, |_| high, BOARDS);
        }
        // Inside faces, dim.
        let inner = |u, v| side.at(u, v, 0.14);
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
    for k in 0..4 {
        let x = -w * 0.5 + 0.12 + (w - 0.24) * k as f32 / 3.0;
        let lean = 0.05 * (hash(k, kind as i32) - 0.5);
        let z = d * 0.5 - 0.1;
        s.beam(
            Vec3::new(x, -0.3, z),
            Vec3::new(x + lean, high, z),
            0.2,
            0.2,
            Vec3::Z,
            OAK,
        );
        for side in [-1.0, 1.0f32] {
            if (k == 0 && side < 0.0) || (k == 3 && side > 0.0) {
                continue;
            }
            s.beam(
                Vec3::new(x + side * 0.55, high - 0.08, z),
                Vec3::new(x, high - 0.65, z),
                0.1,
                0.1,
                Vec3::Z,
                OAK,
            );
        }
    }
    for z in [d * 0.5 - 0.1, -d * 0.5 + 0.1] {
        s.beam(
            Vec3::new(-w * 0.5, high, z),
            Vec3::new(w * 0.5, high, z),
            0.22,
            0.2,
            Vec3::Z,
            OAK,
        );
    }
    let rise = d * 0.5 * 42f32.to_radians().tan();
    for gable in [1, 3] {
        let side = &walls[gable];
        boarding(
            &mut s,
            side,
            high,
            |u| high + rise * (1.0 - (u / d * 2.0 - 1.0).abs()),
            BOARDS.shade(0.8),
        );
    }
    Roof {
        half_x: w * 0.5,
        half_z: d * 0.5,
        wall: high,
        rise,
        cover: if kind == 0 {
            Cover::Shingle
        } else {
            Cover::Thatch
        },
        surf: if kind == 0 { SHINGLE } else { thatch_surf(1) },
        sag: 0.12,
        ruin: false,
        seed: 3.0 + kind as f32 * 11.0,
    }
    .build(&mut s);

    fittings(&mut s, kind, WORKSHOP_CHIMNEY, RUBBLE, DRESSED);
    s
}

/// What a workshop is for, and what lies about it: the same in every land but
/// for the stone of its hearth and the place of its smoke.
pub(super) fn fittings(s: &mut Shell, kind: usize, chimney: Vec3, stone: Surf, cap: Surf) {
    let (w, _, _) = SHOP;
    // A bench with tools along the back.
    s.block(
        Vec3::new(0.4, 0.82, -2.4),
        Vec3::new(3.4, 0.94, -1.6),
        BOARDS.shade(1.2),
    );
    for x in [0.55, 3.25] {
        for z in [-2.3, -1.7] {
            s.block(
                Vec3::new(x - 0.06, 0.0, z - 0.06),
                Vec3::new(x + 0.06, 0.82, z + 0.06),
                OAK,
            );
        }
    }
    for k in 0..6 {
        let x = 0.7 + 0.42 * k as f32;
        let size = Vec3::new(0.08 + 0.18 * hash(k, 5), 0.06 + 0.1 * hash(k, 6), 0.1);
        let surf = if k % 2 == 0 { IRON } else { PALE.shade(0.6) };
        s.cuboid(
            Vec3::new(x, 0.98, -2.0),
            size,
            Quat::from_rotation_y(hash(k, 7) * 3.0),
            surf,
        );
        s.beam(
            Vec3::new(x, 1.9, -2.55),
            Vec3::new(x + 0.03, 1.35, -2.53),
            0.05,
            0.04,
            Vec3::Z,
            IRON,
        );
    }
    if kind == 0 {
        // Hearth, hood and stack of the forge, and the anvil on its stump.
        s.block(
            Vec3::new(-3.7, -0.2, -2.55),
            Vec3::new(-2.2, 0.8, -1.2),
            stone,
        );
        s.block(
            Vec3::new(-3.4, 0.8, -2.2),
            Vec3::new(-2.5, 0.84, -1.5),
            EMBER,
        );
        s.block(
            Vec3::new(-3.6, 1.8, -2.55),
            Vec3::new(-2.4, 2.5, -1.4),
            stone.shade(0.6),
        );
        s.block(
            Vec3::new(chimney.x - 0.4, 2.4, chimney.z - 0.4),
            Vec3::new(chimney.x + 0.4, chimney.y - 0.1, chimney.z + 0.4),
            stone,
        );
        s.block(
            Vec3::new(chimney.x - 0.5, chimney.y - 0.1, chimney.z - 0.5),
            Vec3::new(chimney.x + 0.5, chimney.y, chimney.z + 0.5),
            cap,
        );
        props::log(
            s,
            Vec3::new(-1.4, -0.1, -0.4),
            Vec3::new(-1.4, 0.55, -0.4),
            0.3,
        );
        s.block(
            Vec3::new(-1.62, 0.55, -0.52),
            Vec3::new(-1.18, 0.78, -0.3),
            IRON,
        );
        s.block(
            Vec3::new(-1.75, 0.7, -0.5),
            Vec3::new(-0.95, 0.8, -0.32),
            IRON,
        );
        props::barrel(s, Vec3::new(-2.0, 0.0, -0.9));
    } else {
        s.block(
            Vec3::new(chimney.x - 0.3, 2.4, chimney.z - 0.3),
            Vec3::new(chimney.x + 0.3, chimney.y, chimney.z + 0.3),
            stone,
        );
        // A trunk on two horses, half sawn into boards.
        for x in [-2.8, -0.6] {
            for side in [-1.0, 1.0] {
                s.beam(
                    Vec3::new(x, -0.05, 0.3 + side * 0.5),
                    Vec3::new(x, 0.75, 0.3 - side * 0.05),
                    0.09,
                    0.09,
                    Vec3::X,
                    OAK,
                );
            }
        }
        props::log(
            s,
            Vec3::new(-3.4, 0.95, 0.3),
            Vec3::new(0.2, 0.93, 0.25),
            0.24,
        );
        for k in 0..5 {
            let y = 0.04 + 0.07 * k as f32;
            let slip = 0.2 * (hash(k, 41) - 0.5);
            s.block(
                Vec3::new(1.2 + slip, y, -0.2),
                Vec3::new(3.6 + slip, y + 0.05, 0.25),
                PALE.shade(0.7 + 0.06 * k as f32),
            );
        }
    }
    // The yard: wood under the eaves, barrels, crates and a cart.
    let mut pile = Shell::default();
    props::woodstack(&mut pile, Vec3::ZERO, 3.0);
    let side = Transform::from_xyz(w * 0.5 + 0.55, 0.0, -0.6)
        .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
    s.place(&pile, side);
    for (x, z) in [(3.6, 1.9), (3.0, 2.3), (-4.8, 2.2)] {
        props::barrel(s, Vec3::new(x, -0.05, z));
    }
    props::crate_box(s, Vec3::new(-4.9, -0.05, 1.2), 0.75);
    props::crate_box(s, Vec3::new(-4.8, 0.7, 1.15), 0.5);
    let mut cart = Shell::default();
    props::cart(&mut cart);
    let parked = Transform::from_xyz(-5.3, 0.0, -1.3)
        .with_rotation(Quat::from_rotation_y(1.35 + kind as f32 * 0.3));
    s.place(&cart, parked);
}

/// The great barn: stone below, weathered boards above, under thatch.
pub fn barn() -> Shell {
    let mut s = Shell::default();
    let (w, d, high) = (11.0, 7.0, 3.6);
    let walls = Wall::around(w, d);
    let entry = Hole::new(w * 0.5, 3.2, 0.0, 3.25);
    for (i, side) in walls.iter().enumerate() {
        let holes: &[Hole] = if i == 0 { &[entry] } else { &[] };
        wall::surface(
            &mut s,
            side,
            [-0.3, 2.4],
            holes,
            RUBBLE,
            0.03,
            age(i as f32 * 3.0),
        );
        if i == 0 {
            // Boards above the stone, leaving the doorway free.
            for (from, to) in [(0.0, entry.u0), (entry.u1, w)] {
                let part = Wall {
                    foot: side.at(from, 0.0, 0.0),
                    length: to - from,
                    ..*side
                };
                boarding(&mut s, &part, 2.4, |_| high, BOARDS);
            }
        } else {
            boarding(&mut s, side, 2.4, |_| high, BOARDS);
        }
    }
    // Buttresses that hold the old walls up.
    for x in [-w * 0.5, -w * 0.18, w * 0.18, w * 0.5] {
        let z = -d * 0.5 - 0.3;
        s.block(
            Vec3::new(x - 0.3, -SINK_M, z - 0.3),
            Vec3::new(x + 0.3, 1.5, z + 0.3),
            RUBBLE,
        );
    }
    // Great doors, one leaf standing a little open.
    for (side, open) in [(-1.0, 0.0), (1.0, 0.55f32)] {
        let hinge = Vec3::new(side * 1.6, 0.0, d * 0.5 - 0.06);
        let turn = Quat::from_rotation_y(side * open);
        let toward = turn * Vec3::X * -side;
        for k in 0..6 {
            let centre = hinge + toward * (0.133 + 0.265 * k as f32) + Vec3::Y * 1.66;
            let shade = 0.8 + 0.35 * hash(k, 3 + side as i32);
            s.cuboid(
                centre,
                Vec3::new(0.25, 3.2, 0.06),
                turn,
                BOARDS.shade(shade),
            );
        }
        for y in [0.6, 2.6] {
            let centre = hinge + toward * 0.8 + Vec3::Y * y + turn * Vec3::Z * 0.05;
            s.cuboid(centre, Vec3::new(1.5, 0.14, 0.04), turn, OAK);
        }
    }
    s.face(
        [
            Vec3::new(-1.6, 0.0, d * 0.5 - 0.9),
            Vec3::new(1.6, 0.0, d * 0.5 - 0.9),
            Vec3::new(1.6, 3.25, d * 0.5 - 0.9),
            Vec3::new(-1.6, 3.25, d * 0.5 - 0.9),
        ],
        ATTIC.shade(0.5),
    );
    s.beam(
        Vec3::new(-1.95, 3.38, d * 0.5 + 0.05),
        Vec3::new(1.95, 3.38, d * 0.5 + 0.05),
        0.3,
        0.2,
        Vec3::Z,
        OAK,
    );
    let rise = d * 0.5 * 50f32.to_radians().tan();
    for gable in [1, 3] {
        let side = &walls[gable];
        boarding(
            &mut s,
            side,
            high,
            |u| high + rise * (1.0 - (u / d * 2.0 - 1.0).abs()),
            BOARDS.shade(0.85),
        );
        // The loft door in each gable.
        side.slab(
            &mut s,
            [d * 0.5, high + 1.0],
            Vec3::new(1.1, 1.4, 0.08),
            0.08,
            ATTIC.shade(1.5),
        );
    }
    s.beam(
        Vec3::new(-w * 0.5, high, d * 0.5),
        Vec3::new(w * 0.5, high, d * 0.5),
        0.2,
        0.16,
        Vec3::Z,
        OAK,
    );
    Roof {
        half_x: w * 0.5,
        half_z: d * 0.5,
        wall: high,
        rise,
        cover: Cover::Thatch,
        surf: thatch_surf(0),
        sag: 0.22,
        ruin: false,
        seed: 41.0,
    }
    .build(&mut s);
    for (x, z) in [(-4.4, 4.5), (-3.6, 4.4), (4.3, 4.5)] {
        props::barrel(&mut s, Vec3::new(x, -0.05, z));
    }
    s
}

/// The open-sided crib that the common store lies in; the grain is apart.
pub fn crib() -> Shell {
    let mut s = Shell::default();
    let (x, z) = (CRIB_HALF.x, CRIB_HALF.y);
    let top = STORE_BASE + STORE_HEIGHT;
    // Staddle stones keep the floor from rats and damp.
    for px in [-x + 0.2, 0.0, x - 0.2] {
        for pz in [-z + 0.2, z - 0.2] {
            s.lathe(
                Vec3::new(px, -0.6, pz),
                &[
                    (0.3, 0.0),
                    (0.2, 1.0),
                    (0.4, 1.05),
                    (0.34, 1.2),
                    (0.0, 1.24),
                ],
                8,
                DRESSED,
            );
        }
    }
    s.block(
        Vec3::new(-x, STORE_BASE - 0.24, -z),
        Vec3::new(x, STORE_BASE - 0.02, z),
        OAK,
    );
    for px in [-x, 0.0, x] {
        for pz in [-z, z] {
            s.block(
                Vec3::new(px - 0.11, STORE_BASE - 0.1, pz - 0.11),
                Vec3::new(px + 0.11, top + 0.25, pz + 0.11),
                OAK,
            );
        }
    }
    // Slats: open enough that the level shows from every side.
    let slats = 13;
    for k in 1..=slats {
        let y = STORE_BASE + STORE_HEIGHT * k as f32 / (slats as f32 + 0.6);
        let wobble = |n: i32| 0.04 * (hash(k, n) - 0.5);
        for (a, b, out) in [
            (Vec3::new(-x, 0.0, z), Vec3::new(x, 0.0, z), Vec3::Z),
            (Vec3::new(-x, 0.0, -z), Vec3::new(x, 0.0, -z), Vec3::NEG_Z),
            (Vec3::new(x, 0.0, -z), Vec3::new(x, 0.0, z), Vec3::X),
            (Vec3::new(-x, 0.0, -z), Vec3::new(-x, 0.0, z), Vec3::NEG_X),
        ] {
            let at = |p: Vec3, n| p + Vec3::Y * (y + wobble(n)) + out * 0.09;
            s.beam(at(a, 1), at(b, 2), 0.13, 0.035, out, OAK.shade(1.25));
        }
    }
    // Pale marks at each quarter of a year's food.
    for quarter in 1..=4 {
        let y = STORE_BASE + STORE_HEIGHT * quarter as f32 / 4.0;
        for px in [-x, x] {
            for pz in [-z, z] {
                s.block(
                    Vec3::new(px - 0.17, y - 0.07, pz - 0.17),
                    Vec3::new(px + 0.17, y + 0.07, pz + 0.17),
                    PALE,
                );
            }
        }
    }
    // Boarded gables close the roof.
    for side in [1, 3] {
        let walls = Wall::around(x * 2.0, z * 2.0);
        let rise = z * 48f32.to_radians().tan();
        let slope = |u: f32| top + 0.3 + rise * (1.0 - (u / z - 1.0).abs());
        boarding(&mut s, &walls[side], top + 0.05, slope, BOARDS.shade(0.8));
    }
    for pz in [-z, z] {
        s.beam(
            Vec3::new(-x, top + 0.2, pz),
            Vec3::new(x, top + 0.2, pz),
            0.18,
            0.18,
            Vec3::Z,
            OAK,
        );
    }
    Roof {
        half_x: x,
        half_z: z,
        wall: top + 0.3,
        rise: z * 48f32.to_radians().tan(),
        cover: Cover::Thatch,
        surf: thatch_surf(2),
        sag: 0.08,
        ruin: false,
        seed: 77.0,
    }
    .build(&mut s);
    // A ladder up the front.
    let foot = |side: f32| Vec3::new(1.4 + side * 0.25, -0.1, z + 1.0);
    let head = |side: f32| Vec3::new(1.4 + side * 0.22, STORE_BASE + 2.6, z + 0.14);
    for side in [-1.0, 1.0] {
        s.beam(foot(side), head(side), 0.07, 0.05, Vec3::Z, BOARDS);
    }
    for k in 1..9 {
        let t = k as f32 / 9.0;
        s.beam(
            foot(-1.0).lerp(head(-1.0), t),
            foot(1.0).lerp(head(1.0), t),
            0.05,
            0.04,
            Vec3::Z,
            BOARDS,
        );
    }
    s
}

/// The grain itself, one metre high; the viewer scales it to the store. `2x` by
/// `2z` metres across, `full` metres when the store is full.
pub fn heap(Vec2 { x, y: z }: Vec2, full: f32) -> Shell {
    let mut s = Shell::default();
    // Its sides are laid out as if full height, so that a full crib is unstretched.
    const ACROSS: usize = 14;
    const UP: usize = 26;
    for (side, w) in Wall::around(x * 2.0, z * 2.0).iter().enumerate() {
        let mut ids = Vec::new();
        for j in 0..=UP {
            for i in 0..=ACROSS {
                let u = w.length * i as f32 / ACROSS as f32;
                let v = j as f32 / UP as f32;
                // Lumpy and streaked, as poured grain and ears lie.
                let lump = noise(u * 2.3 + side as f32 * 9.0, v * full * 2.3);
                let settled = noise(u * 0.6, v * full * 3.6 + side as f32);
                let shade = 0.85 + 0.35 * lump + 0.2 * settled;
                let inward = if i == 0 || i == ACROSS {
                    0.0
                } else {
                    0.07 * lump
                };
                let uv = Vec2::new(u, v * full);
                ids.push(s.vertex(w.at(u, v * 0.93, inward), w.out, uv, GRAIN.shade(shade)));
            }
        }
        for j in 0..UP {
            for i in 0..ACROSS {
                let a = ids[j * (ACROSS + 1) + i];
                let b = ids[(j + 1) * (ACROSS + 1) + i];
                s.triangle(a, a + 1, b + 1);
                s.triangle(a, b + 1, b);
            }
        }
    }
    let n = 8;
    s.sheet(
        (n, n),
        GRAIN,
        |i, j| {
            let (u, v) = (
                i as f32 / n as f32 * 2.0 - 1.0,
                j as f32 / n as f32 * 2.0 - 1.0,
            );
            let heap = 0.09 * (1.0 - u * u) * (1.0 - v * v) * (1.0 + 0.5 * noise(u * 3.0, v * 3.0));
            (
                Vec3::new(u * x, 0.93 + heap, -v * z),
                Vec3::splat(1.05 + 0.2 * noise(u * 6.0, v * 6.0)),
            )
        },
        |_, _| false,
    );
    s
}

pub fn well() -> Shell {
    let mut s = Shell::default();
    let ring = [
        (1.12, -0.5),
        (1.08, 0.3),
        (1.05, 0.78),
        (1.12, 0.8),
        (1.1, 0.95),
        (0.8, 0.95),
        (0.78, 0.4),
    ];
    s.lathe(Vec3::ZERO, &ring, 16, RUBBLE);
    s.lathe(Vec3::ZERO, &[(0.8, 0.45), (0.0, 0.451)], 16, WATER);
    // A paving of worn stone round it.
    s.lathe(
        Vec3::ZERO,
        &[(2.1, -0.2), (1.95, 0.08), (1.1, 0.12)],
        18,
        DRESSED.shade(0.75),
    );
    for x in [-1.2, 1.2] {
        s.beam(
            Vec3::new(x, -0.2, 0.0),
            Vec3::new(x * 0.98, 2.35, 0.0),
            0.18,
            0.18,
            Vec3::Z,
            OAK,
        );
    }
    props::log(
        &mut s,
        Vec3::new(-1.2, 1.55, 0.0),
        Vec3::new(1.2, 1.55, 0.0),
        0.11,
    );
    s.beam(
        Vec3::new(1.3, 1.55, 0.0),
        Vec3::new(1.42, 1.25, 0.12),
        0.05,
        0.05,
        Vec3::X,
        IRON,
    );
    s.beam(
        Vec3::new(0.15, 1.45, 0.11),
        Vec3::new(0.15, 1.18, 0.2),
        0.025,
        0.025,
        Vec3::Z,
        PALE.shade(0.5),
    );
    let bucket = Vec3::new(0.15, 0.95, 0.93);
    s.lathe(
        bucket,
        &[(0.13, 0.0), (0.18, 0.28), (0.16, 0.28), (0.12, 0.05)],
        10,
        BOARDS,
    );
    s.lathe(bucket, &[(0.15, 0.08), (0.163, 0.12)], 10, IRON);
    Roof {
        half_x: 1.2,
        half_z: 0.75,
        wall: 2.25,
        rise: 0.75,
        cover: Cover::Shingle,
        surf: SHINGLE,
        sag: 0.03,
        ruin: false,
        seed: 13.0,
    }
    .build(&mut s);
    s
}

/// Height of the deck above the ground, `s` metres from mid-river: level
/// with the banks at both ends and just clear of normal water between.
pub fn deck_lift(s: f32) -> f32 {
    let t = ((plan::BRIDGE_HALF_M - s.abs()) / 14.0).clamp(0.0, 1.0);
    0.14 + 0.56 * t * t * (3.0 - 2.0 * t)
}

/// A plank footbridge on log trestles, in render space.
pub fn bridge(valley: &Valley, bridge: &plan::Bridge) -> Shell {
    const PLANK: f32 = 0.34;
    const HALF_WIDE: f32 = 1.6;
    const BAY: f32 = 3.4;
    let side = bridge.across.perp();
    let at = |s: f32, off: f32, lift: f32| {
        let p = Vec2::from(bridge.at(s)) + side * off;
        space::ground(valley, p.to_array()) + Vec3::Y * lift
    };
    let mut shell = Shell::default();
    let planks = (2.0 * plan::BRIDGE_HALF_M / PLANK) as i32;
    for i in 0..planks {
        let s = -plan::BRIDGE_HALF_M + (i as f32 + 0.5) * PLANK;
        let skew = |n| 0.09 * (hash(i, n) - 0.5);
        let a = at(
            s + skew(1) * 0.4,
            -HALF_WIDE - skew(2),
            deck_lift(s) - 0.035,
        );
        let b = at(
            s - skew(1) * 0.4,
            HALF_WIDE + skew(3),
            deck_lift(s) - 0.035 + skew(4) * 0.15,
        );
        let shade = 0.65 + 0.6 * hash(i, 9);
        shell.beam(
            a,
            b,
            PLANK - 0.025,
            0.07,
            Vec3::Y,
            SILVERED.shade(shade * 0.75),
        );
    }
    let bays = (2.0 * plan::BRIDGE_HALF_M / BAY).round() as i32;
    let bay = 2.0 * plan::BRIDGE_HALF_M / bays as f32;
    for i in 0..=bays {
        let s = -plan::BRIDGE_HALF_M + i as f32 * bay;
        let y = deck_lift(s);
        // The trestle: splayed piles, a cap and a brace.
        for edge in [-1.0f32, 1.0] {
            props::log(
                &mut shell,
                at(s, edge * (HALF_WIDE + 0.15), -1.3),
                at(s, edge * (HALF_WIDE - 0.3), y - 0.2),
                0.13,
            );
            let lean = 0.07 * (hash(i, edge as i32 + 5) - 0.5);
            let post = at(s, edge * (HALF_WIDE - 0.05), y - 0.3);
            let head = at(s + lean, edge * (HALF_WIDE - 0.03), y + 1.05);
            shell.beam(
                post,
                head,
                0.11,
                0.11,
                Vec3::Y.cross(head - post),
                OAK.shade(1.4),
            );
        }
        props::log(
            &mut shell,
            at(s, -HALF_WIDE - 0.1, y - 0.2),
            at(s, HALF_WIDE + 0.1, y - 0.2),
            0.12,
        );
        shell.beam(
            at(s, -HALF_WIDE + 0.15, -0.5),
            at(s, HALF_WIDE - 0.25, y - 0.3),
            0.09,
            0.06,
            Vec3::X,
            OAK,
        );
        if i == bays {
            break;
        }
        for edge in [-1.0f32, 1.0] {
            let next = s + bay;
            let off = edge * (HALF_WIDE - 0.3);
            props::log(
                &mut shell,
                at(s, off, y - 0.16),
                at(next, off, deck_lift(next) - 0.16),
                0.1,
            );
            for (lift, thick) in [(1.0, 0.1), (0.55, 0.07)] {
                let dip = 0.04 * hash(i, 60);
                let rail = edge * (HALF_WIDE - 0.05);
                let a = at(s, rail, y + lift);
                let b = at(next, rail, deck_lift(next) + lift - dip);
                shell.beam(a, b, thick, 0.07, Vec3::Y, SILVERED.shade(0.6));
            }
        }
    }
    shell
}

/// An oak post with the iron frame of its lantern.
pub fn lamp_post() -> Shell {
    let mut s = Shell::default();
    let h = LAMP_HEIGHT;
    s.lathe(
        Vec3::ZERO,
        &[(0.26, -0.4), (0.22, 0.25), (0.0, 0.3)],
        8,
        RUBBLE,
    );
    s.beam(
        Vec3::new(0.0, -0.4, 0.0),
        Vec3::new(0.02, h - 0.22, 0.0),
        0.15,
        0.15,
        Vec3::Z,
        OAK,
    );
    s.block(
        Vec3::new(-0.19, h - 0.24, -0.19),
        Vec3::new(0.19, h - 0.18, 0.19),
        IRON,
    );
    for x in [-0.15, 0.15] {
        for z in [-0.15, 0.15] {
            s.block(
                Vec3::new(x - 0.016, h - 0.2, z - 0.016),
                Vec3::new(x + 0.016, h + 0.2, z + 0.016),
                IRON,
            );
        }
    }
    s.lathe(
        Vec3::Y * (h + 0.19),
        &[
            (0.3, 0.0),
            (0.11, 0.17),
            (0.04, 0.19),
            (0.05, 0.27),
            (0.0, 0.3),
        ],
        4,
        IRON,
    );
    s
}

/// The panes of a lantern, apart, so that they can be lit.
pub fn lamp_head() -> Shell {
    let mut s = Shell::default();
    for (i, w) in Wall::around(0.28, 0.28).iter().enumerate() {
        let p = |u, v| w.at(u, v + LAMP_HEIGHT - 0.18, 0.0);
        wall::pane(
            &mut s,
            [p(0.0, 0.0), p(0.28, 0.0), p(0.28, 0.36), p(0.0, 0.36)],
            i,
        );
    }
    s
}
