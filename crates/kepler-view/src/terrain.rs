//! Terrain: the ground, the river, the fields and the forest.
//!
//! CONTRACT. Static meshes built once at `Startup` from `Timeline::valley()`, plus
//! two things that follow the sim.
//! - Ground: the whole 64 km heightmap, coloured per vertex from `cover`, height
//!   and slope, with gentle large-scale variation so it never looks flat or tiled.
//!   The 250 m cells are coarse near the village: add a finer patch (about 8 km
//!   across, cells of 25-40 m) with blended, noise-broken cover edges, joined to
//!   the coarse mesh without visible seam or z-fighting. All positions through
//!   `space::ground` / `space::height` so houses and people stand on the ground.
//!   Do not draw the blocky `Water` cells; draw them as meadow or bank.
//! - River: a smooth ribbon along `valley.river`, wider downstream, slightly
//!   glossy, sitting on the bed. Its width and height follow `river_level_mm`, and
//!   it turns muddy in flood.
//! - Fields: each `Field` a slightly raised patch with furrows, coloured by the
//!   sim: bare in Fallow, dark when Sowing, green growing in with `growth`, gold in
//!   Harvesting and cut back as `standing_grams` falls. Paler and browner when
//!   `soil_permille` is low. Update on `day_passed`.
//! - Forest: simple stylised trees (cone or blob on a trunk, 2-3 variants), dense
//!   near the village and `forest_sites`, thinning out with distance; beyond about
//!   5 km the ground colour alone. At most 12,000 trees, few meshes and materials
//!   so that they batch. A few loose trees and hedges near the village.
//! - Snow: ground tint whitens when it is freezing in winter, cheaply.
//!
//! Colours: natural, a little saturated, warm. Rough materials, no textures from
//! disk.

use bevy::prelude::*;

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, _app: &mut App) {}
}
