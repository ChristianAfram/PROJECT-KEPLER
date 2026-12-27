//! What stands about the camera, in blocks of half a metre or more: enough to
//! ask where light is stopped and what colour it takes on there. The ground, the
//! faces of everything built and the crowns of trees are put in; what is shut in
//! behind walls is filled up, so that no light is ever looked for inside a house.

use bevy::math::{IVec3, UVec3, Vec3};

/// One place on the face of a thing, in the thing's own space or in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speck {
    pub at: Vec3,
    pub normal: Vec3,
    /// Share of light sent back, linear.
    pub colour: Vec3,
}

/// Marks a block that light does not pass.
const FULL: u32 = 1 << 31;
/// A block that no light from outside can reach.
const SHUT: u32 = FULL;

/// What a ray of light came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    /// Nothing in the way.
    Open,
    Face {
        /// Just before the face, on the side the ray came from.
        at: Vec3,
        /// Towards that side.
        normal: Vec3,
        colour: Vec3,
        /// How far it was.
        away: f32,
    },
}

#[derive(Clone, Debug)]
pub struct Stage {
    /// The lowest corner, and the length of a block's edge.
    low: Vec3,
    block: f32,
    size: UVec3,
    /// Colour (three times five bits, as a root) and normal (two times eight).
    blocks: Vec<u32>,
    /// Nothing stands higher than this.
    top: f32,
}

fn pack(normal: Vec3, colour: Vec3) -> u32 {
    let part = |v: f32| (v.clamp(0.0, 1.0).sqrt() * 31.0).round() as u32;
    let sum = normal.abs().element_sum().max(1e-6);
    let mut flat = [normal.x / sum, normal.z / sum];
    if normal.y < 0.0 {
        flat = [
            (1.0 - flat[1].abs()) * flat[0].signum(),
            (1.0 - flat[0].abs()) * flat[1].signum(),
        ];
    }
    let turn = |v: f32| ((v * 0.5 + 0.5) * 255.0).round() as u32;
    FULL | part(colour.x) << 26
        | part(colour.y) << 21
        | part(colour.z) << 16
        | turn(flat[0]) << 8
        | turn(flat[1])
}

fn colour_of(block: u32) -> Vec3 {
    let part = |by: u32| {
        let v = (block >> by & 31) as f32 / 31.0;
        v * v
    };
    Vec3::new(part(26), part(21), part(16))
}

fn normal_of(block: u32) -> Vec3 {
    let turn = |by: u32| (block >> by & 255) as f32 / 255.0 * 2.0 - 1.0;
    let (x, z) = (turn(8), turn(0));
    let y = 1.0 - x.abs() - z.abs();
    let (x, z) = if y < 0.0 {
        ((1.0 - z.abs()) * x.signum(), (1.0 - x.abs()) * z.signum())
    } else {
        (x, z)
    };
    Vec3::new(x, y, z).normalize_or(Vec3::Y)
}

impl Stage {
    /// Level or rolling ground: `ground` gives its height and colour at x and z.
    pub fn new(
        low: Vec3,
        block: f32,
        size: UVec3,
        ground: impl Fn(f32, f32) -> (f32, Vec3),
    ) -> Self {
        let mut stage = Self {
            low,
            block,
            size,
            blocks: vec![0; (size.x * size.y * size.z) as usize],
            top: low.y,
        };
        let (nx, nz) = (size.x as usize, size.z as usize);
        let along = |i: usize| (i as f32 - 0.5) * block;
        // One more on every side, for the slope.
        let floor: Vec<(f32, Vec3)> = (0..(nx + 2) * (nz + 2))
            .map(|i| ground(low.x + along(i % (nx + 2)), low.z + along(i / (nx + 2))))
            .collect();
        let at = |x: usize, z: usize| floor[z * (nx + 2) + x];
        for z in 0..nz {
            for x in 0..nx {
                let (height, colour) = at(x + 1, z + 1);
                let slope = Vec3::new(
                    at(x, z + 1).0 - at(x + 2, z + 1).0,
                    2.0 * block,
                    at(x + 1, z).0 - at(x + 1, z + 2).0,
                );
                let full = pack(slope.normalize_or(Vec3::Y), colour);
                let layers = ((height - low.y) / block).round().max(0.0) as u32;
                for y in 0..layers.min(size.y) {
                    let i = stage.index(UVec3::new(x as u32, y, z as u32));
                    stage.blocks[i] = full;
                }
                stage.top = stage.top.max(low.y + layers.min(size.y) as f32 * block);
            }
        }
        stage
    }

