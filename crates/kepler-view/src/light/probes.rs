//! Light that does not come straight from the sun, at the corners of a grid: from
//! the sky, off the ground and off walls, as six sides of a cube. Worked out
//! with rays through a [`Stage`]; pure, and the same for the same input.
//!
//! No light through walls: a side of a probe serves the faces that look that
//! way within a step of it. If the next such face is beyond a wall, that side
//! is worked out over there and not where the probe stands, see [`seat`].

use std::f32::consts::PI;

use bevy::math::{UVec3, Vec3};

use super::dome::{Dome, directions};
use super::stage::{Seen, Stage};

/// The sides: towards -x, +x, -y, +y, -z, +z.
pub const SIDES: [Vec3; 6] = [
    Vec3::NEG_X,
    Vec3::X,
    Vec3::NEG_Y,
    Vec3::Y,
    Vec3::NEG_Z,
    Vec3::Z,
];
/// Rays of a probe, all round.
pub const RAYS: usize = 96;
/// And of one in the open air, where only a bird would ask it.
const RAYS_ALOFT: usize = 24;
/// How far a ray looks for something in its way, in steps of the grid.
const LOOKS: f32 = 48.0;
/// How far from a probe its faces are looked for, in steps of the grid.
const SERVES: f32 = 1.3;

/// Light received over pi, by the way a face looks: cd/m2.
pub type Cube = [Vec3; 6];

/// Where the probes stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The first probe.
    pub low: Vec3,
    pub step: f32,
    pub size: UVec3,
}

impl Grid {
    /// About a place on the ground. It moves in whole strides of some steps, so
    /// that the same place is lit the same however one came there.
    pub fn about(focus: Vec3, step: f32, size: UVec3, below: f32) -> Self {
        const STRIDE: f32 = 6.0;
        let stride = STRIDE * step;
        let flat = ((focus / stride).round() * stride).with_y(0.0);
        let floor = ((focus.y - below) / step).round() * step;
        let half = Vec3::new(size.x as f32, 0.0, size.z as f32) * 0.5 * step;
        Self {
            low: flat - half + Vec3::new(0.5 * step, floor, 0.5 * step),
            step,
            size,
        }
    }

    pub fn len(&self) -> usize {
        (self.size.x * self.size.y * self.size.z) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn at(&self, i: usize) -> Vec3 {
        let (i, nx, ny) = (i as u32, self.size.x, self.size.y);
        let cell = UVec3::new(i % nx, i / nx % ny, i / (nx * ny));
        self.low + cell.as_vec3() * self.step
    }

    /// Middle and edges of the box the probes fill, half a step beyond them.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let edges = self.size.as_vec3() * self.step;
        (self.low - 0.5 * self.step + 0.5 * edges, edges)
    }

    pub fn holds(&self, at: Vec3) -> bool {
        let (middle, edges) = self.bounds();
        (at - middle).abs().cmple(edges * 0.5).all()
    }
}

/// A lamp or a lit window: its light goes evenly all round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub at: Vec3,
    pub candela: Vec3,
    pub reach: f32,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub grid: Grid,
    pub cubes: Vec<Cube>,
}

impl Field {
    /// The light a face receives, over pi, as the shader reads it.
    pub fn at(&self, at: Vec3, normal: Vec3) -> Vec3 {
        let most = self.grid.size.as_vec3() - 1.0;
        let p = ((at - self.grid.low) / self.grid.step).clamp(Vec3::ZERO, most);
        let cell = p.floor().min((most - 1.0).max(Vec3::ZERO));
        let part = p - cell;
        let cell = cell.as_uvec3();
        let mut sum = Vec3::ZERO;
        for corner in 0..8_u32 {
            let off = UVec3::new(corner & 1, corner >> 1 & 1, corner >> 2);
            let near = (cell + off).min(self.grid.size - 1);
            let w = Vec3::ONE - (part - off.as_vec3()).abs();
            let i = (near.z * self.grid.size.y + near.y) * self.grid.size.x + near.x;
            sum += facing(&self.cubes[i as usize], normal) * (w.x * w.y * w.z).max(0.0);
        }
        sum
    }
}

