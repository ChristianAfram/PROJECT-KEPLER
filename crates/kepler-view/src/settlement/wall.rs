//! Walls with real openings: uneven surfaces that carry damp and streaks,
//! deep-set windows, plank doors and the timbers of a frame.

use bevy::prelude::*;

use super::mesh::{Shell, Surf, hash, noise};
use crate::scans::Scan;

/// Window lights in the glow picture: cells across and down.
pub const PANES: (usize, usize) = (4, 2);

const DAMP: Vec3 = Vec3::new(0.62, 0.64, 0.50);
const IRON: Surf = Surf::new(Scan::Planks, 1.0, [0.25, 0.25, 0.28]);
const BOARD: Surf = Surf::new(Scan::Planks, 1.4, [2.4, 2.1, 1.8]);

/// One face of a building, seen from outside: `u` runs right from its left
/// foot, `v` up.
#[derive(Clone, Copy)]
pub struct Wall {
    pub foot: Vec3,
    pub right: Vec3,
    pub out: Vec3,
    pub length: f32,
}

#[derive(Clone, Copy)]
pub struct Hole {
    pub u0: f32,
    pub u1: f32,
    pub v0: f32,
    pub v1: f32,
}

impl Hole {
    pub fn new(u: f32, width: f32, v0: f32, height: f32) -> Self {
        Self {
            u0: u - width * 0.5,
            u1: u + width * 0.5,
            v0,
            v1: v0 + height,
        }
    }

    fn holds(&self, u: f32, v: f32) -> bool {
        u > self.u0 && u < self.u1 && v > self.v0 && v < self.v1
    }
}

/// How a window is dressed.
#[derive(Clone, Copy)]
pub struct Trim {
    /// How far the glass sits behind the face.
    pub depth: f32,
    pub frame: Surf,
    pub sill: Surf,
    pub shutter: Option<Surf>,
    pub ruin: bool,
}

impl Wall {
    /// The four walls of a `w` by `d` building: front (+z), +x, back, -x.
    pub fn around(w: f32, d: f32) -> [Self; 4] {
        let (x, z) = (w * 0.5, d * 0.5);
        [
            (Vec3::new(-x, 0.0, z), Vec3::X, Vec3::Z, w),
            (Vec3::new(x, 0.0, z), Vec3::NEG_Z, Vec3::X, d),
            (Vec3::new(x, 0.0, -z), Vec3::NEG_X, Vec3::NEG_Z, w),
            (Vec3::new(-x, 0.0, -z), Vec3::Z, Vec3::NEG_X, d),
        ]
        .map(|(foot, right, out, length)| Self {
            foot,
            right,
            out,
            length,
        })
    }

    pub fn at(&self, u: f32, v: f32, inward: f32) -> Vec3 {
        self.foot + self.right * u + Vec3::Y * v - self.out * inward
    }

    fn turn(&self) -> Quat {
        Quat::from_mat3(&Mat3::from_cols(self.right, Vec3::Y, self.out))
    }

    /// A box lying on the face: centre `(u, v)`, standing `proud` of it.
    pub fn slab(&self, shell: &mut Shell, [u, v]: [f32; 2], size: Vec3, proud: f32, surf: Surf) {
        let centre = self.at(u, v, -(proud - size.z * 0.5));
        shell.cuboid(centre, size, self.turn(), surf);
    }

    /// A timber from one point of the face to another.
    pub fn timber(&self, shell: &mut Shell, a: [f32; 2], b: [f32; 2], wide: f32, surf: Surf) {
        let p = |q: [f32; 2]| self.at(q[0], q[1], -0.015);
        shell.beam(p(a), p(b), wide, 0.075, self.out, surf);
    }
}

fn cuts(length: f32, step: f32, extra: impl Iterator<Item = f32>) -> Vec<f32> {
    let n = (length / step).ceil().max(1.0) as usize;
    let mut cuts: Vec<f32> = (0..=n).map(|i| length * i as f32 / n as f32).collect();
    cuts.extend(extra.filter(|c| *c > 0.0 && *c < length));
    cuts.sort_by(f32::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 0.03);
    cuts
}

/// How a wall surface has aged.
#[derive(Clone, Copy)]
pub struct Age {
    /// How far the face wanders in and out.
    pub bumps: f32,
    pub seed: f32,
}

