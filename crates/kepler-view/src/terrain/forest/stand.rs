//! Puts the plants into the world without an entity for each of them: the far
//! pictures of a square kilometre are one mesh, and the grown levels of detail
//! stand only near the eye, brought and taken away in small cells.

use std::collections::HashMap;

use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use kepler_sim::valley::Valley;

use super::impostor::Picture;
use super::material::Greenery;
use super::tree::{LODS, Variant};
use super::{Planted, Stock, Tree, range};
use super::{impostor, tree};
use crate::bridge::Timeline;
use crate::camera::MainCamera;
use crate::moving::OfLand;
use crate::space;

/// Side of a square of far pictures drawn as one mesh, metres.
const TILE_M: f32 = 1_000.0;
/// Side of a cell of grown plants, metres.
const CELL_M: f32 = 80.0;
/// Cells come this much before they can be seen and go this much later, metres.
const EARLY_M: f32 = 30.0;
const LATE_M: f32 = 90.0;
/// Further than the eye flies in one frame, metres.
const JUMPED_M: f32 = 120.0;
/// Entities brought per frame after the first fill, at least one cell.
const PER_FRAME: usize = 400;
/// Fallen leaves are laid this far from the eye, metres, in so many cells a frame.
const LITTER_M: f32 = 110.0;
const LITTER_CELLS: usize = 3;

/// The square of far pictures an entity draws.
#[derive(Component)]
pub(super) struct Tile(pub (i32, i32));

/// The tile a plant's far picture is in.
pub(super) fn tile_of(at: Vec3) -> (i32, i32) {
    cell_of(at, TILE_M)
}

/// One plant ready to be drawn.
#[derive(Clone, Copy, Debug)]
pub(super) struct Plant {
    pub variant: Variant,
    pub transform: Transform,
}

type Cell = (i32, i32);
/// The far pictures of one tile.
pub(super) type Far = (Cell, Mesh, Aabb, Transform);

#[derive(Resource)]
pub(super) struct Woods {
    /// Meshes of each variant, nearest level first, without the picture, and how
    /// wide it drops its leaves.
    levels: Vec<(Variant, Vec<Handle<Mesh>>, f32)>,
    /// Where the levels give way in this land.
    changes: [(f32, f32); LODS],
    cells: HashMap<Cell, Vec<Plant>>,
    standing: HashMap<(Cell, usize), Vec<Entity>>,
    /// The fallen leaves of a cell, `None` where nothing sheds any.
    littered: HashMap<Cell, Option<Entity>>,
    /// Where the eye was when plants were last brought.
    seen_from: Option<Vec3>,
    /// The visit its plants are of.
    pub(super) of: OfLand,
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

/// All that [`Woods`] needs, before anything is given to the graphics card.
pub(super) struct Seedlings {
    levels: Vec<(Variant, Vec<Mesh>, f32)>,
    cells: HashMap<Cell, Vec<Plant>>,
}

impl Seedlings {
    pub fn of(plants: &[Plant], stock: &Stock) -> Self {
        let grown = stock.variants.iter().zip(&stock.skeletons);
        let levels = grown.map(|(&v, grown)| {
            let of = (0..levels_of(v)).map(|lod| tree::mesh(grown, lod).build());
            (v, of.collect(), grown.litter)
        });
        Self {
            levels: levels.collect(),
            cells: sorted(plants, CELL_M),
        }
    }
}

impl Woods {
    #[cfg(test)]
    pub fn new(
        plants: &[Plant],
        stock: &Stock,
        changes: [(f32, f32); LODS],
        meshes: &mut Assets<Mesh>,
    ) -> Self {
        Self::plant(Seedlings::of(plants, stock), changes, meshes)
    }

    pub fn plant(
        seedlings: Seedlings,
        changes: [(f32, f32); LODS],
        meshes: &mut Assets<Mesh>,
    ) -> Self {
        let levels = seedlings.levels.into_iter();
        let levels = levels.map(|(v, of, litter)| {
            let of = of.into_iter().map(|m| meshes.add(m)).collect();
            (v, of, litter)
        });
        Self {
            levels: levels.collect(),
            changes,
            cells: seedlings.cells,
            standing: HashMap::new(),
            littered: HashMap::new(),
            seen_from: None,
            of: OfLand::default(),
        }
    }

    /// The cell a plant here is streamed with.
    pub fn cell(at: Vec3) -> (i32, i32) {
        cell_of(at, CELL_M)
    }

    /// Put `plants` in place of what grew in one cell; they are brought again
    /// as the eye needs them.
    pub fn regrow(&mut self, commands: &mut Commands, cell: (i32, i32), plants: Vec<Plant>) {
        for lod in 0..LODS {
            for entity in self.standing.remove(&(cell, lod)).into_iter().flatten() {
                commands.entity(entity).despawn();
            }
        }
        if let Some(Some(entity)) = self.littered.remove(&cell) {
            commands.entity(entity).despawn();
        }
        self.cells.insert(cell, plants);
    }

