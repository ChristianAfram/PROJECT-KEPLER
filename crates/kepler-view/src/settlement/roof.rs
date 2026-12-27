//! Pitched roofs with their ridge along x: thick rounded thatch, or courses of
//! wooden shingles or clay tiles, sagging a little, with holes when the house
//! has been left.

use bevy::prelude::*;

use super::mesh::{Shell, Surf, hash, noise};
use super::plan::Cover;
use crate::scans::Scan;

/// Thickness of a thatch coat.
const THATCH_M: f32 = 0.38;
/// How far the eaves reach past the walls, and the verges past the gables.
const EAVE_M: f32 = 0.42;
const VERGE_M: f32 = 0.34;
const COURSE_M: f32 = 0.34;
/// Gap between wall top and the roof's own plane.
const LIFT_M: f32 = 0.06;

const RAFTER: Surf = Surf::new(Scan::Planks, 1.6, [1.0, 0.95, 0.9]);
const UNDERSIDE: Surf = Surf::new(Scan::Planks, 2.0, [0.55, 0.5, 0.45]);
/// How damp a covering is, 0..=1: at the eave, the gain from the ridge to the
/// eave, and what a house nobody mends adds. `scans/built.wesl` grows the moss.
const DAMP_AT_RIDGE: f32 = 0.1;
const DAMP_TO_EAVE: f32 = 0.75;
const DAMP_RUIN: f32 = 0.45;
/// A great roof dries better than a cottage's.
const DAMP_GREAT: f32 = 0.6;
/// How much of the eaves' damp the patches along it gather or lose.
const DAMP_PATCHES: f32 = 0.35;

/// `down` is the share of the way from the ridge to the eave.
fn damp(down: f32, ruin: bool, great: bool, patch: f32) -> f32 {
    let low = down.clamp(0.0, 1.0).powf(2.0);
    let mut damp = DAMP_AT_RIDGE + DAMP_TO_EAVE * low * (1.0 + DAMP_PATCHES * patch);
    if great {
        damp *= DAMP_GREAT;
    }
    if ruin {
        damp += DAMP_RUIN;
    }
    damp.clamp(0.0, 1.0)
}

#[derive(Clone, Copy)]
pub struct Roof {
    /// Half the length of the walls under it, along x.
    pub half_x: f32,
    /// Half the depth of the walls, along z.
    pub half_z: f32,
    /// Height of the wall tops.
    pub wall: f32,
    pub rise: f32,
    pub cover: Cover,
    pub surf: Surf,
    /// How far the middle of the ridge has sunk.
    pub sag: f32,
    /// Holes, moss and bare rafters.
    pub ruin: bool,
    pub seed: f32,
}

/// One side of the roof: `front` is +1 for the +z slope, -1 for the other.
#[derive(Clone, Copy)]
struct Slope {
    front: f32,
    ridge: f32,
    down: Vec3,
    normal: Vec3,
    /// Length from ridge to eave.
    length: f32,
    half_x: f32,
}

impl Roof {
    fn slope(&self, front: f32) -> Slope {
        let along = Vec2::new(self.half_z, self.rise).length();
        let down = Vec3::new(0.0, -self.rise, self.half_z * front) / along;
        let normal = Vec3::new(0.0, self.half_z, self.rise * front) / along;
        Slope {
            front,
            ridge: self.wall + self.rise + LIFT_M,
            down,
            normal,
            length: (self.half_z + EAVE_M) * along / self.half_z,
            half_x: self.half_x + VERGE_M,
        }
    }

    /// How far the roof has sunk and wandered at a place.
    fn settle(&self, x: f32, from_ridge: f32, length: f32, half_x: f32) -> f32 {
        let along = ((x / half_x + 1.0) * 0.5).clamp(0.0, 1.0);
        let ridge = 1.0 - (from_ridge / length).clamp(0.0, 1.0);
        let wander = 0.04 * noise(x * 1.1 + self.seed, from_ridge * 1.1);
        wander - self.sag * (along * std::f32::consts::PI).sin() * (0.35 + 0.65 * ridge)
    }

    /// A point `d` down the slope from the ridge and `h` above its plane.
    fn point(&self, s: Slope, x: f32, d: f32, h: f32) -> Vec3 {
        let p = Vec3::new(x, s.ridge, 0.0) + s.down * d + s.normal * h;
        p + Vec3::Y * self.settle(x, d, s.length, s.half_x)
    }

