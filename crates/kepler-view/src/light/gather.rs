//! Collects from the shown world what stops light and what gives it: the faces
//! of everything built, crowns, the colours of the ground, lamps. All of it is
//! read off the picture's own things, so that whatever another part of the
//! viewer puts up throws its shade here too.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use bevy::camera::primitives::Aabb;
use bevy::ecs::system::SystemParam;
use bevy::light::NotShadowCaster;
use bevy::math::{Affine3A, UVec3};
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use kepler_sim::Homeland;

use super::probes::{Grid, Lamp};
use super::stage::{Speck, Stage, specks};
use super::{FINENESS, MARGIN};
use crate::bridge::Timeline;
use crate::scans::{Built, Land, Scans, Season};
use crate::space;
use crate::worn::{self, Worn};

/// Metres between the places a mesh is known by.
const APART_M: f32 = 0.25;
/// Milliseconds a frame may spend on looking over meshes it has not seen yet.
const PATIENCE_MS: u128 = 3;
/// Things that are neither built nor this high do not count, nor wider ones:
/// that leaves trees and bushes. Metres.
const TALL_M: f32 = 2.5;
const BROAD_M: f32 = 26.0;
/// Lamps that count at most, the nearest first.
const LAMPS: usize = 24;

/// Mean colours of the building scans, linear, in the order of `scans::Scan`:
/// the sixth level of `building_colour.ktx2`, averaged.
const SCANS: [[f32; 3]; 14] = [
    [0.169, 0.101, 0.046],
    [0.324, 0.213, 0.103],
    [0.244, 0.186, 0.127],
    [0.116, 0.060, 0.030],
    [0.081, 0.057, 0.043],
    [0.174, 0.139, 0.110],
    [0.262, 0.187, 0.109],
    [0.090, 0.080, 0.067],
    [0.283, 0.240, 0.181],
    [0.292, 0.080, 0.024],
    [0.119, 0.097, 0.057],
    [0.081, 0.040, 0.011],
    [0.311, 0.229, 0.100],
    [0.227, 0.133, 0.062],
];
/// Nothing old and weathered sends back more than this.
const WHITEST: f32 = 0.75;

/// The colours of a land's ground as a whole, linear: open ground, the same
/// parched, what is walked on, paving, ploughland.
struct Tones {
    open: Vec3,
    parched: Vec3,
    trodden: Vec3,
    paved: Vec3,
    soil: Vec3,
}

fn tones(land: Homeland) -> Tones {
    let of = |[open, parched, trodden, paved, soil]: [[f32; 3]; 5]| Tones {
        open: open.into(),
        parched: parched.into(),
        trodden: trodden.into(),
        paved: paved.into(),
        soil: soil.into(),
    };
    match land {
        Homeland::Valley => of([
            [0.085, 0.105, 0.034],
            [0.230, 0.180, 0.085],
            [0.190, 0.140, 0.085],
            [0.220, 0.185, 0.135],
            [0.120, 0.095, 0.045],
        ]),
        Homeland::Desert => of([
            [0.330, 0.215, 0.115],
            [0.400, 0.260, 0.135],
            [0.360, 0.240, 0.130],
            [0.330, 0.225, 0.125],
            [0.220, 0.160, 0.075],
        ]),
        Homeland::Woods => of([
            [0.070, 0.080, 0.026],
            [0.170, 0.130, 0.060],
            [0.150, 0.110, 0.065],
            [0.170, 0.125, 0.078],
            [0.110, 0.085, 0.040],
        ]),
        Homeland::Snow => of([
            [0.095, 0.085, 0.042],
            [0.170, 0.130, 0.070],
            [0.160, 0.130, 0.090],
            [0.170, 0.125, 0.078],
            [0.105, 0.080, 0.050],
        ]),
    }
}

/// The colour of the ground where `worn` is so, at this time of the year.
fn ground(tones: &Tones, season: &Season, worn: [f32; 4]) -> Vec3 {
    let edge = |channel: usize| ((worn[channel] - 0.35) / 0.3).clamp(0.0, 1.0);
    let grass = (tones.open * season.tint).lerp(tones.parched, 0.7 * season.dry);
    let bare = grass
        .lerp(tones.soil, 0.6 * edge(worn::FIELD))
        .lerp(tones.trodden, edge(worn::LANE).max(0.8 * edge(worn::YARD)))
        .lerp(tones.paved, edge(worn::COBBLES));
    let wet = bare * (1.0 - 0.35 * season.wet);
    wet.lerp(Vec3::new(0.70, 0.72, 0.76), 0.9 * season.snow)
}