    /// Every plant that grows now.
    #[cfg(test)]
    pub fn plants(&self) -> impl Iterator<Item = &Plant> {
        self.cells.values().flatten()
    }

    /// How far a level of detail is seen, metres.
    fn reach(&self, lod: usize) -> f32 {
        self.changes[lod].0 + self.changes[lod].1
    }

    /// What must be standing for an eye here, nearest first.
    fn wanted(&self, eye: Vec3, beyond: f32) -> Vec<(Cell, usize)> {
        let mut out: Vec<(f32, (Cell, usize))> = self
            .cells
            .iter()
            .flat_map(|(&cell, plants)| {
                let away = gap(eye, cell, plants);
                (0..LODS)
                    .filter(move |&lod| away < self.reach(lod) + beyond)
                    .map(move |lod| (away, (cell, lod)))
            })
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out.into_iter().map(|w| w.1).collect()
    }
}

/// Grown levels of detail a variant has. Small things are too small for the last.
pub(super) fn levels_of(variant: Variant) -> usize {
    if variant.pictured() { LODS } else { 2 }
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
    let changes = woods.changes;
    woods.standing.retain(|(cell, lod), entities| {
        let reach = changes[*lod].0 + changes[*lod].1;
        let stays = gap(eye, *cell, &cells[cell]) < reach + LATE_M;
        if !stays {
            for entity in entities.drain(..) {
                commands.entity(entity).despawn();
            }
        }
        stays
    });
    // An eye that was just set down somewhere else wants everything at once.
    let jumped = woods
        .seen_from
        .is_none_or(|from| from.distance(eye) > JUMPED_M);
    woods.seen_from = Some(eye);
    let mut left = if jumped { usize::MAX } else { PER_FRAME };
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
                let (_, of, _) = woods.levels.iter().find(|l| l.0 == plant.variant)?;
                let mesh = of.get(lod)?;
                let entity = commands.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(planted.0.clone()),
                    plant.transform,
                    range(&woods.changes, lod),
                    woods.of,
                ));
                Some(entity.id())
            })
            .collect();
        left = left.saturating_sub(entities.len());
        woods.standing.insert((cell, lod), entities);
    }
}

/// Lay the leaves that the trees of the nearest cells have dropped on the ground
/// as it lies there, a mesh for each cell; the shader shows them in their season.
pub(super) fn litter(
    mut commands: Commands,
    camera: Single<&Transform, With<MainCamera>>,
    timeline: Res<Timeline>,
    planted: Res<Planted>,
    mut woods: ResMut<Woods>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let eye = camera.translation;
    let woods = &mut *woods;
    let cells = &woods.cells;
    woods.littered.retain(|cell, entity| {
        let stays = gap(eye, *cell, &cells[cell]) < LITTER_M + LATE_M;
        if !stays && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        stays
    });
    let valley = timeline.valley();
    let mut left = LITTER_CELLS;
    for (&cell, plants) in cells {
        if left == 0 {
            break;
        }
        if woods.littered.contains_key(&cell) || gap(eye, cell, plants) > LITTER_M {
            continue;
        }
        let of = |plant: &Plant| {
            let level = woods.levels.iter().find(|l| l.0 == plant.variant);
            level.map_or(0.0, |l| l.2) * plant.transform.scale.x
        };
        let wood = fallen(valley, cell, plants, of);
        let entity = (!wood.0.is_empty()).then(|| {
            left -= 1;
            let range = VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: (LITTER_M - 15.0)..LITTER_M,
                use_aabb: false,
            };
            let parts = (
                Mesh3d(meshes.add(wood.0.build())),
                MeshMaterial3d(planted.0.clone()),
                Transform::from_translation(wood.1),
                range,
                NotShadowCaster,
                woods.of,
            );
            commands.spawn(parts).id()
        });
        woods.littered.insert(cell, entity);
    }
}

/// The scatters of one cell, and where its mesh stands.
fn fallen(
    valley: &Valley,
    cell: Cell,
    plants: &[Plant],
    radius: impl Fn(&Plant) -> f32,
) -> (tree::Wood, Vec3) {
    let ground = |at: Vec2| space::height(valley, Vec3::new(at.x, 0.0, at.y));
    let middle = (Vec2::new(cell.0 as f32, cell.1 as f32) + 0.5) * CELL_M;
    let origin = Vec3::new(middle.x, ground(middle), middle.y);
    let mut out = tree::Wood::default();
    for plant in plants {
        let wide = radius(plant);
        if wide > 0.0 {
            let foot = plant.transform.translation - origin;
            out.litter(foot, wide, |at| ground(at + middle) - origin.y);
        }
    }
    (out, origin)
}