    fn index(&self, at: UVec3) -> usize {
        ((at.z * self.size.y + at.y) * self.size.x + at.x) as usize
    }

    fn block_at(&self, at: Vec3) -> Option<UVec3> {
        let cell = ((at - self.low) / self.block).floor().as_ivec3();
        let inside = cell.cmpge(IVec3::ZERO).all() && cell.cmplt(self.size.as_ivec3()).all();
        inside.then(|| cell.as_uvec3())
    }

    fn middle(&self, cell: UVec3) -> Vec3 {
        self.low + (cell.as_vec3() + 0.5) * self.block
    }

    /// Whether light can be here. Beyond the edges it can, but not below.
    pub fn is_open(&self, at: Vec3) -> bool {
        match self.block_at(at) {
            Some(cell) => self.blocks[self.index(cell)] == 0,
            None => at.y > self.low.y,
        }
    }

    /// Whether anything stands this near, to a block.
    pub fn is_near(&self, at: Vec3, reach: f32) -> bool {
        let of = |v: Vec3| ((v - self.low) / self.block).floor().as_ivec3();
        let most = self.size.as_ivec3() - 1;
        let from = of(at - reach).clamp(IVec3::ZERO, most).as_uvec3();
        let to = of(at + reach).clamp(IVec3::ZERO, most).as_uvec3();
        (from.z..=to.z).any(|z| {
            (from.y..=to.y).any(|y| {
                let i = self.index(UVec3::new(from.x, y, z));
                let row = i..=i + (to.x - from.x) as usize;
                self.blocks[row].iter().any(|block| *block != 0)
            })
        })
    }

    /// Put in a place on a face.
    pub fn put(&mut self, speck: Speck) {
        let Some(cell) = self.block_at(speck.at) else {
            return;
        };
        let i = self.index(cell);
        let colour = if self.blocks[i] == 0 {
            speck.colour
        } else {
            colour_of(self.blocks[i]).lerp(speck.colour, 0.4)
        };
        self.blocks[i] = pack(speck.normal, colour);
        self.top = self.top.max(self.middle(cell).y + 0.5 * self.block);
    }

    /// Put in the crown of a tree: an egg of leaves, `thick` 0..=1 of it full.
    pub fn crown(&mut self, centre: Vec3, half: Vec3, thick: f32, colour: Vec3) {
        let clip = |v: Vec3| {
            ((v - self.low) / self.block)
                .floor()
                .as_ivec3()
                .clamp(IVec3::ZERO, self.size.as_ivec3() - 1)
                .as_uvec3()
        };
        let (from, to) = (clip(centre - half), clip(centre + half));
        for z in from.z..=to.z {
            for y in from.y..=to.y {
                for x in from.x..=to.x {
                    let cell = UVec3::new(x, y, z);
                    let off = (self.middle(cell) - centre) / half.max(Vec3::splat(0.01));
                    let i = self.index(cell);
                    if off.length_squared() > 1.0 || self.blocks[i] != 0 {
                        continue;
                    }
                    // By where it is in the world, or it would flicker as the
                    // stage moves with the camera.
                    let p = (self.middle(cell) / self.block).round().as_ivec3();
                    if chance(p) < thick {
                        self.blocks[i] = pack(off.normalize_or(Vec3::Y), colour);
                        self.top = self.top.max(self.middle(cell).y + 0.5 * self.block);
                    }
                }
            }
        }
    }