/// Leaves: their colour in a month and how much of a crown they fill.
fn leaves(land: Homeland, month: u8) -> (Vec3, f32) {
    let green = Vec3::new(0.055, 0.085, 0.022);
    let evergreen = matches!(land, Homeland::Woods | Homeland::Snow);
    match (land, month) {
        (Homeland::Desert, _) => (Vec3::new(0.095, 0.110, 0.045), 0.22),
        (_, 5..=9) => (green, 0.34),
        (_, 10) => (Vec3::new(0.190, 0.095, 0.025), 0.28),
        _ if evergreen => (green * 0.8, 0.26),
        (_, 4 | 11) => (Vec3::new(0.110, 0.085, 0.035), 0.16),
        _ => (Vec3::new(0.090, 0.075, 0.055), 0.08),
    }
}

/// The meshes looked over so far, as places on their faces.
#[derive(Default)]
pub(super) struct Known(HashMap<AssetId<Mesh>, Arc<Vec<Speck>>>);

fn look_over(mesh: &Mesh) -> Vec<Speck> {
    let positions = mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(VertexAttributeValues::as_float3);
    let Some(corners) = positions else {
        return Vec::new();
    };
    let layers = match mesh.attribute(Mesh::ATTRIBUTE_UV_1) {
        Some(VertexAttributeValues::Float32x2(v)) => v.as_slice(),
        _ => &[],
    };
    let tints = match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(v)) => v.as_slice(),
        _ => &[],
    };
    let colour = |i: usize| {
        let layer = layers.get(i).map_or(0, |uv| uv[0].round() as usize);
        let scan = SCANS.get(layer).copied().unwrap_or([0.2; 3]);
        let tint = tints
            .get(i)
            .map_or(Vec3::ONE, |t| Vec4::from(*t).truncate());
        (Vec3::from(scan) * tint).min(Vec3::splat(WHITEST))
    };
    let index: Vec<usize> = match mesh.indices() {
        Some(Indices::U32(all)) => all.iter().map(|i| *i as usize).collect(),
        Some(Indices::U16(all)) => all.iter().map(|i| usize::from(*i)).collect(),
        None => (0..corners.len()).collect(),
    };
    let triangles = index.as_chunks::<3>().0;
    specks(corners, triangles.iter().copied(), colour, APART_M)
}

struct Crown {
    centre: Vec3,
    half: Vec3,
}

/// Heights and colours of the ground, every other block of a stage.
struct Floor {
    low: Vec2,
    apart: f32,
    across: usize,
    of: Vec<(f32, Vec3)>,
}

impl Floor {
    fn at(&self, x: f32, z: f32) -> (f32, Vec3) {
        let p = (Vec2::new(x, z) - self.low) / self.apart;
        let p = p.clamp(Vec2::ZERO, Vec2::splat(self.across as f32 - 1.001));
        let (i, j) = (p.x as usize, p.y as usize);
        let (s, t) = (p.x.fract(), p.y.fract());
        let of = |i: usize, j: usize| self.of[j * self.across + i];
        let mix = |a: (f32, Vec3), b: (f32, Vec3), t| (a.0.lerp(b.0, t), a.1.lerp(b.1, t));
        mix(
            mix(of(i, j), of(i + 1, j), s),
            mix(of(i, j + 1), of(i + 1, j + 1), s),
            t,
        )
    }
}

/// Everything a stage is built from, off the frame.
pub(super) struct Plan {
    low: Vec3,
    block: f32,
    size: UVec3,
    floor: Floor,
    things: Vec<(Arc<Vec<Speck>>, Affine3A)>,
    crowns: Vec<Crown>,
    leaves: (Vec3, f32),
}

impl Plan {
    pub fn build(self) -> Stage {
        let ground = |x: f32, z: f32| self.floor.at(x, z);
        let mut stage = Stage::new(self.low, self.block, self.size, ground);
        for (specks, to) in &self.things {
            for speck in specks.iter() {
                stage.put(Speck {
                    at: to.transform_point3(speck.at),
                    normal: to.transform_vector3(speck.normal).normalize_or(Vec3::Y),
                    colour: speck.colour,
                });
            }
        }
        // Before the crowns go in: a thicket is no room.
        stage.shut();
        let (colour, thick) = self.leaves;
        for crown in &self.crowns {
            stage.crown(crown.centre, crown.half, thick, colour);
        }
        stage
    }
}

/// The stage a grid needs: its lowest corner, blocks and their size.
fn room(grid: &Grid) -> (Vec3, f32, UVec3) {
    let block = grid.step / FINENESS;
    let (middle, edges) = grid.bounds();
    let size = (edges / block + 2.0 * MARGIN * Vec3::new(1.0, 0.0, 1.0)).round();
    let half = size * 0.5 * block;
    (
        (middle - half).with_y(middle.y - edges.y * 0.5),
        block,
        size.as_uvec3(),
    )
}

type NotBuilt = (
    With<Mesh3d>,
    Without<MeshMaterial3d<Built>>,
    Without<NotShadowCaster>,
);

