//! Puts the plants into the world without an entity for each of them: the far
//! pictures of a square kilometre are one mesh, and the grown levels of detail
//! stand only near the eye, brought and taken away in small cells.

use std::collections::HashMap;

use bevy::camera::primitives::Aabb;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::impostor::Frame;
use super::material::Greenery;
use super::tree::{LODS, VARIANTS, Variant};
use super::{CHANGES_M, Planted, Tree, range};
use super::{impostor, tree};
use crate::camera::MainCamera;
use crate::space;

/// Side of a square of far pictures drawn as one mesh, metres.
const TILE_M: f32 = 1_000.0;
/// Side of a cell of grown plants, metres.
const CELL_M: f32 = 80.0;
/// Cells come this much before they can be seen and go this much later, metres.
const EARLY_M: f32 = 30.0;
const LATE_M: f32 = 90.0;
/// Entities brought per frame after the first fill, at least one cell.
const PER_FRAME: usize = 400;

/// One plant ready to be drawn.
#[derive(Clone, Copy, Debug)]
pub(super) struct Plant {
    pub variant: Variant,
    pub transform: Transform,
}

type Cell = (i32, i32);

#[derive(Resource)]
pub(super) struct Woods {
    /// Meshes of each variant, nearest level first, without the picture.
    levels: Vec<Vec<Handle<Mesh>>>,
    cells: HashMap<Cell, Vec<Plant>>,
    standing: HashMap<(Cell, usize), Vec<Entity>>,
    filled: bool,
}

fn cell_of(at: Vec3, size: f32) -> Cell {
    ((at.x / size).floor() as i32, (at.z / size).floor() as i32)
}

fn sorted(plants: &[Plant], size: f32) -> HashMap<Cell, Vec<Plant>> {
    let mut cells: HashMap<Cell, Vec<Plant>> = HashMap::new();
    for plant in plants {
        let cell = cell_of(plant.transform.translation, size);
        cells.entry(cell).or_default().push(*plant);
    }
    cells
}

/// How far a level of detail is seen, metres.
fn reach(lod: usize) -> f32 {
    CHANGES_M[lod].0 + CHANGES_M[lod].1
}

/// Metres from the eye to the nearest plant a cell could hold.
fn gap(eye: Vec3, cell: Cell, plants: &[Plant]) -> f32 {
    let low = Vec2::new(cell.0 as f32, cell.1 as f32) * CELL_M;
    let at = Vec2::new(eye.x, eye.z);
    let flat = (low - at).max(at - low - CELL_M).max(Vec2::ZERO);
    let top = plants
        .iter()
        .map(|p| p.transform.translation.y)
        .fold(f32::MIN, f32::max);
    flat.length().hypot((eye.y - top).max(0.0))
}

impl Woods {
    pub fn new(plants: &[Plant], skeletons: &[tree::Skeleton], meshes: &mut Assets<Mesh>) -> Self {
        let levels = VARIANTS
            .into_iter()
            .map(|v| {
                let grown = &skeletons[v as usize];
                (0..levels_of(v))
                    .map(|lod| meshes.add(tree::mesh(grown, lod).build()))
                    .collect()
            })
            .collect();
        Self {
            levels,
            cells: sorted(plants, CELL_M),
            standing: HashMap::new(),
            filled: false,
        }
    }

    /// What must be standing for an eye here, nearest first.
    fn wanted(&self, eye: Vec3, beyond: f32) -> Vec<(Cell, usize)> {
        let mut out: Vec<(f32, (Cell, usize))> = self
            .cells
            .iter()
            .flat_map(|(&cell, plants)| {
                let away = gap(eye, cell, plants);
                (0..LODS)
                    .filter(move |&lod| away < reach(lod) + beyond)
                    .map(move |lod| (away, (cell, lod)))
            })
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out.into_iter().map(|w| w.1).collect()
    }
}

/// Grown levels of detail a variant has. Stumps are too small for the last.
pub(super) fn levels_of(variant: Variant) -> usize {
    if impostor::layer_of(variant).is_some() {
        LODS
    } else {
        2
    }
}

