//! A mesh builder for [`crate::scans::Built`]: every face carries its scan, uv
//! in metres and a tint in the vertex colour.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::scans::{self, Scan};

/// What a face is made of: a scan, metres per repeat and a linear tint.
#[derive(Clone, Copy, Debug)]
pub struct Surf {
    pub scan: Scan,
    pub metres: f32,
    pub tint: Vec3,
}

impl Surf {
    pub const fn new(scan: Scan, metres: f32, [r, g, b]: [f32; 3]) -> Self {
        Self {
            scan,
            metres,
            tint: Vec3::new(r, g, b),
        }
    }

    pub fn shade(mut self, by: f32) -> Self {
        self.tint *= by;
        self
    }

    pub fn mul(mut self, by: Vec3) -> Self {
        self.tint *= by;
        self
    }
}

/// What the colour's alpha says of plaster laid by hand: more than all dry.
const HAND_LAID: f32 = 2.0;

/// A repeatable number in 0..1.
pub fn hash(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth value noise in -1..1, one feature per unit.
pub fn noise(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (smooth(x - x.floor()), smooth(y - y.floor()));
    let low = hash(i, j).lerp(hash(i + 1, j), fx);
    let high = hash(i, j + 1).lerp(hash(i + 1, j + 1), fx);
    low.lerp(high, fy) * 2.0 - 1.0
}

#[derive(Default)]
pub struct Shell {
    at: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    layer: Vec<[f32; 2]>,
    colour: Vec<[f32; 4]>,
    index: Vec<u32>,
}

/// The directions along and up a face with this normal.
fn axes(n: Vec3) -> (Vec3, Vec3) {
    let u = if n.y.abs() < 0.99 {
        Vec3::Y.cross(n).normalize()
    } else {
        Vec3::X
    };
    (u, n.cross(u))
}

impl Shell {
    pub fn vertex(&mut self, at: Vec3, normal: Vec3, uv: Vec2, surf: Surf) -> u32 {
        self.at.push(at.to_array());
        self.normal.push(normal.to_array());
        self.uv.push(uv.to_array());
        self.layer.push(scans::face(surf.scan, surf.metres));
        self.colour.push(surf.tint.extend(1.0).to_array());
        self.at.len() as u32 - 1
    }

    pub fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.index.extend([a, b, c]);
    }

    /// A flat face, corners counter-clockwise seen from outside, each with
    /// its own tint.
    pub fn poly<const N: usize>(&mut self, corners: [(Vec3, Surf); N]) {
        let [a, b, c] = [corners[0].0, corners[1].0, corners[N - 1].0];
        let normal = (b - a).cross(c - a).normalize_or(Vec3::Y);
        let (u, v) = axes(normal);
        let first = self.at.len() as u32;
        for (at, surf) in corners {
            self.vertex(at, normal, Vec2::new(at.dot(u), at.dot(v)), surf);
        }
        for k in 1..N as u32 - 1 {
            self.triangle(first, first + k, first + k + 1);
        }
    }

    pub fn face<const N: usize>(&mut self, corners: [Vec3; N], surf: Surf) {
        self.poly(corners.map(|c| (c, surf)));
    }

    /// Turns the normals of all vertices from `first` on towards the sky: a thin
    /// leaf lets the light through and is never black on one side.
    pub fn lift_since(&mut self, first: usize) {
        for normal in self.normal.iter_mut().skip(first) {
            let up = Vec3::from(*normal) * 0.45 + Vec3::Y * 0.8;
            *normal = up.normalize_or(Vec3::Y).to_array();
        }
    }

    /// Both sides of a thin face.
    pub fn leaf<const N: usize>(&mut self, mut corners: [Vec3; N], surf: Surf) {
        self.face(corners, surf);
        corners.reverse();
        self.face(corners, surf);
    }

    /// A box of `size` about `centre`, turned by `turn`. The grain of the scan
    /// runs up its sides.
    pub fn cuboid(&mut self, centre: Vec3, size: Vec3, turn: Quat, surf: Surf) {
        let h = size * 0.5;
        let p = |x: f32, y: f32, z: f32| centre + turn * Vec3::new(x * h.x, y * h.y, z * h.z);
        // A patch of the scan of its own, so that equal parts differ.
        let shift = Vec2::new(
            hash((centre.x * 37.0) as i32, (centre.z * 41.0) as i32),
            hash((centre.y * 43.0) as i32, (centre.x * 47.0) as i32),
        ) * surf.metres;
        for (corners, wide, tall) in [
            (
                [[-1., -1., 1.], [1., -1., 1.], [1., 1., 1.], [-1., 1., 1.]],
                size.x,
                size.y,
            ),
            (
                [
                    [1., -1., -1.],
                    [-1., -1., -1.],
                    [-1., 1., -1.],
                    [1., 1., -1.],
                ],
                size.x,
                size.y,
            ),
            (
                [[1., -1., 1.], [1., -1., -1.], [1., 1., -1.], [1., 1., 1.]],
                size.z,
                size.y,
            ),
            (
                [
                    [-1., -1., -1.],
                    [-1., -1., 1.],
                    [-1., 1., 1.],
                    [-1., 1., -1.],
                ],
                size.z,
                size.y,
            ),
            (
                [[-1., 1., 1.], [1., 1., 1.], [1., 1., -1.], [-1., 1., -1.]],
                size.x,
                size.z,
            ),
            (
                [
                    [-1., -1., -1.],
                    [1., -1., -1.],
                    [1., -1., 1.],
                    [-1., -1., 1.],
                ],
                size.x,
                size.z,
            ),
        ] {
            let c: [Vec3; 4] = corners.map(|[x, y, z]| p(x, y, z));
            let n = (c[1] - c[0]).cross(c[3] - c[0]).normalize_or(Vec3::Y);
            let first = self.at.len() as u32;
            for (at, uv) in c.into_iter().zip([[0., 0.], [1., 0.], [1., 1.], [0., 1.]]) {
                let uv = Vec2::from(uv) * Vec2::new(wide, tall) + shift;
                self.vertex(at, n, uv, surf);
            }
            self.triangle(first, first + 1, first + 2);
            self.triangle(first, first + 2, first + 3);
        }
    }

    /// An upright box between two corners.
    pub fn block(&mut self, min: Vec3, max: Vec3, surf: Surf) {
        self.cuboid((min + max) * 0.5, max - min, Quat::IDENTITY, surf);
    }

    /// A squared timber from `a` to `b`, `wide` across and `deep` along `out`.
    pub fn beam(&mut self, a: Vec3, b: Vec3, wide: f32, deep: f32, out: Vec3, surf: Surf) {
        let along = b - a;
        let length = along.length();
        if length < 1e-3 {
            return;
        }
        let y = along / length;
        let z = (out - y * out.dot(y)).normalize_or(y.any_orthonormal_vector());
        let turn = Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z));
        self.cuboid((a + b) * 0.5, Vec3::new(wide, length, deep), turn, surf);
    }

    /// A surface of revolution about the upright through `foot`, from
    /// (radius, height) pairs going upwards.
    pub fn lathe(&mut self, foot: Vec3, profile: &[(f32, f32)], sides: u32, surf: Surf) {
        let girth = profile.iter().map(|p| p.0).fold(0.0, f32::max) * TAU;
        let mut run = 0.0;
        for pair in profile.windows(2) {
            let ((r0, y0), (r1, y1)) = (pair[0], pair[1]);
            let long = Vec2::new(r1 - r0, y1 - y0).length();
            let lean = Vec2::new(y1 - y0, r0 - r1).normalize_or(Vec2::X);
            let first = self.at.len() as u32;
            for k in 0..=sides {
                let share = k as f32 / sides as f32;
                let (sin, cos) = (share * TAU).sin_cos();
                let out = Vec3::new(cos, 0.0, -sin);
                let normal = out * lean.x + Vec3::Y * lean.y;
                for (r, y, v) in [(r0, y0, run), (r1, y1, run + long)] {
                    let at = foot + out * r + Vec3::Y * y;
                    self.vertex(at, normal, Vec2::new(share * girth, v), surf);
                }
            }
            for k in 0..sides {
                let a = first + 2 * k;
                if r0 > 1e-3 {
                    self.triangle(a, a + 2, a + 3);
                }
                if r1 > 1e-3 {
                    self.triangle(a, a + 3, a + 1);
                }
            }
            run += long;
        }
    }

    /// A smooth sheet of `nu` by `nv` cells. `point` gives position and tint of
    /// a corner (a multiplier); its front is where u turns counter-clockwise to v. Cells for
    /// which `open` says yes are left out.
    pub fn sheet(
        &mut self,
        (nu, nv): (usize, usize),
        surf: Surf,
        mut point: impl FnMut(usize, usize) -> (Vec3, Vec3),
        open: impl Fn(usize, usize) -> bool,
    ) {
        let grid: Vec<_> = (0..=nv)
            .flat_map(|j| (0..=nu).map(move |i| (i, j)))
            .map(|(i, j)| point(i, j))
            .collect();
        let at = |i: usize, j: usize| grid[j * (nu + 1) + i].0;
        let first = self.at.len() as u32;
        let mut up = vec![0.0; nu + 1];
        for j in 0..=nv {
            let mut along = 0.0;
            for i in 0..=nu {
                if i > 0 {
                    along += at(i, j).distance(at(i - 1, j));
                }
                if j > 0 {
                    up[i] += at(i, j).distance(at(i, j - 1));
                }
                let du = at((i + 1).min(nu), j) - at(i.saturating_sub(1), j);
                let dv = at(i, (j + 1).min(nv)) - at(i, j.saturating_sub(1));
                let normal = du.cross(dv).normalize_or(Vec3::Y);
                let (p, tint) = grid[j * (nu + 1) + i];
                self.vertex(p, normal, Vec2::new(along, up[i]), surf.mul(tint));
            }
        }
        let id = |i: usize, j: usize| first + (j * (nu + 1) + i) as u32;
        for j in 0..nv {
            for i in 0..nu {
                if !open(i, j) {
                    self.triangle(id(i, j), id(i + 1, j), id(i + 1, j + 1));
                    self.triangle(id(i, j), id(i + 1, j + 1), id(i, j + 1));
                }
            }
        }
    }

    pub fn vertices(&self) -> usize {
        self.at.len()
    }

    /// How damp the vertices from `first` on are, 0..=1, by where they are.
    /// The colour's alpha carries it as what is dry of them, see
    /// `scans/built.wesl`; the built material is opaque.
    pub fn damp_since(&mut self, first: usize, damp: impl Fn(Vec3) -> f32) {
        for (at, colour) in self.at.iter().zip(&mut self.colour).skip(first) {
            colour[3] = 1.0 - damp(Vec3::from(*at)).clamp(0.0, 1.0);
        }
    }

    /// Marks the vertices from `first` on as plaster that hands have spread, see
    /// `scans/built.wesl`. Such a face is never damp.
    pub fn plaster_since(&mut self, first: usize) {
        for colour in self.colour.iter_mut().skip(first) {
            colour[3] = HAND_LAID;
        }
    }

    /// Add another shell, moved into place.
    pub fn place(&mut self, other: &Shell, to: Transform) {
        let first = self.at.len() as u32;
        self.at.extend(
            other
                .at
                .iter()
                .map(|p| to.transform_point((*p).into()).to_array()),
        );
        self.normal.extend(
            other
                .normal
                .iter()
                .map(|n| (to.rotation * Vec3::from(*n)).to_array()),
        );
        self.uv.extend(&other.uv);
        self.layer.extend(&other.layer);
        self.colour.extend(&other.colour);
        self.index.extend(other.index.iter().map(|i| i + first));
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Keep the triangles whose middle passes.
    pub fn keep(&mut self, stays: impl Fn(Vec3) -> bool) {
        let at = &self.at;
        let (triangles, _) = self.index.as_chunks::<3>();
        let middle =
            |t: &[u32; 3]| t.iter().map(|&i| Vec3::from(at[i as usize])).sum::<Vec3>() / 3.0;
        let kept: Vec<u32> = triangles
            .iter()
            .filter(|t| stays(middle(t)))
            .flatten()
            .copied()
            .collect();
        self.index = kept;
    }

    /// Give every triangle a back, for walls that are seen from within.
    pub fn line(&mut self) {
        let front = self.at.len() as u32;
        self.at.extend_from_within(..);
        self.uv.extend_from_within(..);
        self.layer.extend_from_within(..);
        self.colour.extend_from_within(..);
        let inward: Vec<_> = self.normal.iter().map(|n| n.map(|c| -c)).collect();
        self.normal.extend(inward);
        let (triangles, _) = self.index.as_chunks::<3>();
        let backs: Vec<u32> = triangles
            .iter()
            .flat_map(|[a, b, c]| [a + front, c + front, b + front])
            .collect();
        self.index.extend(backs);
    }

    /// Whether anything faces `eye` on the straight way from there to `to`.
    #[cfg(test)]
    pub fn hides(&self, eye: Vec3, to: Vec3) -> bool {
        let way = to - eye;
        let (triangles, _) = self.index.as_chunks::<3>();
        triangles.iter().any(|t| {
            let [a, b, c] = t.map(|i| Vec3::from(self.at[i as usize]));
            let n = (b - a).cross(c - a);
            let toward = way.dot(n);
            let s = (a - eye).dot(n) / toward;
            let p = eye + way * s;
            toward < 0.0
                && (0.0..=1.0).contains(&s)
                && [(a, b), (b, c), (c, a)]
                    .iter()
                    .all(|(u, v)| (v - u).cross(p - u).dot(n) >= 0.0)
        })
    }

    /// Multiply the colour of every vertex by what `by` says for its place.
    pub fn stain(&mut self, by: impl Fn(Vec3) -> Vec3) {
        for (at, colour) in self.at.iter().zip(&mut self.colour) {
            let t = by(Vec3::from(*at));
            for k in 0..3 {
                colour[k] *= t[k];
            }
        }
    }

    /// The box round every corner that a triangle uses.
    #[cfg(test)]
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let points = self.index.iter().map(|&i| Vec3::from(self.at[i as usize]));
        points.fold((Vec3::MAX, Vec3::MIN), |(low, high), p| {
            (low.min(p), high.max(p))
        })
    }

    #[cfg(test)]
    pub fn triangles(&self) -> usize {
        self.index.len() / 3
    }

    pub fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.layer)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colour)
        .with_inserted_indices(Indices::U32(self.index))
    }
}