    /// Fill what no light from the open air can reach.
    pub fn shut(&mut self) {
        let size = self.size;
        let mut reached = vec![false; self.blocks.len()];
        let mut todo = Vec::new();
        for z in 0..size.z {
            for x in 0..size.x {
                for y in 0..size.y {
                    let edge = x == 0 || z == 0 || x + 1 == size.x || z + 1 == size.z;
                    let cell = UVec3::new(x, y, z);
                    let i = self.index(cell);
                    if (edge || y + 1 == size.y) && self.blocks[i] == 0 {
                        reached[i] = true;
                        todo.push(cell);
                    }
                }
            }
        }
        while let Some(cell) = todo.pop() {
            for step in [
                IVec3::X,
                IVec3::NEG_X,
                IVec3::Y,
                IVec3::NEG_Y,
                IVec3::Z,
                IVec3::NEG_Z,
            ] {
                let next = cell.as_ivec3() + step;
                if next.cmplt(IVec3::ZERO).any() || next.cmpge(size.as_ivec3()).any() {
                    continue;
                }
                let next = next.as_uvec3();
                let i = self.index(next);
                if self.blocks[i] == 0 && !reached[i] {
                    reached[i] = true;
                    todo.push(next);
                }
            }
        }
        for (block, reached) in self.blocks.iter_mut().zip(reached) {
            if *block == 0 && !reached {
                *block = SHUT;
            }
        }
    }

    /// What lies along a ray, up to so far.
    pub fn look(&self, from: Vec3, ray: Vec3, reach: f32) -> Seen {
        let start = (from - self.low) / self.block;
        let mut cell = start.floor().as_ivec3();
        let step = IVec3::new(sign(ray.x), sign(ray.y), sign(ray.z));
        let size = self.size.as_ivec3();
        let each = |s: f32, r: f32, c: i32| {
            if r == 0.0 {
                return (f32::INFINITY, f32::INFINITY);
            }
            let edge = if r > 0.0 { c as f32 + 1.0 } else { c as f32 };
            ((edge - s) / r, (1.0 / r).abs())
        };
        let (mut tx, dx) = each(start.x, ray.x, cell.x);
        let (mut ty, dy) = each(start.y, ray.y, cell.y);
        let (mut tz, dz) = each(start.z, ray.z, cell.z);
        let far = reach / self.block;
        let above = ((self.top - self.low.y) / self.block).ceil() as i32;
        let mut face = -ray;
        let mut t = 0.0;
        loop {
            if t > far
                || (ray.y >= 0.0 && cell.y >= above)
                || (step.x >= 0 && cell.x >= size.x)
                || (step.x <= 0 && cell.x < 0)
                || (step.z >= 0 && cell.z >= size.z)
                || (step.z <= 0 && cell.z < 0)
                || (step.y <= 0 && cell.y < 0)
            {
                return Seen::Open;
            }
            if cell.cmpge(IVec3::ZERO).all() && cell.cmplt(size).all() {
                let block = self.blocks[self.index(cell.as_uvec3())];
                if block != 0 {
                    let mut normal = normal_of(block);
                    if normal.dot(ray) > 0.0 {
                        normal = -normal;
                    }
                    // A ray that grazes the face it is told of came through its
                    // side: go by the side of the block.
                    if normal.dot(ray) > -0.05 {
                        normal = face;
                    }
                    return Seen::Face {
                        at: from + ray * ((t - 0.02).max(0.0) * self.block),
                        normal,
                        colour: colour_of(block),
                        away: t * self.block,
                    };
                }
            }
            if tx <= ty && tx <= tz {
                (t, face) = (tx, Vec3::X * -step.x as f32);
                cell.x += step.x;
                tx += dx;
            } else if ty <= tz {
                (t, face) = (ty, Vec3::Y * -step.y as f32);
                cell.y += step.y;
                ty += dy;
            } else {
                (t, face) = (tz, Vec3::Z * -step.z as f32);
                cell.z += step.z;
                tz += dz;
            }
        }
    }