/// What a face that looks along `normal` receives out of a cube.
pub fn facing(cube: &Cube, normal: Vec3) -> Vec3 {
    let share = normal * normal;
    let side = |axis: usize| cube[2 * axis + usize::from(normal[axis] >= 0.0)];
    side(0) * share.x + side(1) * share.y + side(2) * share.z
}

/// All that lights the stage.
pub struct Scene<'a> {
    pub stage: &'a Stage,
    pub dome: &'a Dome,
    pub lamps: &'a [Lamp],
    /// The ground where the stage ends.
    pub beyond: Vec3,
    /// The light of the round before, for light that bounces again.
    pub before: Option<&'a Field>,
    /// The light over open ground, for the first round.
    pub open: &'a Cube,
}

/// Where a side of a probe is worked out. `None` if it is in the middle of
/// something, and nobody ever sees a face that would ask it.
pub fn seat(stage: &Stage, at: Vec3, side: Vec3, step: f32) -> Option<Vec3> {
    let serves = SERVES * step;
    let block = stage.block();
    // On along a way: through what is there and out on its far face.
    let out = |way: Vec3, from: f32| {
        let mut far = from;
        while far <= serves {
            if stage.is_open(at + way * far) {
                return Some(far);
            }
            far += 0.5 * block;
        }
        None
    };
    if !stage.is_open(at) {
        // In the corner of a roof the wall beneath it asks, in the ground one
        // that stands on it; hardly ever one above a roof.
        let ways = [Vec3::ZERO, Vec3::NEG_Y, Vec3::Y].map(|off| side + off);
        let found = ways.into_iter().find_map(|way| Some((way, out(way, 0.0)?)));
        return found.map(|(way, far)| at + way * (far + 0.25 * block));
    }
    let Seen::Face { away, .. } = stage.look(at, side, serves) else {
        return Some(at);
    };
    let behind = match stage.look(at, -side, serves) {
        Seen::Face { away, .. } => away,
        Seen::Open => serves,
    };
    match out(side, away + 0.5 * block) {
        Some(far) if far < behind => Some(at + side * (far + 0.25 * block)),
        _ => Some(at),
    }
}

impl Scene<'_> {
    /// Light that comes back off a face, cd/m2.
    fn shine(&self, at: Vec3, normal: Vec3, colour: Vec3) -> Vec3 {
        let mut light = match self.before {
            Some(field) if field.grid.holds(at) => {
                field.at(at + normal * 0.35 * field.grid.step, normal)
            }
            // In a first round half of the sky is taken to be hidden.
            _ => facing(self.open, normal) * 0.6,
        };
        for body in &self.dome.direct {
            let falls = normal.dot(body.towards);
            if falls > 0.0 && self.stage.look(at, body.towards, 400.0) == Seen::Open {
                light += body.lux * (falls / PI);
            }
        }
        for lamp in self.lamps {
            let way = lamp.at - at;
            let far = way.length();
            let falls = normal.dot(way) / far.max(0.1);
            if far > lamp.reach || falls <= 0.0 {
                continue;
            }
            // Up to just before it: a lamp hangs in its lantern.
            let clear = (far - 1.5 * self.stage.block()).max(0.0);
            if self.stage.look(at, way / far.max(0.1), clear) == Seen::Open {
                light += lamp.candela * (falls / (far * far).max(0.5) / PI);
            }
        }
        light * colour
    }

    fn along(&self, from: Vec3, ray: Vec3, reach: f32) -> Vec3 {
        match self.stage.look(from, ray, reach) {
            Seen::Open if ray.y >= 0.0 => self.dome.towards(ray),
            Seen::Open => self.beyond,
            Seen::Face {
                at, normal, colour, ..
            } if colour != Vec3::ZERO => self.shine(at, normal, colour),
            Seen::Face { .. } => Vec3::ZERO,
        }
    }

    /// The cube of the probe that stands here; sides in the middle of things
    /// are `None`.
    fn cube(&self, at: Vec3, step: f32, rays: &[Vec3]) -> [Option<Vec3>; 6] {
        let seats = SIDES.map(|side| seat(self.stage, at, side, step));
        let reach = LOOKS * step;
        // Most sides are worked out from the probe itself and share its rays.
        let own: Vec<Vec3> = if seats.contains(&Some(at)) {
            rays.iter().map(|r| self.along(at, *r, reach)).collect()
        } else {
            Vec::new()
        };
        std::array::from_fn(|k| {
            let from = seats[k]?;
            let (mut sum, mut weight) = (Vec3::ZERO, 0.0);
            for (i, ray) in rays.iter().enumerate() {
                let falls = ray.dot(SIDES[k]);
                if falls <= 0.0 {
                    continue;
                }
                let light = if from == at {
                    own[i]
                } else {
                    self.along(from, *ray, reach)
                };
                sum += light * falls;
                weight += falls;
            }
            Some(sum / weight.max(1e-6))
        })
    }

    /// The probes of one slice of the grid, from `z` on, `deep` of them.
    pub fn slice(&self, grid: Grid, z: u32, deep: u32) -> Vec<[Option<Vec3>; 6]> {
        let rays: Vec<Vec3> = directions(RAYS).collect();
        let few: Vec<Vec3> = directions(RAYS_ALOFT).collect();
        let layer = (grid.size.x * grid.size.y) as usize;
        let from = z as usize * layer;
        let to = ((z + deep) as usize * layer).min(grid.len());
        (from..to)
            .map(|i| {
                let at = grid.at(i);
                let asked = self.stage.is_near(at, SERVES * grid.step);
                self.cube(at, grid.step, if asked { &rays } else { &few })
            })
            .collect()
    }
}