    /// Whether the roof has fallen in at a place (shares of length and slope).
    fn holed(&self, front: f32, x_share: f32, down_share: f32) -> bool {
        if !self.ruin {
            return false;
        }
        let k = self.seed as i32;
        let holes = [
            (1.0, 0.25 + 0.3 * hash(k, 1), 0.45, 0.2, 0.34),
            (-1.0, 0.6 + 0.2 * hash(k, 2), 0.5, 0.16, 0.3),
            (1.0, 0.82, 0.22, 0.09, 0.14),
        ];
        holes.iter().any(|&(side, cx, cy, rx, ry)| {
            let ragged = 1.0 + 0.45 * noise(x_share * 17.0 + self.seed, down_share * 11.0);
            let d = Vec2::new((x_share - cx) / rx, (down_share - cy) / ry);
            side == front && d.length() < ragged
        })
    }

    /// Soft differences of tone across the covering. No finer than its
    /// vertices can carry: what is finer is the shader's work.
    fn tint(&self, x: f32, d: f32, front: f32) -> Vec3 {
        let scale = if self.great() { 0.35 } else { 0.55 };
        Vec3::splat(1.0 + 0.07 * noise(x * scale + self.seed, d * scale + front * 9.0))
    }

    /// Longer than any cottage's.
    fn great(&self) -> bool {
        self.half_x > 6.5
    }

    /// Say how damp every vertex added since `first` is, by how low it sits.
    fn soak(&self, shell: &mut Shell, first: usize) {
        shell.damp_since(first, |p| {
            let down = 1.0 - (p.y - self.wall) / self.rise.max(0.1);
            let patch = noise(p.x * 0.8 + self.seed, p.z * 0.8);
            damp(down, self.ruin, self.great(), patch)
        });
    }

    pub fn build(&self, shell: &mut Shell) {
        let first = shell.vertices();
        for front in [1.0, -1.0] {
            let s = self.slope(front);
            match self.cover {
                Cover::Thatch => self.thatch(shell, s),
                Cover::Shingle | Cover::Tile => self.courses(shell, s),
            }
            if self.ruin {
                self.bare_rafters(shell, s);
            }
        }
        match self.cover {
            Cover::Thatch => self.thatch_ridge(shell),
            Cover::Shingle | Cover::Tile => self.ridge_and_barge(shell),
        }
        self.soak(shell, first);
    }

    fn thatch(&self, shell: &mut Shell, s: Slope) {
        let long = s.half_x;
        let nu = ((2.0 * long / 0.45) as usize).max(8);
        // Stations along x, thinning at both verges so that they are round.
        let mut xs = vec![(-long, 0.15), (-long + 0.07, 0.62), (-long + 0.2, 0.9)];
        for i in 1..nu {
            let x = -long + 2.0 * long * i as f32 / nu as f32;
            if x.abs() < long - 0.3 {
                xs.push((x, 1.0));
            }
        }
        xs.extend([(long - 0.2, 0.9), (long - 0.07, 0.62), (long, 0.15)]);
        let e = s.length;
        // Across the coat: underneath, round the eave, and up to the ridge.
        // (distance down, height, shade)
        let mut across = vec![
            (e * 0.6, 0.0, 0.45),
            (e - 0.16, 0.0, 0.5),
            (e - 0.01, 0.07, 0.62),
            (e + 0.05, 0.2, 0.7),
            (e - 0.01, 0.31, 0.9),
            (e - 0.14, 0.37, 1.0),
        ];
        let rows = ((e - 0.6) / 0.42).ceil() as usize;
        for j in 1..=rows {
            let d = (e - 0.14) * (1.0 - j as f32 / rows as f32);
            across.push((d.max(0.02), THATCH_M, 1.0));
        }
        let top = across.len() - 1;
        let count = xs.len() - 1;
        shell.sheet(
            (count, top),
            self.surf,
            |i, j| {
                let k = if s.front > 0.0 { i } else { count - i };
                let (x, thick) = xs[k];
                let (mut d, mut h, shade) = across[j];
                if j >= 2 {
                    h *= thick;
                    d -= (1.0 - thick) * 0.12 * f32::from(u8::from(j < 6));
                    d += 0.05 * noise(x * 4.0 + self.seed, 3.0) * f32::from(u8::from(j < 5));
                }
                let mut p = self.point(s, x, d, h);
                if j == top {
                    // Both sides meet over the ridge.
                    p.z = 0.0;
                    p.y = s.ridge + THATCH_M * thick * 1.35 + self.settle(x, 0.0, e, s.half_x);
                }
                (p, self.tint(x, d, s.front) * shade)
            },
            |i, j| {
                let k = if s.front > 0.0 { i } else { count - 1 - i };
                let x_share = (xs[k].0 / long + 1.0) * 0.5;
                self.holed(s.front, x_share, across[j].0 / e)
            },
        );
    }