#[derive(SystemParam)]
pub(super) struct Gathered<'w, 's> {
    built: Query<'w, 's, (&'static Mesh3d, &'static GlobalTransform), With<MeshMaterial3d<Built>>>,
    grown: Query<'w, 's, (&'static Aabb, &'static GlobalTransform), NotBuilt>,
    lights: Query<
        'w,
        's,
        (
            &'static PointLight,
            &'static GlobalTransform,
            &'static InheritedVisibility,
        ),
    >,
    meshes: Res<'w, Assets<Mesh>>,
    lands: Res<'w, Assets<Land>>,
    scans: Res<'w, Scans>,
    worn: Option<Res<'w, Worn>>,
}

/// The colour of open ground now.
pub(super) fn mean_ground(timeline: &Timeline, standing: &Gathered) -> Vec3 {
    let tones = tones(timeline.world().homeland);
    ground(&tones, &standing.season(), [0.0; 4])
}

fn mix(seed: u64, v: u64) -> u64 {
    let h = (seed ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^ (h >> 29)
}

fn placed(seed: u64, at: Vec3) -> u64 {
    let p = (at * 4.0).round().as_ivec3();
    [p.x, p.y, p.z]
        .into_iter()
        .fold(seed, |h, v| mix(h, v as u32 as u64))
}

impl Gathered<'_, '_> {
    pub fn season(&self) -> Season {
        let land = self.lands.get(&self.scans.land);
        land.map_or(
            Season {
                tint: Vec3::ONE,
                ..default()
            },
            |land| land.extension.season,
        )
    }

    fn crowns(&self, inside: impl Fn(Vec3) -> bool) -> Vec<Crown> {
        // The same tree stands there at every level of detail.
        let mut seen = BTreeSet::new();
        let mut crowns = Vec::new();
        for (bounds, at) in &self.grown {
            let scale = at.scale();
            let half = Vec3::from(bounds.half_extents) * scale;
            let foot = at.translation();
            let is_plant = 2.0 * half.y > TALL_M && 2.0 * half.xz().max_element() < BROAD_M;
            if !is_plant || !inside(foot) {
                continue;
            }
            if !seen.insert((foot.xz() * 4.0).round().as_ivec2().to_array()) {
                continue;
            }
            let high = 2.0 * half.y;
            // Under a tree one can walk; a bush reaches the ground.
            let bare = if high > 4.5 { 0.28 * high } else { 0.0 };
            let middle = at.transform_point(bounds.center.into());
            let top = middle.y + half.y;
            crowns.push(Crown {
                centre: Vec3::new(middle.x, top - 0.5 * (high - bare), middle.z),
                half: Vec3::new(0.88 * half.x, 0.5 * (high - bare), 0.88 * half.z),
            });
        }
        crowns
    }

    /// A number that changes when something is built, felled, lit or snowed on.
    pub fn census(&self, grids: &[Option<Grid>; 2], timeline: &Timeline) -> u64 {
        let near = |at: Vec3| {
            grids.iter().flatten().any(|grid| {
                let (middle, edges) = grid.bounds();
                (at - middle).xz().abs().max_element() < 0.6 * edges.x
            })
        };
        // The order of a query says nothing, so sums.
        let mut sum = 0_u64;
        for (mesh, at) in &self.built {
            if near(at.translation()) {
                let id = match mesh.id() {
                    AssetId::Index { index, .. } => index.to_bits(),
                    AssetId::Uuid { uuid } => uuid.as_u128() as u64,
                };
                sum = sum.wrapping_add(placed(id, at.translation()));
            }
        }
        for crown in self.crowns(near) {
            sum = sum.wrapping_add(placed(3, crown.centre));
        }
        for (light, at, seen) in &self.lights {
            if seen.get() && light.intensity > 0.0 && near(at.translation()) {
                sum = sum.wrapping_add(placed(5, at.translation()));
            }
        }
        let season = self.season();
        let look = [
            season.dry,
            season.snow,
            season.wet,
            season.tint.x,
            season.tint.y,
        ]
        .map(|v| (v * 8.0).round() as u64);
        let worn = self.worn.as_ref().map_or(0, |w| u64::from(w.revision));
        look.into_iter()
            .chain([worn, u64::from(timeline.date().month)])
            .fold(sum, mix)
    }

    /// What the stage of a grid is made of. `None` while meshes are still being
    /// looked over, some each frame unless `all` are wanted now.
    pub fn plan(
        &self,
        grid: &Grid,
        timeline: &Timeline,
        known: &mut Known,
        all: bool,
    ) -> Option<Plan> {
        let started = std::time::Instant::now();
        let (low, block, size) = room(grid);
        let high = low + size.as_vec3() * block;
        let touches =
            |at: Vec3, reach: f32| (at + reach).cmpge(low).all() && (at - reach).cmple(high).all();
        let mut things = Vec::new();
        for (mesh, at) in &self.built {
            // Merged rows of houses reach far; their places sort themselves out.
            if !touches(at.translation(), 60.0) {
                continue;
            }
            let id = mesh.id();
            let specks = match known.0.get(&id) {
                Some(specks) => specks.clone(),
                None if !all && started.elapsed().as_millis() > PATIENCE_MS => return None,
                None => {
                    let Some(shape) = self.meshes.get(id) else {
                        continue;
                    };
                    let specks = Arc::new(look_over(shape));
                    known.0.insert(id, specks.clone());
                    specks
                }
            };
            things.push((specks, at.affine()));
        }
        let land = timeline.world().homeland;
        let (tones, season, valley) = (tones(land), self.season(), timeline.valley());
        let apart = 2.0 * block;
        let across = size.x.max(size.z) as usize / 2 + 3;
        let corner = low.xz() - apart;
        let of = (0..across * across)
            .map(|i| {
                let at = corner + Vec2::new((i % across) as f32, (i / across) as f32) * apart;
                let at = Vec3::new(at.x, 0.0, at.y);
                let worn = self.worn.as_ref();
                let worn = worn.map_or([0.0; 4], |w| w.at(space::to_valley(valley, at)));
                (space::height(valley, at), ground(&tones, &season, worn))
            })
            .collect();
        Some(Plan {
            low,
            block,
            size,
            floor: Floor {
                low: corner,
                apart,
                across,
                of,
            },
            things,
            crowns: self.crowns(|at| touches(at, 12.0)),
            leaves: leaves(land, timeline.date().month),
        })
    }

    /// The lamps and lit windows near a grid.
    pub fn lamps(&self, grid: &Grid) -> Vec<Lamp> {
        let (middle, edges) = grid.bounds();
        let mut lamps: Vec<Lamp> = self
            .lights
            .iter()
            .filter(|(light, _, seen)| seen.get() && light.intensity > 0.0)
            .map(|(light, at, _)| {
                let colour = light.color.to_linear();
                let candela = light.intensity / (4.0 * std::f32::consts::PI);
                Lamp {
                    at: at.translation(),
                    candela: Vec3::new(colour.red, colour.green, colour.blue) * candela,
                    reach: light.range,
                }
            })
            .filter(|lamp| (lamp.at - middle).xz().abs().max_element() < 0.5 * edges.x + lamp.reach)
            .collect();
        let away = |lamp: &Lamp| lamp.at.distance_squared(middle);
        lamps.sort_by(|a, b| away(a).total_cmp(&away(b)));
        lamps.truncate(LAMPS);
        lamps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_house_of_every_land_is_shut_and_its_colours_are_sensible() {
        for land in Homeland::ALL {
            let ways = crate::settlement::ways(land);
            let shape = crate::settlement::plan::Shape::of(3, Some(1));
            let house = (ways.house)(shape);
            let specks = look_over(&house.near.mesh());
            assert!(specks.len() > 500, "{land}: {}", specks.len());
            let low = Vec3::new(-16.0, -2.0, -16.0);
            let size = UVec3::new(67, 35, 67);
            let mut stage = Stage::new(low, 0.48, size, |_, _| (0.0, Vec3::splat(0.1)));
            for speck in &specks {
                assert!(speck.colour.max_element() <= WHITEST);
                stage.put(*speck);
            }
            stage.shut();
            let inside = Vec3::new(0.1, 1.3, 0.1);
            println!(
                "{land}: {} places, shut: {}",
                specks.len(),
                !stage.is_open(inside)
            );
            assert!(!stage.is_open(inside), "{land}");
        }
    }

    #[test]
    fn ground_takes_the_colour_of_what_it_is() {
        let tones = tones(Homeland::Valley);
        let plain = Season {
            tint: Vec3::ONE,
            ..default()
        };
        let grass = ground(&tones, &plain, [0.0; 4]);
        assert!(grass.y > grass.x && grass.y > grass.z);
        let lane = ground(&tones, &plain, [1.0, 0.0, 0.0, 0.0]);
        assert!(lane.x > lane.y);
        let snowed = Season { snow: 1.0, ..plain };
        assert!(ground(&tones, &snowed, [0.0; 4]).min_element() > 0.6);
        let wet = Season { wet: 1.0, ..plain };
        assert!(ground(&tones, &wet, [0.0; 4]).y < 0.8 * grass.y);
    }

    #[test]
    fn crowns_are_thickest_in_summer() {
        let thick = |month| leaves(Homeland::Valley, month).1;
        assert!(thick(6) > thick(10) && thick(10) > thick(1));
        assert!(leaves(Homeland::Snow, 1).1 > thick(1));
    }
}