/// Give the sides in the middle of things the light of those next to them, so
/// that nothing dark is mixed in at an edge.
pub fn close(grid: Grid, found: Vec<[Option<Vec3>; 6]>) -> Field {
    let size = grid.size.as_ivec3();
    let index = |p: bevy::math::IVec3| {
        let inside = p.cmpge(bevy::math::IVec3::ZERO).all() && p.cmplt(size).all();
        inside.then_some(((p.z * size.y + p.y) * size.x + p.x) as usize)
    };
    let mut found = found;
    for _ in 0..2 {
        let old = found.clone();
        for (i, cube) in found.iter_mut().enumerate() {
            if cube.iter().all(Option::is_some) {
                continue;
            }
            let at = i as i32;
            let here =
                bevy::math::IVec3::new(at % size.x, at / size.x % size.y, at / (size.x * size.y));
            for (k, side) in cube.iter_mut().enumerate() {
                if side.is_some() {
                    continue;
                }
                let near = SIDES
                    .iter()
                    .filter_map(|step| old[index(here + step.as_ivec3())?][k]);
                let (sum, n) = near.fold((Vec3::ZERO, 0), |(sum, n), v| (sum + v, n + 1));
                if n > 0 {
                    *side = Some(sum / n as f32);
                }
            }
        }
    }
    Field {
        grid,
        cubes: found
            .into_iter()
            .map(|cube| cube.map(Option::unwrap_or_default))
            .collect(),
    }
}

/// The light over open level ground that sends back `ground` cd/m2.
pub fn open(dome: &Dome, ground: Vec3) -> Cube {
    let rays: Vec<Vec3> = directions(256).collect();
    SIDES.map(|side| {
        let (mut sum, mut weight) = (Vec3::ZERO, 0.0);
        for ray in &rays {
            let falls = ray.dot(side);
            if falls > 0.0 {
                let light = if ray.y >= 0.0 {
                    dome.towards(*ray)
                } else {
                    ground
                };
                sum += light * falls;
                weight += falls;
            }
        }
        sum / weight
    })
}

/// Three colours in 32 bits: nine each and a shared exponent, as graphics cards
/// know it.
fn shared(v: Vec3) -> u32 {
    const MOST: f32 = 65_408.0;
    let v = v.clamp(Vec3::ZERO, Vec3::splat(MOST));
    let high = v.max_element();
    if high <= 0.0 {
        return 0;
    }
    let mut exponent = (high.log2().floor() as i32 + 1).max(-15);
    let scale = |e: i32| (9 - e) as f32;
    if (high * scale(exponent).exp2()).round() >= 512.0 {
        exponent += 1;
    }
    let part = |v: f32| ((v * scale(exponent).exp2()).round() as u32).min(511);
    ((exponent + 15) as u32) << 27 | part(v.z) << 18 | part(v.y) << 9 | part(v.x)
}