    /// The second coat over a thatched ridge, with its cut zigzag edge.
    fn thatch_ridge(&self, shell: &mut Shell) {
        let s = self.slope(1.0);
        let long = s.half_x - 0.08;
        let nu = (2.0 * long / 0.22) as usize;
        let surf = self.surf.shade(1.22);
        let along = |i: usize| -long + 2.0 * long * i as f32 / nu as f32;
        shell.sheet(
            (nu, 4),
            surf,
            |i, j| {
                let x = along(i);
                let reach =
                    0.55 + if i % 4 < 2 { 0.1 } else { 0.0 } + 0.04 * noise(x * 2.0, self.seed);
                let (side, d, h) = [
                    (1.0, reach, THATCH_M + 0.03),
                    (1.0, reach * 0.5, THATCH_M + 0.09),
                    (1.0, 0.0, THATCH_M * 1.35 + 0.13),
                    (-1.0, reach * 0.5, THATCH_M + 0.09),
                    (-1.0, reach, THATCH_M + 0.03),
                ][j];
                let slope = self.slope(side);
                let mut p = self.point(slope, x, d, h);
                if j == 2 {
                    p.z = 0.0;
                    p.y = slope.ridge + h + self.settle(x, 0.0, slope.length, slope.half_x);
                }
                (p, self.tint(x, d, side))
            },
            |i, _| self.holed(1.0, (along(i) / long + 1.0) * 0.5, 0.1),
        );
    }

    fn courses(&self, shell: &mut Shell, s: Slope) {
        let long = s.half_x;
        let n = (s.length / COURSE_M).ceil() as usize;
        let step = s.length / n as f32;
        let nu = (2.0 * long / 0.62).ceil() as usize;
        // Counter-clockwise from outside: along x on the front, against it behind.
        let x_of = |i: usize| s.front * (-long + 2.0 * long * i as f32 / nu as f32);
        for k in 0..n {
            let low = s.length - k as f32 * step;
            let high = (low - step - 0.03).max(0.0);
            for i in 0..nu {
                let (x0, x1) = (x_of(i), x_of(i + 1));
                let x_share = ((x0 + x1) * 0.5 / long + 1.0) * 0.5;
                if self.holed(s.front, x_share, (low + high) * 0.5 / s.length) {
                    continue;
                }
                // Every piece of a course has slipped its own little way.
                let slip = |c: usize| 0.045 * (hash(c as i32 + k as i32 * 97, 5) - 0.5);
                let (l0, l1) = (low + slip(i), low + slip(i + 1));
                let spread = if self.great() { 0.07 } else { 0.12 };
                let own = 1.0 + spread * (hash((i + 131 * k) as i32, s.front as i32) - 0.5);
                let corner = |x: f32, d: f32, h: f32| {
                    let tint = self.tint(x, d, s.front) * own;
                    (self.point(s, x, d, h), self.surf.mul(tint))
                };
                shell.poly([
                    corner(x0, l0, 0.055),
                    corner(x1, l1, 0.055),
                    corner(x1, high, 0.012),
                    corner(x0, high, 0.012),
                ]);
                let butt =
                    |x: f32, d: f32, h: f32| (self.point(s, x, d, h), self.surf.shade(0.45 * own));
                shell.poly([
                    butt(x0, l0, 0.0),
                    butt(x1, l1, 0.0),
                    butt(x1, l1, 0.055),
                    butt(x0, l0, 0.055),
                ]);
            }
        }
        // The boards seen from below, under the eave and verges.
        for i in 0..nu {
            let (x0, x1) = (x_of(i), x_of(i + 1));
            let x_share = ((x0 + x1) * 0.5 / long + 1.0) * 0.5;
            for (d0, d1) in [(0.0, 0.5), (0.5, 1.0)] {
                if self.holed(s.front, x_share, (d0 + d1) * 0.5) {
                    continue;
                }
                let p = |x, share: f32| self.point(s, x, share * s.length, -0.004);
                shell.face([p(x0, d0), p(x1, d0), p(x1, d1), p(x0, d1)], UNDERSIDE);
            }
        }
        // Rafter ends under the eaves.
        let rafters = (2.0 * self.half_x / 0.6) as usize;
        for r in 0..=rafters {
            let x = -self.half_x + 0.06 + (2.0 * self.half_x - 0.12) * r as f32 / rafters as f32;
            let a = self.point(s, x, s.length - 0.75, -0.08);
            let b = self.point(s, x, s.length - 0.04, -0.07);
            shell.beam(a, b, 0.09, 0.11, s.normal, RAFTER);
        }
    }