/// Bring the plants that came near and take away those left behind.
pub(super) fn stream(
    mut commands: Commands,
    camera: Single<&Transform, With<MainCamera>>,
    planted: Res<Planted>,
    mut woods: ResMut<Woods>,
) {
    let eye = camera.translation;
    let woods = &mut *woods;
    let cells = &woods.cells;
    woods.standing.retain(|(cell, lod), entities| {
        let stays = gap(eye, *cell, &cells[cell]) < reach(*lod) + LATE_M;
        if !stays {
            for entity in entities.drain(..) {
                commands.entity(entity).despawn();
            }
        }
        stays
    });
    let mut left = if woods.filled { PER_FRAME } else { usize::MAX };
    woods.filled = true;
    for (cell, lod) in woods.wanted(eye, EARLY_M) {
        if left == 0 {
            break;
        }
        if woods.standing.contains_key(&(cell, lod)) {
            continue;
        }
        let entities: Vec<_> = woods.cells[&cell]
            .iter()
            .filter_map(|plant| {
                let mesh = woods.levels[plant.variant as usize].get(lod)?;
                let entity = commands.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(planted.0.clone()),
                    plant.transform,
                    range(lod),
                ));
                Some(entity.id())
            })
            .collect();
        left = left.saturating_sub(entities.len());
        woods.standing.insert((cell, lod), entities);
    }
}

/// The far pictures of all plants, a tile at a time. They are always there; the
/// shader folds away those whose grown plant is near enough to be seen.
pub(super) fn pictures(
    plants: &[Plant],
    skeletons: &[tree::Skeleton],
    frames: &[Frame],
) -> Vec<(Mesh, Aabb, Transform)> {
    sorted(plants, TILE_M)
        .into_iter()
        .filter_map(|(cell, plants)| {
            let origin = Vec3::new(cell.0 as f32, 0.0, cell.1 as f32) * TILE_M;
            let mut tile = tree::Wood::default();
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for plant in &plants {
                let v = plant.variant as usize;
                let root = plant.transform.translation - origin;
                let scale = plant.transform.scale;
                if let Some(reach) = impostor::picture_at(
                    &mut tile,
                    &skeletons[v],
                    plant.variant,
                    frames[v],
                    root,
                    scale,
                ) {
                    low = low.min(root - reach);
                    high = high.max(root + Vec3::Y * 2.0 * reach + reach);
                }
            }
            (!tile.positions.is_empty()).then(|| {
                let bounds = Aabb::from_min_max(low, high);
                (tile.build(), bounds, Transform::from_translation(origin))
            })
        })
        .collect()
}

pub(super) fn spawn_pictures(
    commands: &mut Commands,
    tiles: Vec<(Mesh, Aabb, Transform)>,
    meshes: &mut Assets<Mesh>,
    material: &Handle<Greenery>,
) {
    for (mesh, bounds, transform) in tiles {
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            transform,
            bounds,
            NotShadowCaster,
        ));
    }
}

/// Where and how a tree stands.
pub(super) fn placed(valley: &kepler_sim::valley::Valley, tree: &Tree) -> Plant {
    // No two quite alike.
    let cell = (tree.at[0] as i32, tree.at[1] as i32);
    let wide = 0.92 + 0.24 * super::hash(cell.0, cell.1, 98);
    let at = space::ground(valley, tree.at) - Vec3::Y * 0.05;
    Plant {
        variant: tree.variant,
        transform: Transform::from_translation(at)
            .with_rotation(Quat::from_rotation_y(tree.turn))
            .with_scale(Vec3::new(wide, 1.0, wide) * tree.size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::valley::Valley;

    #[test]
    fn every_level_stands_wherever_it_can_be_seen() {
        let valley = Valley::generate(7);
        let plants: Vec<_> = super::super::plant(&valley)
            .iter()
            .map(|t| placed(&valley, t))
            .collect();
        let skeletons: Vec<_> = VARIANTS.into_iter().map(tree::grow).collect();
        let woods = Woods::new(&plants, &skeletons, &mut Assets::default());
        let mut most = 0;
        for eye in [
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(1_900.0, 40.0, 2_000.0),
            Vec3::new(-300.0, 400.0, 500.0),
        ] {
            let wanted = woods.wanted(eye, 0.0);
            for plant in &plants {
                let away = plant.transform.translation.distance(eye);
                for lod in (0..levels_of(plant.variant)).filter(|&l| away < reach(l)) {
                    let cell = cell_of(plant.transform.translation, CELL_M);
                    assert!(wanted.contains(&(cell, lod)), "{away} m, level {lod}");
                }
            }
            let entities: usize = wanted.iter().map(|(c, _)| woods.cells[c].len()).sum();
            most = most.max(entities);
        }
        let (_, frames) = impostor::bake(&skeletons);
        let tiles = pictures(&plants, &skeletons, &frames).len();
        println!(
            "{} plants: at most {most} entities, {tiles} tiles",
            plants.len()
        );
        assert!(most < 12_000 && tiles < 200);
        // From high above only the pictures are left.
        assert!(
            woods
                .wanted(Vec3::new(0.0, 3_000.0, 0.0), LATE_M)
                .is_empty()
        );
    }
}