/// The texels of the picture Bevy reads: across x, two of y, three of z. Of the
/// two the second is for faces that look towards the negative; so its shader has
/// it, against what its documentation says.
pub fn texels(field: &Field) -> Vec<u8> {
    let size = field.grid.size;
    let mut texels = vec![0_u8; field.cubes.len() * 6 * 4];
    for (i, cube) in field.cubes.iter().enumerate() {
        let i = i as u32;
        let (x, y, z) = (i % size.x, i / size.x % size.y, i / (size.x * size.y));
        for (k, light) in cube.iter().enumerate() {
            let k = k as u32;
            let row = y + (1 - (k & 1)) * size.y;
            let slab = z + (k / 2) * size.z;
            let at = ((slab * 2 * size.y + row) * size.x + x) as usize * 4;
            texels[at..at + 4].copy_from_slice(&shared(*light).to_le_bytes());
        }
    }
    texels
}

#[cfg(test)]
mod tests {
    use super::super::dome::{Shine, at_height};
    use super::super::stage::tests::{plain, slab};
    use super::*;

    const GRASS: Vec3 = Vec3::new(0.07, 0.10, 0.03);
    const WHITE: Vec3 = Vec3::splat(0.72);

    fn noon(height: f32) -> Dome {
        let sun = Shine {
            towards: at_height(height),
            lux: Vec3::splat(130_000.0),
        };
        Dome::new(&[sun], Vec3::ZERO)
    }

    /// Solve a small grid about the origin, in some rounds.
    fn solve(stage: &Stage, dome: &Dome, lamps: &[Lamp], step: f32, rounds: usize) -> Field {
        let size = UVec3::new(14, 6, 14);
        let low = Vec3::new(-6.5, 0.4, -6.5) * Vec3::new(step, 1.0, step);
        let grid = Grid { low, step, size };
        let beyond = dome.ground(GRASS);
        let sky = open(dome, beyond);
        let mut field = None;
        for _ in 0..rounds {
            let scene = Scene {
                stage,
                dome,
                lamps,
                beyond,
                before: field.as_ref(),
                open: &sky,
            };
            let found = scene.slice(grid, 0, size.z);
            field = Some(close(grid, found));
        }
        field.expect("a round")
    }

    /// What a place on a face receives, by many rays from there.
    fn received(stage: &Stage, dome: &Dome, field: &Field, at: Vec3, normal: Vec3) -> Vec3 {
        let beyond = dome.ground(GRASS);
        let scene = Scene {
            stage,
            dome,
            lamps: &[],
            beyond,
            before: Some(field),
            open: &open(dome, beyond),
        };
        let mut from = at;
        while !stage.is_open(from) {
            from += normal * 0.1;
        }
        let (mut sum, mut weight) = (Vec3::ZERO, 0.0);
        for ray in directions(800) {
            let falls = ray.dot(normal);
            if falls > 0.0 {
                sum += scene.along(from, ray, 60.0) * falls;
                weight += falls;
            }
        }
        sum / weight
    }

    fn bright(v: Vec3) -> f32 {
        v.dot(Vec3::new(0.2126, 0.7152, 0.0722))
    }

    #[test]
    fn the_grid_stands_about_the_focus_and_moves_in_strides() {
        let size = UVec3::new(64, 14, 64);
        let here = Grid::about(Vec3::new(3.0, 0.0, -2.0), 1.2, size, 2.4);
        let near = Grid::about(Vec3::new(3.3, 0.1, -2.2), 1.2, size, 2.4);
        assert_eq!(here, near);
        assert!(here.holds(Vec3::new(3.0, 1.0, -2.0)));
        let (middle, edges) = here.bounds();
        assert!((middle - Vec3::new(3.0, middle.y, -2.0)).length() < 6.0);
        assert!((edges.x - 76.8).abs() < 1e-3);
        assert!(here.low.y < 0.0 && here.at(here.len() - 1).y > 12.0);
        // Never more than a stride off, wherever one goes.
        for i in 0..200 {
            let focus = Vec3::new(i as f32 * 3.7, 0.0, i as f32 * -1.9);
            let (middle, _) = Grid::about(focus, 1.2, size, 2.4).bounds();
            assert!((middle - focus).with_y(0.0).abs().max_element() <= 3.7);
        }
    }