    fn ridge_and_barge(&self, shell: &mut Shell) {
        let s = self.slope(1.0);
        let pieces = 7;
        let at = |i: usize| {
            let x = -s.half_x + 2.0 * s.half_x * i as f32 / pieces as f32;
            Vec3::new(
                x,
                s.ridge + 0.05 + self.settle(x, 0.0, s.length, s.half_x),
                0.0,
            )
        };
        let ridge = match self.cover {
            Cover::Tile => self.surf.shade(0.8),
            _ => self.surf.shade(0.65),
        };
        let tilted = Vec3::new(0.0, 1.0, 1.0);
        for i in 0..pieces {
            shell.beam(at(i), at(i + 1), 0.2, 0.2, tilted, ridge);
        }
        for front in [1.0, -1.0] {
            let s = self.slope(front);
            for x in [-s.half_x, s.half_x] {
                for (d0, d1) in [(0.0, 0.5), (0.5, 1.0)] {
                    let a = self.point(s, x, d0 * s.length, -0.03);
                    let b = self.point(s, x, d1 * s.length, -0.03);
                    shell.beam(a, b, 0.17, 0.07, s.normal, RAFTER);
                }
            }
        }
    }

    /// What shows where the covering has gone.
    fn bare_rafters(&self, shell: &mut Shell, s: Slope) {
        let rafters = (2.0 * self.half_x / 0.55) as usize;
        for r in 0..=rafters {
            let x = -self.half_x + 2.0 * self.half_x * r as f32 / rafters as f32;
            let a = self.point(s, x, 0.05, 0.0);
            let b = self.point(s, x, s.length - 0.2, 0.0);
            shell.beam(a, b, 0.09, 0.09, s.normal, RAFTER.shade(0.9));
        }
        for d in [0.3, 0.55, 0.8] {
            let a = self.point(s, -self.half_x, d * s.length, 0.06);
            let b = self.point(s, self.half_x, d * s.length, 0.06);
            shell.beam(a, b, 0.05, 0.03, s.normal, RAFTER.shade(0.8));
        }
    }

    /// The same roof as two flat slopes, for far away.
    pub fn build_far(&self, shell: &mut Shell) {
        let first = shell.vertices();
        let thick = match self.cover {
            Cover::Thatch => THATCH_M,
            Cover::Shingle | Cover::Tile => 0.04,
        };
        for front in [1.0, -1.0] {
            let s = self.slope(front);
            let x = s.half_x * front;
            let low = |x| self.point(s, x, s.length, thick);
            let mut top = Vec3::new(-x, s.ridge + thick * 1.35 - self.sag * 0.6, 0.0);
            let far = top + Vec3::X * 2.0 * x;
            let mid = |p: Vec3| p.with_y(p.y + self.sag * 0.3);
            let tint = self.tint(0.0, s.length * 0.5, front);
            shell.face([low(-x), low(x), mid(far), mid(top)], self.surf.mul(tint));
            if thick > 0.1 {
                let under = |x| self.point(s, x, s.length, 0.0);
                shell.face([under(-x), under(x), low(x), low(-x)], self.surf.shade(0.7));
            }
            if self.ruin && front > 0.0 {
                top.x = 0.0;
                let hole = |x: f32, d: f32| self.point(s, x, d * s.length, thick + 0.06);
                let cx = self.half_x * (2.0 * (0.25 + 0.3 * hash(self.seed as i32, 1)) - 1.0);
                let half = self.half_x * 0.34;
                shell.face(
                    [
                        hole(cx - half, 0.72),
                        hole(cx + half * 0.7, 0.66),
                        hole(cx + half, 0.22),
                        hole(cx - half * 0.6, 0.18),
                    ],
                    UNDERSIDE.shade(0.3),
                );
            }
        }
        self.soak(shell, first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moss_has_the_eaves_and_the_houses_nobody_mends() {
        assert!(damp(1.0, false, false, 0.0) > 3.0 * damp(0.0, false, false, 0.0));
        assert!(damp(0.5, true, false, 0.0) > damp(0.5, false, false, 0.0) + 0.3);
        assert!(damp(1.0, false, true, 0.0) < damp(1.0, false, false, 0.0));
        for down in [-1.0, 0.0, 0.3, 1.0, 2.0] {
            for patch in [-1.0, 1.0] {
                assert!((0.0..=1.0).contains(&damp(down, true, false, patch)));
            }
        }
    }
}