/// The face between heights `from` and `to`, `proud` of the wall line, with
/// its openings left out, damp at the foot and streaks under the sills.
pub fn surface(
    shell: &mut Shell,
    wall: &Wall,
    [from, to]: [f32; 2],
    holes: &[Hole],
    surf: Surf,
    proud: f32,
    age: Age,
) {
    let us = cuts(wall.length, 0.62, holes.iter().flat_map(|h| [h.u0, h.u1]));
    let mut vs = cuts(
        to - from,
        0.55,
        holes.iter().flat_map(|h| [h.v0 - from, h.v1 - from]),
    );
    vs.iter_mut().for_each(|v| *v += from);
    let corner = |u: f32, v: f32| {
        // Still at the corners and round the openings, so that nothing gapes.
        let edge = holes
            .iter()
            .map(|h| {
                let du = (h.u0 - u).max(u - h.u1).max(0.0);
                let dv = (h.v0 - v).max(v - h.v1).max(0.0);
                du.max(dv)
            })
            .fold(u.min(wall.length - u), f32::min);
        let calm = (edge * 3.0).clamp(0.0, 1.0);
        let bump = age.bumps * calm * noise(u * 1.7 + age.seed, v * 1.7);
        let at = wall.at(u, v, -(proud + bump));

        let mut light = 1.0
            + 0.11 * noise(u * 0.8 + age.seed * 3.0, v * 0.8)
            + 0.07 * noise(u * 2.9, v * 2.9 + age.seed);
        for h in holes {
            let below = h.v0 - v;
            if u > h.u0 - 0.1 && u < h.u1 + 0.1 && (0.0..0.9).contains(&below) {
                let drip = 0.6 + 0.4 * noise(u * 11.0 + age.seed, 0.5);
                light *= 1.0 - 0.22 * (1.0 - below / 0.9) * drip;
            }
        }
        let rise = 0.55 + 0.35 * noise(u * 1.3 + age.seed, 7.0);
        let damp = (1.0 - v / rise).clamp(0.0, 1.0);
        let tint = Vec3::splat(light).lerp(DAMP * light, damp);
        (at, surf.mul(tint))
    };
    for u in us.windows(2) {
        for v in vs.windows(2) {
            let (mu, mv) = ((u[0] + u[1]) * 0.5, (v[0] + v[1]) * 0.5);
            if holes.iter().any(|h| h.holds(mu, mv)) {
                continue;
            }
            shell.poly([
                corner(u[0], v[0]),
                corner(u[1], v[0]),
                corner(u[1], v[1]),
                corner(u[0], v[1]),
            ]);
        }
    }
}

/// The four sides of an opening, from the face inwards.
fn reveals(shell: &mut Shell, wall: &Wall, h: &Hole, depth: f32, surf: Surf) {
    let p = |u, v, i| wall.at(u, v, i);
    let out = -0.05;
    let dim = surf.shade(0.8);
    shell.face(
        [
            p(h.u0, h.v0, out),
            p(h.u1, h.v0, out),
            p(h.u1, h.v0, depth),
            p(h.u0, h.v0, depth),
        ],
        surf,
    );
    shell.face(
        [
            p(h.u0, h.v1, depth),
            p(h.u1, h.v1, depth),
            p(h.u1, h.v1, out),
            p(h.u0, h.v1, out),
        ],
        dim,
    );
    shell.face(
        [
            p(h.u0, h.v0, out),
            p(h.u0, h.v0, depth),
            p(h.u0, h.v1, depth),
            p(h.u0, h.v1, out),
        ],
        dim,
    );
    shell.face(
        [
            p(h.u1, h.v0, depth),
            p(h.u1, h.v0, out),
            p(h.u1, h.v1, out),
            p(h.u1, h.v1, depth),
        ],
        dim,
    );
}

/// A pane in the glass mesh, showing cell `pane` of the glow picture.
pub fn pane(glass: &mut Shell, corners: [Vec3; 4], pane: usize) {
    let normal = (corners[1] - corners[0])
        .cross(corners[3] - corners[0])
        .normalize_or(Vec3::Z);
    let cell = Vec2::new((pane % PANES.0) as f32, (pane / PANES.0 % PANES.1) as f32);
    let cells = Vec2::new(PANES.0 as f32, PANES.1 as f32);
    let surf = Surf::new(Scan::Clay, 1.0, [1.0, 1.0, 1.0]);
    let ids: Vec<u32> = corners
        .iter()
        .zip([[0.02, 0.98], [0.98, 0.98], [0.98, 0.02], [0.02, 0.02]])
        .map(|(at, uv)| glass.vertex(*at, normal, (cell + Vec2::from(uv)) / cells, surf))
        .collect();
    glass.triangle(ids[0], ids[1], ids[2]);
    glass.triangle(ids[0], ids[2], ids[3]);
}