    #[test]
    fn open_ground_sees_the_whole_sky() {
        let stage = plain(UVec3::new(64, 24, 64), 0.5);
        let dome = noon(50.0);
        let field = solve(&stage, &dome, &[], 1.2, 2);
        let up = field.at(Vec3::new(0.3, 0.6, 0.2), Vec3::Y);
        assert!(
            (bright(up) / bright(dome.level()) - 1.0).abs() < 0.06,
            "{up}"
        );
        // From below comes the green of the lit grass.
        let down = field.at(Vec3::new(0.3, 1.5, 0.2), Vec3::NEG_Y);
        assert!(down.y > down.x && down.y > 2.0 * down.z, "{down}");
    }

    #[test]
    fn no_light_comes_through_a_wall() {
        // A closed yard of thin walls and a roof, open to the north only: its
        // back wall must stay dark inside although the sun lies on its outside.
        let build = |thick: f32| {
            let mut stage = plain(UVec3::new(80, 24, 80), 0.5);
            let (lo, hi) = (Vec3::new(-4.0, 0.0, -5.0), Vec3::new(4.0, 3.0, 2.0));
            slab(&mut stage, lo.with_z(hi.z - thick), hi, WHITE);
            slab(&mut stage, lo, hi.with_x(lo.x + thick), WHITE);
            slab(&mut stage, lo.with_x(hi.x - thick), hi, WHITE);
            slab(&mut stage, lo.with_y(hi.y - thick), hi, WHITE);
            stage.shut();
            stage
        };
        for thick in [0.2, 0.5] {
            let stage = build(thick);
            let dome = noon(50.0);
            let field = solve(&stage, &dome, &[], 1.2, 3);
            for x in [-1.9, -0.4, 0.8, 2.1] {
                for y in [0.9, 1.5, 2.1] {
                    let inside = field.at(Vec3::new(x, y, 1.7), Vec3::NEG_Z);
                    let outside = field.at(Vec3::new(x, y, 2.1), Vec3::Z);
                    let share = bright(inside) / bright(outside);
                    assert!(share < 0.45, "{thick} {x} {y}: {share}");
                    // Against rays from the very place on the wall.
                    let back = Vec3::new(x, y, 1.99 - thick);
                    let truth = received(&stage, &dome, &field, back, Vec3::NEG_Z);
                    let off = bright(inside) / bright(truth);
                    println!("{thick} {x} {y}: {share:.2}, {off:.2} of the truth");
                    assert!((0.5..1.4).contains(&off), "{thick} {x} {y}: {off}");
                    // And the outside is not darkened by what is within.
                    let free = field.at(Vec3::new(0.0, 1.5, 6.0), Vec3::Z);
                    assert!(bright(outside) > 0.8 * bright(free), "{outside} {free}");
                }
            }
        }
    }

    #[test]
    fn a_side_is_worked_out_beyond_the_wall_it_serves() {
        let mut stage = plain(UVec3::new(80, 24, 80), 0.5);
        slab(
            &mut stage,
            Vec3::new(0.0, 0.0, -9.0),
            Vec3::new(0.4, 3.0, 9.0),
            WHITE,
        );
        let west = Vec3::new(-0.6, 1.5, 0.2);
        // Faces to the west are on this side; those to the east beyond the wall.
        assert_eq!(seat(&stage, west, Vec3::NEG_X, 1.2), Some(west));
        assert!(seat(&stage, west, Vec3::X, 1.2).is_some_and(|p| p.x > 0.4));
        assert_eq!(seat(&stage, west, Vec3::Y, 1.2), Some(west));
        // Deep in the ground there is nothing to serve.
        assert_eq!(seat(&stage, Vec3::new(3.0, -1.8, 0.0), Vec3::X, 1.2), None);
    }

