//! Terrain: the ground, the river, the fields and the forest.
//!
//! Each feature is a small plugin of its own:
//! - `ground`: the whole 64 km heightmap, finer around the village, under scans
//!   blended by cover, slope, the river, wear, season, dryness and snow.
//! - `river`: water whose width, depth and colour follow the river level.
//! - `fields`: furrows that show sowing, growth, harvest and dry soil.
//! - `forest`: trees and bushes.
//! - `grass`: blades near the camera.
//!
//! Where exactly a tree stands, or which field is sown or cut first, is
//! decoration; how much is sown, grown and cut comes from the sim. So does the snow
//! that lies in the woods and the fells; the valley has none in the sim, and is
//! whitened while its temperature is freezing.

pub(crate) use forest::Grove;
pub use forest::standing;
pub(crate) use ground::{Look, hills};
pub(crate) use likeness::likeness;
pub use likeness::{LIKENESS_KM, LIKENESS_SIDE};
pub(crate) use river::sea;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use kepler_sim::valley::{Cover, GRID, SIZE_M, Valley};

mod fields;
mod forest;
mod grass;
mod ground;
mod likeness;
pub(crate) mod river;

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ground::plugin,
            river::plugin,
            fields::plugin,
            forest::plugin,
            grass::plugin,
        ));
    }
}

/// An sRGB colour as the linear value that vertex colours want.
fn srgb(r: f32, g: f32, b: f32) -> Vec3 {
    let c = Color::srgb(r, g, b).to_linear();
    Vec3::new(c.red, c.green, c.blue)
}

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    Vec2::from(a).distance(Vec2::from(b))
}

/// A repeatable number in 0..1 for a pair of integers.
fn hash(x: i32, y: i32, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth value noise in -1..1 with features about `scale` metres across.
fn noise(p: [f32; 2], scale: f32, salt: u32) -> f32 {
    let (x, y) = (p[0] / scale, p[1] / scale);
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (
        smooth(0.0, 1.0, x - x.floor()),
        smooth(0.0, 1.0, y - y.floor()),
    );
    let low = hash(i, j, salt).lerp(hash(i + 1, j, salt), fx);
    let high = hash(i, j + 1, salt).lerp(hash(i + 1, j + 1, salt), fx);
    low.lerp(high, fy) * 2.0 - 1.0
}

/// How much of the sim's cover around a point is forest and how much rock,
/// with the 250 m cells blended and their edges broken up.
fn cover_shares(valley: &Valley, p: [f32; 2]) -> (f32, f32) {
    const CELL: f32 = SIZE_M / (GRID - 1) as f32;
    let warp = |salt| 110.0 * noise(p, 320.0, salt) + 50.0 * noise(p, 90.0, salt + 1);
    let at = [p[0] + warp(11), p[1] + warp(23)].map(|c| (c / CELL).clamp(0.0, (GRID - 1) as f32));
    let (i, j) = (
        (at[0] as usize).min(GRID - 2),
        (at[1] as usize).min(GRID - 2),
    );
    let (fx, fy) = (at[0] - i as f32, at[1] - j as f32);
    let (mut forest, mut rock) = (0.0, 0.0);
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let weight = if dx == 0 { 1.0 - fx } else { fx } * if dy == 0 { 1.0 - fy } else { fy };
        match valley.cover[(j + dy) * GRID + i + dx] {
            Cover::Forest => forest += weight,
            Cover::Rock => rock += weight,
            Cover::Water | Cover::Farmland | Cover::Meadow => {}
        }
    }
    (forest, rock)
}

/// Where the forest is, 0 to 1: the ground is painted and planted by this.
fn woodland(valley: &Valley, p: [f32; 2]) -> f32 {
    let ragged = 0.22 * noise(p, 130.0, 31);
    smooth(0.36, 0.64, cover_shares(valley, p).0 + ragged)
}

/// Vertices and triangles being collected into a mesh with vertex colours.
#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colours: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, at: Vec3, normal: Vec3, colour: Vec3) -> u32 {
        self.positions.push(at.to_array());
        self.normals.push(normal.to_array());
        self.colours.push(colour.extend(1.0).to_array());
        self.positions.len() as u32 - 1
    }

    /// A vertex of the scanned ground, see [`crate::scans::land_weights`].
    fn weighted(&mut self, at: Vec3, normal: Vec3, weights: [f32; 4]) {
        self.vertex(at, normal, Vec3::ZERO);
        if let Some(last) = self.colours.last_mut() {
            *last = weights;
        }
    }

    /// Counter-clockwise seen from the front.
    fn quad(&mut self, [a, b, c, d]: [u32; 4]) {
        self.indices.extend([a, b, c, a, c, d]);
    }

    /// A flat four-cornered face with its own normal.
    fn face(&mut self, corners: [Vec3; 4], colour: Vec3) {
        let normal = (corners[2] - corners[0])
            .cross(corners[3] - corners[1])
            .normalize_or(Vec3::Y);
        let quad = corners.map(|at| self.vertex(at, normal, colour));
        self.quad(quad);
    }

    fn build(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colours)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// The shared look of everything out of doors: rough, coloured by its vertices.
fn matte() -> StandardMaterial {
    StandardMaterial {
        perceptual_roughness: 0.95,
        reflectance: 0.15,
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_bounded_and_smooth() {
        for i in 0..2_000 {
            let p = [i as f32 * 7.3, i as f32 * -3.1];
            let here = noise(p, 100.0, 5);
            assert!((-1.0..=1.0).contains(&here));
            assert!((noise([p[0] + 0.1, p[1]], 100.0, 5) - here).abs() < 0.01);
        }
    }
}