/// The far pictures of all plants, a tile at a time. They are always there; the
/// shader folds away those whose grown plant is near enough to be seen.
pub(super) fn pictures(plants: &[Plant], stock: &Stock, frames: &[Option<Picture>]) -> Vec<Far> {
    sorted(plants, TILE_M)
        .into_iter()
        .filter_map(|(cell, plants)| {
            let origin = Vec3::new(cell.0 as f32, 0.0, cell.1 as f32) * TILE_M;
            let mut tile = tree::Wood::default();
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for plant in &plants {
                let Some(v) = stock.index(plant.variant) else {
                    continue;
                };
                let root = plant.transform.translation - origin;
                let scale = plant.transform.scale;
                if let Some(picture) = frames[v] {
                    let skeleton = &stock.skeletons[v];
                    let reach = impostor::picture_at(&mut tile, skeleton, picture, root, scale);
                    low = low.min(root - reach);
                    high = high.max(root + Vec3::Y * 2.0 * reach + reach);
                }
            }
            (!tile.positions.is_empty()).then(|| {
                let bounds = Aabb::from_min_max(low, high);
                (
                    cell,
                    tile.build(),
                    bounds,
                    Transform::from_translation(origin),
                )
            })
        })
        .collect()
}

pub(super) fn spawn_pictures(
    commands: &mut Commands,
    tiles: Vec<Far>,
    meshes: &mut Assets<Mesh>,
    material: &Handle<Greenery>,
    of: OfLand,
) {
    for (cell, mesh, bounds, transform) in tiles {
        commands.spawn((
            Tile(cell),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            transform,
            bounds,
            NotShadowCaster,
            of,
        ));
    }
}

/// No two quite alike: how much wider or narrower than its sort a tree is.
pub(super) fn width(tree: &Tree) -> f32 {
    let cell = (tree.at[0] as i32, tree.at[1] as i32);
    0.92 + 0.24 * super::hash(cell.0, cell.1, 98)
}

/// The most a tree leans, radians, both ways together.
const LEAN: f32 = 0.11;

/// Where and how a tree stands.
pub(super) fn placed(valley: &Valley, tree: &Tree) -> Plant {
    let wide = width(tree);
    let at = space::ground(valley, tree.at) - Vec3::Y * 0.05;
    // Few grow quite upright.
    let cell = (tree.at[0] as i32, tree.at[1] as i32);
    let lean = |salt| LEAN * (super::hash(cell.0, cell.1, salt) - 0.5);
    let upright = tree.variant.pictured();
    let lean = if upright {
        Quat::from_euler(EulerRot::XZY, lean(99), lean(101), 0.0)
    } else {
        Quat::IDENTITY
    };
    Plant {
        variant: tree.variant,
        transform: Transform::from_translation(at)
            .with_rotation(lean * Quat::from_rotation_y(tree.turn))
            .with_scale(Vec3::new(wide, 1.0, wide) * tree.size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_level_stands_wherever_it_can_be_seen() {
        for land in kepler_sim::Homeland::ALL {
            let valley = Valley::generate_in(land, 7);
            let plants: Vec<_> = super::super::plant(&valley)
                .iter()
                .map(|t| placed(&valley, t))
                .collect();
            let flora = super::super::flora::of(land);
            let stock = Stock::grow(flora.variants);
            let woods = Woods::new(&plants, &stock, flora.changes_m, &mut Assets::default());
            let mut most = 0;
            for eye in [
                Vec3::new(0.0, 2.0, 0.0),
                Vec3::new(1_900.0, 40.0, 2_000.0),
                Vec3::new(-300.0, 400.0, 500.0),
            ] {
                let wanted = woods.wanted(eye, 0.0);
                for plant in &plants {
                    let away = plant.transform.translation.distance(eye);
                    let near = |l: &usize| away < woods.reach(*l);
                    for lod in (0..levels_of(plant.variant)).filter(near) {
                        let cell = cell_of(plant.transform.translation, CELL_M);
                        assert!(wanted.contains(&(cell, lod)), "{away} m, level {lod}");
                    }
                }
                // Small plants have no third level.
                let entities: usize = wanted
                    .iter()
                    .map(|(c, lod)| {
                        let seen = |p: &&Plant| *lod < levels_of(p.variant);
                        woods.cells[c].iter().filter(seen).count()
                    })
                    .sum();
                most = most.max(entities);
            }
            let (_, frames) = impostor::bake(&stock);
            let tiles = pictures(&plants, &stock, &frames).len();
            println!(
                "{land}: {} plants: at most {most} entities, {tiles} tiles",
                plants.len()
            );
            assert!(most <= 3_300 && tiles < 200, "{land}: {most}");
            // From high above only the pictures are left.
            let above = Vec3::new(0.0, 3_000.0, 0.0);
            assert!(woods.wanted(above, LATE_M).is_empty());
        }
    }
}