    #[test]
    fn a_white_wall_in_the_shade_is_neither_black_nor_as_bright_as_the_sun() {
        // A house whose north side is looked at across grass in the sun.
        let mut stage = plain(UVec3::new(80, 24, 80), 0.5);
        let (lo, hi) = (Vec3::new(-4.0, 0.0, 0.0), Vec3::new(4.0, 4.0, 5.0));
        slab(&mut stage, lo, hi.with_z(0.4), WHITE);
        slab(&mut stage, lo.with_z(4.6), hi, WHITE);
        slab(&mut stage, lo, hi.with_x(-3.6), WHITE);
        slab(&mut stage, lo.with_x(3.6), hi, WHITE);
        slab(&mut stage, lo.with_y(3.6), hi, WHITE);
        stage.shut();
        for height in [25.0, 50.0] {
            let dome = noon(height);
            let field = solve(&stage, &dome, &[], 1.2, 3);
            let wall = WHITE * field.at(Vec3::new(0.0, 1.5, -0.1), Vec3::NEG_Z);
            let grass = dome.ground(GRASS);
            let lit = WHITE * (dome.level() + dome.direct[0].lux * height.to_radians().cos() / PI);
            let (to_grass, to_lit) = (bright(wall) / bright(grass), bright(wall) / bright(lit));
            println!("{height}: against grass {to_grass}, against the lit side {to_lit}");
            assert!((0.25..2.0).contains(&to_grass), "{to_grass}");
            assert!((0.04..0.35).contains(&to_lit), "{to_lit}");
            // Blue of the sky, and warmer low down where the grass shines on it.
            let cool = |v: Vec3| v.z / v.x;
            assert!(cool(field.at(Vec3::new(0.0, 3.0, -0.1), Vec3::NEG_Z)) > 1.1);
        }
    }

    #[test]
    fn a_lamp_lights_the_wall_it_does_not_reach_by_the_ground() {
        let mut stage = plain(UVec3::new(80, 24, 80), 0.5);
        slab(
            &mut stage,
            Vec3::new(3.0, 0.0, -4.0),
            Vec3::new(3.4, 3.0, 4.0),
            WHITE,
        );
        let dome = Dome::new(&[], Vec3::splat(0.5));
        let lamp = Lamp {
            at: Vec3::new(0.0, 3.0, 0.0),
            candela: Vec3::new(7_000.0, 3_500.0, 1_100.0),
            reach: 24.0,
        };
        let dark = solve(&stage, &dome, &[], 1.2, 2);
        let lit = solve(&stage, &dome, &[lamp], 1.2, 2);
        let wall = |f: &Field| f.at(Vec3::new(2.8, 1.5, 0.2), Vec3::NEG_X);
        assert!(bright(wall(&lit)) > 4.0 * bright(wall(&dark)));
        assert!(wall(&lit).x > 2.0 * wall(&lit).z);
        // Nothing of it behind the wall.
        let behind = |f: &Field| bright(f.at(Vec3::new(3.7, 1.2, 0.2), Vec3::X));
        assert!(behind(&lit) < 1.5 * behind(&dark), "{}", behind(&lit));
    }

    #[test]
    fn colours_survive_the_packing() {
        let unpack = |bits: u32| {
            let scale = ((bits >> 27) as f32 - 24.0).exp2();
            Vec3::new(
                (bits & 511) as f32,
                (bits >> 9 & 511) as f32,
                (bits >> 18 & 511) as f32,
            ) * scale
        };
        for v in [
            Vec3::new(0.003, 0.2, 0.1),
            Vec3::new(12_000.0, 9_000.0, 30.0),
            Vec3::new(255.9, 1.0, 511.9),
            Vec3::splat(1.0),
        ] {
            let off = (unpack(shared(v)) - v).abs().max_element() / v.max_element();
            assert!(off < 0.003, "{v} {}", unpack(shared(v)));
        }
        assert_eq!(shared(Vec3::ZERO), 0);
    }

    #[test]
    fn texels_lie_where_bevy_looks_for_them() {
        let grid = Grid {
            low: Vec3::ZERO,
            step: 1.0,
            size: UVec3::new(3, 4, 5),
        };
        let mut cubes = vec![[Vec3::ZERO; 6]; grid.len()];
        let at = (2 * 4 + 1) * 3 + 2; // x 2, y 1, z 2
        cubes[at][3] = Vec3::ONE; // +y
        let texels = texels(&Field { grid, cubes });
        assert_eq!(texels.len(), 3 * 8 * 15 * 4);
        let lit: Vec<usize> = (0..texels.len() / 4)
            .filter(|i| texels[4 * i..4 * i + 4] != [0; 4])
            .collect();
        // Of y the first half, of z the second third.
        assert_eq!(lit, [((2 + 5) * 8 + 1) * 3 + 2]);
    }
}