    /// The length of a block's edge.
    pub fn block(&self) -> f32 {
        self.block
    }

    /// Share of blocks that light does not pass, for the log.
    pub fn filled(&self) -> f32 {
        let full = self.blocks.iter().filter(|b| **b != 0).count();
        full as f32 / self.blocks.len().max(1) as f32
    }
}

fn sign(v: f32) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// A repeatable number in 0..1 for a place.
fn chance(p: IVec3) -> f32 {
    let mut h = (p.x as u32).wrapping_mul(0x9E37_79B1)
        ^ (p.y as u32).wrapping_mul(0x85EB_CA77)
        ^ (p.z as u32).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1_u32 << 24) as f32
}

/// Places over the triangles of a mesh, no two much nearer than `apart`.
/// `colour` gives that of a corner.
pub fn specks(
    corners: &[[f32; 3]],
    triangles: impl Iterator<Item = [usize; 3]>,
    colour: impl Fn(usize) -> Vec3,
    apart: f32,
) -> Vec<Speck> {
    let mut taken = std::collections::BTreeSet::new();
    let mut found = Vec::new();
    for t in triangles {
        let Some([a, b, c]) = t
            .map(|i| corners.get(i).copied().map(Vec3::from))
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .and_then(|v| <[Vec3; 3]>::try_from(v).ok())
        else {
            continue;
        };
        let normal = (b - a).cross(c - a).normalize_or_zero();
        if normal == Vec3::ZERO {
            continue;
        }
        let colours = t.map(&colour);
        let long = (b - a).length().max((c - a).length()).max((c - b).length());
        let n = ((long / apart).ceil() as usize).clamp(1, 400);
        for i in 0..=n {
            for j in 0..=n - i {
                let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                let w = 1.0 - u - v;
                let at = a * w + b * u + c * v;
                let side = normal.abs().max_position() as i32
                    + if normal.element_sum() > 0.0 { 3 } else { 0 };
                let cell = (at / apart).round().as_ivec3();
                if taken.insert((cell.to_array(), side)) {
                    found.push(Speck {
                        at,
                        normal,
                        colour: colours[0] * w + colours[1] * u + colours[2] * v,
                    });
                }
            }
        }
    }
    found
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const GRASS: Vec3 = Vec3::new(0.07, 0.10, 0.03);

    /// A wall or slab between two corners.
    pub fn slab(stage: &mut Stage, from: Vec3, to: Vec3, colour: Vec3) {
        let middle = (from + to) * 0.5;
        let half = (to - from) * 0.5;
        let n = ((to - from) / (0.5 * stage.block())).ceil().max(Vec3::ONE);
        for i in 0..=n.x as u32 {
            for j in 0..=n.y as u32 {
                for k in 0..=n.z as u32 {
                    let at = from + (to - from) * UVec3::new(i, j, k).as_vec3() / n;
                    let off = (at - middle) / half.max(Vec3::splat(1e-3));
                    let axis = off.abs().max_position();
                    let mut normal = Vec3::ZERO;
                    normal[axis] = off[axis].signum();
                    stage.put(Speck { at, normal, colour });
                }
            }
        }
    }

    pub fn plain(size: UVec3, block: f32) -> Stage {
        let low = Vec3::new(size.x as f32, 0.0, size.z as f32) * -0.5 * block - Vec3::Y * 2.0;
        Stage::new(low, block, size, |_, _| (0.0, GRASS))
    }

    #[test]
    fn a_block_keeps_its_colour_and_normal() {
        for normal in super::super::dome::directions(60) {
            let colour = Vec3::new(0.7, 0.1, 0.02);
            let block = pack(normal, colour);
            assert!(normal_of(block).dot(normal) > 0.999, "{normal}");
            assert!((colour_of(block) - colour).abs().max_element() < 0.03);
        }
    }

    #[test]
    fn rays_meet_ground_and_walls_and_else_the_sky() {
        let mut stage = plain(UVec3::new(80, 24, 80), 0.5);
        let white = Vec3::splat(0.7);
        slab(
            &mut stage,
            Vec3::new(5.0, 0.0, -4.0),
            Vec3::new(5.4, 3.0, 4.0),
            white,
        );
        let eye = Vec3::new(0.2, 1.6, 0.2);
        let Seen::Face { normal, away, .. } = stage.look(eye, Vec3::X, 100.0) else {
            panic!("no wall");
        };
        assert!(
            normal.x < -0.9 && (away - 4.8).abs() < 0.6,
            "{normal} {away}"
        );
        let down = Vec3::new(0.3, -1.0, 0.0).normalize();
        let Seen::Face { at, colour, .. } = stage.look(eye, down, 100.0) else {
            panic!("no ground");
        };
        assert!(at.y.abs() < 0.3 && colour.y > colour.x, "{at} {colour}");
        assert_eq!(stage.look(eye, Vec3::Y, 100.0), Seen::Open);
        assert_eq!(stage.look(eye, Vec3::X, 3.0), Seen::Open);
        // Over the wall and out.
        let over = Vec3::new(1.0, 0.6, 0.0).normalize();
        assert_eq!(stage.look(eye, over, 1e4), Seen::Open);
    }

    #[test]
    fn what_is_walled_in_is_filled_and_an_open_shed_is_not() {
        let build = |open: bool| {
            let mut stage = plain(UVec3::new(60, 24, 60), 0.5);
            let c = Vec3::splat(0.5);
            let (lo, hi) = (Vec3::new(-3.0, 0.0, -3.0), Vec3::new(3.0, 3.0, 3.0));
            slab(&mut stage, lo, hi.with_x(lo.x), c);
            slab(&mut stage, lo.with_x(hi.x), hi, c);
            slab(&mut stage, lo, hi.with_z(lo.z), c);
            slab(&mut stage, lo.with_y(hi.y), hi, c);
            if !open {
                slab(&mut stage, lo.with_z(hi.z), hi, c);
            }
            stage.shut();
            stage
        };
        let inside = Vec3::new(0.2, 1.5, 0.2);
        assert!(!build(false).is_open(inside));
        assert!(build(true).is_open(inside));
    }

    #[test]
    fn a_mesh_is_covered_without_holes() {
        let corners = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 3.0, 0.0]];
        let found = specks(&corners, [[0, 1, 2]].into_iter(), |_| Vec3::ONE, 0.25);
        assert!((60..260).contains(&found.len()), "{}", found.len());
        for probe in [[1.0, 1.0], [0.1, 2.7], [3.6, 0.1]] {
            let near = found
                .iter()
                .map(|s| s.at.distance(Vec3::new(probe[0], probe[1], 0.0)))
                .fold(f32::MAX, f32::min);
            assert!(near < 0.25, "{near}");
        }
    }

    #[test]
    fn a_crown_lets_some_light_through() {
        let mut stage = plain(UVec3::new(60, 40, 60), 0.5);
        let half = Vec3::new(3.0, 3.0, 3.0);
        stage.crown(Vec3::new(0.0, 6.0, 0.0), half, 0.3, GRASS);
        let hits = (0..100)
            .filter(|i| {
                let at = Vec3::new(
                    -2.0 + 0.4 * (i % 10) as f32,
                    1.0,
                    -2.0 + 0.4 * (i / 10) as f32,
                );
                stage.look(at, Vec3::Y, 50.0) != Seen::Open
            })
            .count();
        assert!((60..=100).contains(&hits), "{hits}");
        assert!(stage.filled() < 0.5);
    }
}