/// A small deep-set window with its frame, glazing bars, sill and shutters.
pub fn window(
    body: &mut Shell,
    glass: &mut Shell,
    wall: &Wall,
    h: &Hole,
    reveal: Surf,
    trim: Trim,
    id: usize,
) {
    let (wide, tall) = (h.u1 - h.u0, h.v1 - h.v0);
    let (mu, mv) = ((h.u0 + h.u1) * 0.5, (h.v0 + h.v1) * 0.5);
    let depth = trim.depth;
    reveals(body, wall, h, depth, reveal);
    let p = |u, v| wall.at(u, v, depth);
    pane(
        glass,
        [p(h.u0, h.v0), p(h.u1, h.v0), p(h.u1, h.v1), p(h.u0, h.v1)],
        id,
    );
    let frame = trim.frame;
    // Frame and bars stand just before the glass.
    let at = |shell: &mut Shell, c: [f32; 2], size: [f32; 2]| {
        let size = Vec3::new(size[0], size[1], 0.035);
        wall.slab(shell, c, size, 0.035 - depth, frame);
    };
    for u in [h.u0 + 0.035, h.u1 - 0.035] {
        at(body, [u, mv], [0.07, tall]);
    }
    for v in [h.v0 + 0.035, h.v1 - 0.035] {
        at(body, [mu, v], [wide, 0.07]);
    }
    at(body, [mu, mv], [0.035, tall]);
    at(body, [mu, h.v0 + tall * 0.34], [wide, 0.025]);
    at(body, [mu, h.v0 + tall * 0.67], [wide, 0.025]);

    wall.slab(
        body,
        [mu, h.v0 - 0.035],
        Vec3::new(wide + 0.22, 0.08, depth + 0.1),
        0.08,
        trim.sill,
    );
    wall.timber(
        body,
        [h.u0 - 0.12, h.v1 + 0.075],
        [h.u1 + 0.12, h.v1 + 0.075],
        0.14,
        frame,
    );
    if let Some(paint) = trim.shutter {
        for (side, edge) in [(-1.0, h.u0), (1.0, h.u1)] {
            let fallen = trim.ruin && (side > 0.0) == id.is_multiple_of(2);
            if fallen {
                let top = [edge + side * 0.08, h.v1];
                let low = [edge + side * 0.45, h.v0 - 0.25];
                wall.timber(body, top, low, wide * 0.48, paint.shade(0.7));
                continue;
            }
            if trim.ruin {
                continue;
            }
            let u = edge + side * (wide * 0.25 + 0.03);
            // Three boards with gaps, held by two ledges.
            for k in -1..=1 {
                let board = Vec3::new(wide * 0.155, tall, 0.03);
                let own = paint.shade(0.9 + 0.2 * hash(k + id as i32 * 7, 3));
                wall.slab(body, [u + k as f32 * wide * 0.165, mv], board, 0.045, own);
            }
            for v in [h.v0 + 0.13, h.v1 - 0.13] {
                let ledge = Vec3::new(wide * 0.5, 0.06, 0.025);
                wall.slab(body, [u, v], ledge, 0.06, paint.shade(0.75));
            }
        }
    }
    if trim.ruin {
        for k in 0..3 {
            let slant = 0.12 * (hash(id as i32, k) - 0.5);
            let v = h.v0 + tall * (0.18 + 0.32 * k as f32);
            let a = wall.at(h.u0 - 0.1, v - slant, -0.07);
            let b = wall.at(h.u1 + 0.1, v + slant, -0.07);
            body.beam(
                a,
                b,
                0.14,
                0.03,
                wall.out,
                BOARD.shade(0.6 + 0.1 * k as f32),
            );
        }
    }
}

/// A plank door in its opening, with a stone step before it.
pub fn door(
    body: &mut Shell,
    wall: &Wall,
    h: &Hole,
    paint: Surf,
    reveal: Surf,
    stone: Surf,
    ruin: bool,
) {
    const DEPTH: f32 = 0.16;
    let (mu, wide) = ((h.u0 + h.u1) * 0.5, h.u1 - h.u0);
    reveals(body, wall, h, DEPTH, reveal);
    let planks = 5;
    for k in 0..planks {
        let each = wide / planks as f32;
        let u = h.u0 + each * (k as f32 + 0.5);
        let own = paint.shade(0.85 + 0.3 * hash(k, 11));
        let size = Vec3::new(each - 0.012, h.v1 - h.v0, 0.04);
        wall.slab(body, [u, (h.v0 + h.v1) * 0.5], size, 0.04 - DEPTH, own);
    }
    for v in [h.v0 + 0.3, h.v1 - 0.3] {
        let strap = Vec3::new(wide * 0.85, 0.06, 0.02);
        wall.slab(body, [mu - wide * 0.05, v], strap, 0.06 - DEPTH, IRON);
    }
    wall.timber(
        body,
        [h.u0 - 0.15, h.v1 + 0.09],
        [h.u1 + 0.15, h.v1 + 0.09],
        0.18,
        reveal.shade(0.7),
    );
    if ruin {
        for (a, b) in [((h.u0, 0.5), (h.u1, 1.35)), ((h.u0, 1.45), (h.u1, 0.7))] {
            let p = wall.at(a.0 - 0.15, a.1, -0.06);
            let q = wall.at(b.0 + 0.15, b.1, -0.06);
            body.beam(p, q, 0.16, 0.03, wall.out, BOARD);
        }
    }
    // Step: from deep in the ground to just above the sill of the door.
    let size = Vec3::new(wide + 0.55, 1.9, 0.6);
    wall.slab(body, [mu, h.v0 + 0.07 - size.y * 0.5], size, 0.55, stone);
}
