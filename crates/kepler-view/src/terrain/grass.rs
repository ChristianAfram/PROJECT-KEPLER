//! Grass, meadow flowers, reeds and the weeds at walls and lane edges near the
//! camera.
//!
//! Square patches are built around the eye, a few per frame, in three tiers
//! (`patch`); what may grow where comes from the worn map, the cover, the river
//! and the buildings (`site`). Plants sink away with distance in the shader, so
//! the far edge never shows, and take their colour from the same ground scans,
//! month tint, dryness and snow as the ground under them. Their height and bloom
//! follow the sim's month. The wind is decoration: it only blows harder while
//! the sim says it rains, and so are the belts of reeds along the river, which
//! only move with its level. What a land grows, and how much, is its row of
//! `scans/biome.rs`.

use std::collections::HashMap;

use bevy::asset::embedded_asset;
use bevy::image::{ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::bridge::{Phase, Timeline};
use crate::camera::{MainCamera, Rig};
use crate::city::view::Cleared;
use crate::moving::{ArriveSet, Leave, OfLand, Visited, forget, on_arrival, stands};
use crate::quality::{Quality, Setting};
use crate::scans::biome::Biome;
use crate::scans::{Land, Scans, Season};
use crate::settlement::plan::{self, Bridge, Square};
use crate::space;
use crate::worn::{self, Worn};

mod patch;
mod site;

use patch::{TIERS, Tier};
use site::{Block, Site};

/// Beyond this camera distance there is no grass at all, at full reach.
const FARTHEST_M: f32 = 400.0;
/// A patch is kept until it is this much beyond its reach.
const KEEP_M: f32 = 12.0;
/// Patches built per frame and tier after the first fill.
const PER_FRAME: usize = 2;
/// How tall the sward stands through the year, January first.
const VIGOUR: [f32; 12] = [
    0.45, 0.42, 0.5, 0.72, 0.95, 1.15, 1.05, 0.85, 0.8, 0.7, 0.55, 0.45,
];
/// Share of the flowers that are out.
const BLOOM: [f32; 12] = [
    0.0, 0.0, 0.08, 0.45, 1.0, 1.0, 0.7, 0.4, 0.2, 0.05, 0.0, 0.0,
];
/// Share of the stems that stand above the leaves: seed in summer, dead in winter.
const STEMS: [f32; 12] = [
    0.3, 0.25, 0.1, 0.0, 0.35, 1.0, 1.0, 0.8, 0.55, 0.45, 0.4, 0.35,
];
/// Wind in still weather and what heavy rain adds.
const WIND: (f32, f32) = (0.45, 0.55);

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
struct Look {
    tint: Vec3,
    dry: f32,
    snow: f32,
    wet: f32,
    vigour: f32,
    bloom: f32,
    stems: f32,
    wind: f32,
    plain: f32,
    /// The colour of the low shrubs, and which land this is.
    shrub: Vec3,
    land: f32,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
struct GrassScans {
    #[uniform(100)]
    look: Look,
    /// The ground's own colour scans.
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    ground: Handle<Image>,
    /// The photographed plants; the base material cuts the leaves out by it.
    #[texture(103)]
    #[sampler(104)]
    atlas: Handle<Image>,
    /// What stands on the ground: plants are shaded at the foot of walls.
    #[texture(105)]
    contact: Handle<Image>,
}

impl MaterialExtension for GrassScans {
    fn vertex_shader() -> ShaderRef {
        "embedded://kepler_view/terrain/grass.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://kepler_view/terrain/grass.wesl".into()
    }

    // Left out of the depth of the ground: it would cost every vertex twice, and
    // each blade would throw a contact shadow, which reads as dark specks.
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

type Grass = ExtendedMaterial<StandardMaterial, GrassScans>;

#[derive(Resource)]
struct Meadow(Handle<Grass>);

/// What a patch was built from, besides its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stamp {
    built: usize,
    level: i32,
    /// Of the worn map's works and shrines.
    works: u32,
    /// The quality's share of the full reach, as bits: it is baked into the
    /// plants.
    reach: u32,
}

struct Standing {
    /// `None` where nothing grows.
    entity: Option<Entity>,
    stamp: Stamp,
    /// Whether the river is near enough for its level to matter.
    by_river: bool,
}

impl Standing {
    fn outdated(&self, now: Stamp) -> bool {
        self.stamp.built != now.built
            || self.stamp.reach != now.reach
            || (self.by_river && self.stamp.level != now.level)
    }
}

#[derive(Resource, Default)]
struct Patches {
    standing: HashMap<(Tier, i32, i32), Standing>,
    stamp: Stamp,
    blocks: Vec<Block>,
    /// The barn and the grain column.
    store: [[f32; 2]; 2],
    /// Whether the first fill, which may take its time, is done.
    filled: bool,
}

/// Metres from the eye to the nearest point of a cell, its ground at `height`.
fn gap(eye: Vec3, height: f32, tier: Tier, cell: (i32, i32), valley_eye: Vec2) -> f32 {
    let size = tier.cell_m();
    let low = Vec2::new(cell.0 as f32, cell.1 as f32) * size;
    let flat = (low - valley_eye)
        .max(valley_eye - low - size)
        .max(Vec2::ZERO);
    flat.length().hypot((eye.y - height).max(0.0))
}

/// The cells of a tier with something within `beyond` of its reach, of which
/// `share` is in use, nearest first. `ground` gives the height under a point of the valley.
fn wanted(
    eye: Vec3,
    valley_eye: [f32; 2],
    zoom: f32,
    (tier, share): (Tier, f32),
    beyond: f32,
    ground: impl Fn([f32; 2]) -> f32,
) -> Vec<(i32, i32)> {
    if zoom > FARTHEST_M * share {
        return Vec::new();
    }
    let (size, reach) = (tier.cell_m(), tier.reach_m() * share + beyond);
    let at = Vec2::from(valley_eye);
    let low = ((at - reach) / size).floor().as_ivec2();
    let high = ((at + reach) / size).floor().as_ivec2();
    let mut cells: Vec<(f32, (i32, i32))> = (low.y..=high.y)
        .flat_map(|j| (low.x..=high.x).map(move |i| (i, j)))
        .filter_map(|cell| {
            let mid = [(cell.0 as f32 + 0.5) * size, (cell.1 as f32 + 0.5) * size];
            let d = gap(eye, ground(mid), tier, cell, at);
            (d < reach).then_some((d, cell))
        })
        .collect();
    cells.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    cells.into_iter().map(|c| c.1).collect()
}

fn look(biome: &Biome, season: Season, month: u8, rain_um_h: f32) -> Look {
    let m = usize::from(month.clamp(1, 12)) - 1;
    Look {
        tint: season.tint,
        dry: season.dry,
        snow: season.snow,
        wet: season.wet,
        plain: season.plain,
        vigour: VIGOUR[m] * biome.flora.vigour,
        bloom: BLOOM[m] * biome.flora.bloom,
        shrub: Vec3::from(biome.flora.shrub_colour),
        land: biome.id(),
        stems: STEMS[m],
        wind: WIND.0 + WIND.1 * super::smooth(0.0, 1_500.0, rain_um_h),
    }
}

fn setup(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut scans: ResMut<Scans>,
    mut materials: ResMut<Assets<Grass>>,
) {
    let atlas: Handle<Image> = server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                anisotropy_clamp: 4,
                ..default()
            });
        })
        .load("grass/tufts.ktx2");
    scans.await_image(&atlas);
    // Already loading with its sampler, see `scans`.
    let ground: Handle<Image> = server.load("textures/ground_colour.ktx2");
    let material = materials.add(Grass {
        base: StandardMaterial {
            base_color_texture: Some(atlas.clone()),
            alpha_mode: AlphaMode::Mask(0.5),
            perceptual_roughness: 0.9,
            reflectance: 0.12,
            cull_mode: None,
            ..default()
        },
        extension: GrassScans {
            look: Look::default(),
            ground,
            atlas,
            contact: Handle::default(),
        },
    });
    commands.insert_resource(Meadow(material));
}

fn blow(
    timeline: Res<Timeline>,
    scans: Res<Scans>,
    lands: Res<Assets<Land>>,
    meadow: Res<Meadow>,
    worn: Res<Worn>,
    mut materials: ResMut<Assets<Grass>>,
) {
    let Some(land) = lands.get(&scans.land) else {
        return;
    };
    let now = look(
        Biome::of(timeline.world().homeland),
        land.extension.season,
        timeline.date().month,
        timeline.world().weather.rain_um_h as f32,
    );
    // Every touch of the material makes the renderer look at all patches again.
    if materials
        .get(&meadow.0)
        .is_some_and(|m| m.extension.look != now || m.extension.contact != worn.contact)
        && let Some(mut material) = materials.get_mut(&meadow.0)
    {
        material.extension.look = now;
        material.extension.contact = worn.contact.clone();
    }
}

/// Build the patches that came into reach and drop those that left it.
fn stream(
    mut commands: Commands,
    timeline: Res<Timeline>,
    rig: Res<Rig>,
    worn: Res<Worn>,
    setting: Res<Setting>,
    meadow: Res<Meadow>,
    city: Option<Res<Cleared>>,
    camera: Single<&Transform, With<MainCamera>>,
    mut patches: ResMut<Patches>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let valley = timeline.valley();
    let level = super::river::level(&timeline);
    if worn.is_changed() || patches.stamp.level != level {
        let built = valley
            .homes
            .iter()
            .filter(|at| worn.at(**at)[worn::YARD] > 0.9)
            .count();
        let stamp = Stamp {
            built,
            level,
            works: worn.revision,
            ..patches.stamp
        };
        if patches.stamp != stamp || patches.blocks.is_empty() {
            patches.blocks = site::blocks(valley, &worn);
            let square = Square::new(valley);
            patches.store = [square.barn, square.silo];
            patches.stamp = stamp;
        }
    }
    let share = setting.levers().grass_reach;
    patches.stamp.reach = share.to_bits();
    let eye = camera.translation;
    let under = space::to_valley(valley, eye);
    let base = valley.height_at(valley.square);
    let ground = |p: [f32; 2]| valley.height_at(p) - base;
    let stamp = patches.stamp;
    let first = !patches.filled;
    patches.filled = true;
    for tier in TIERS {
        let keep = wanted(eye, under, rig.distance(), (tier, share), KEEP_M, ground);
        patches.standing.retain(|key, patch| {
            let stays = key.0 != tier || keep.contains(&(key.1, key.2));
            if !stays && let Some(entity) = patch.entity {
                commands.entity(entity).despawn();
            }
            stays
        });
        let due: Vec<_> = wanted(eye, under, rig.distance(), (tier, share), 0.0, ground)
            .into_iter()
            .filter(|c| {
                let standing = patches.standing.get(&(tier, c.0, c.1));
                standing.is_none_or(|s| s.outdated(stamp))
            })
            .take(if first { usize::MAX } else { PER_FRAME })
            .collect();
        for cell in due {
            let size = tier.cell_m();
            let mid = [(cell.0 as f32 + 0.5) * size, (cell.1 as f32 + 0.5) * size];
            let site = Site::around(
                valley,
                &worn,
                stamp.level,
                &patches.blocks,
                patches.store,
                mid,
                size,
            );
            // Where the map of worn ground ends, streets are only known roughly.
            let off_the_map = plan::distance(mid, valley.square) > worn::SPAN_M * 0.5;
            let is_paved = city
                .as_ref()
                .is_some_and(|city| city.is_closed(mid) || off_the_map && city.is_built(mid));
            let blades = (!is_paved).then(|| patch::build(&site, tier, cell, share));
            let entity = blades.flatten().map(|(mesh, bounds)| {
                commands
                    .spawn((
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(meadow.0.clone()),
                        Transform::from_translation(patch::origin(&site, tier, cell)),
                        bounds,
                        NotShadowCaster,
                        OfLand::of(&timeline),
                    ))
                    .id()
            });
            let patch = Standing {
                entity,
                stamp,
                by_river: site.river.is_near(),
            };
            let before = patches.standing.insert((tier, cell.0, cell.1), patch);
            if let Some(old) = before.and_then(|s| s.entity) {
                commands.entity(old).despawn();
            }
        }
    }
}

/// The reeds along the river, in the mesh that serves every distance.
#[derive(Component)]
struct Reeds;

/// Steps of the river's level that move its reeds, millimetres.
const REEDS_STEP_MM: i32 = 200;

/// Move the belts of reeds with the water's edge.
fn reeds(
    mut commands: Commands,
    timeline: Res<Timeline>,
    worn: Res<Worn>,
    meadow: Res<Meadow>,
    mut standing: Local<Visited<Option<(i32, bool)>>>,
    setting: Res<Setting>,
    old: Query<Entity, With<Reeds>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    // The lowest quality goes without them.
    let wanted = setting.level() != Quality::Low;
    let level = super::river::level(&timeline) / REEDS_STEP_MM * REEDS_STEP_MM;
    if standing.of(&timeline).replace((level, wanted)) == Some((level, wanted)) {
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    if !wanted {
        return;
    }
    let valley = timeline.valley();
    let banks: Vec<_> = super::river::reaches(valley, level)
        .iter()
        .map(|reach| (reach.at, reach.half))
        .collect();
    let site = Site::around(
        valley,
        &worn,
        level,
        &[],
        [valley.square; 2],
        valley.square,
        0.0,
    );
    let bridge = Vec2::from(Bridge::new(valley).mid);
    if let Some((mesh, bounds)) = patch::reeds(&site, &banks, bridge) {
        commands.spawn((
            Reeds,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(meadow.0.clone()),
            Transform::default(),
            bounds,
            NotShadowCaster,
            OfLand::of(&timeline),
        ));
    }
}

pub(super) fn plugin(app: &mut App) {
    embedded_asset!(app, "grass.wesl");
    on_arrival(app, setup.in_set(ArriveSet::Build));
    app.add_plugins(MaterialPlugin::<Grass>::default())
        .init_resource::<Patches>()
        .add_systems(Leave, forget::<Patches>)
        .add_systems(Update, (blow, reeds).in_set(Phase::Show))
        // After the houses have been built and the camera placed.
        .add_systems(
            PostUpdate,
            stream.run_if(stands).before(TransformSystems::Propagate),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Patches standing around a camera looking at the origin from `zoom`, and
    /// those of them within its view.
    fn count(zoom: f32) -> (usize, usize) {
        let pitch = 0.42f32;
        let eye = Vec3::new(0.0, zoom * pitch.sin(), zoom * pitch.cos());
        let under = [0.0, -eye.z];
        let (mut all, mut seen) = (0, 0);
        for tier in TIERS {
            for cell in wanted(eye, under, zoom, (tier, 1.0), KEEP_M, |_| 0.0) {
                let size = tier.cell_m();
                let mid = Vec2::new(cell.0 as f32 + 0.5, cell.1 as f32 + 0.5) * size;
                let to = mid - Vec2::from(under);
                // Half of the wide angle of a 16:9 picture, and the cell's own.
                let half = 0.61 + (size / to.length().max(size)).asin();
                all += 1;
                seen += usize::from(to.angle_to(Vec2::Y).abs() < half);
            }
        }
        (all, seen)
    }

    #[test]
    fn the_patches_stay_within_the_draw_calls() {
        for zoom in [25.0, 90.0, 200.0, 300.0] {
            let (all, seen) = count(zoom);
            assert!(all > 0 && all < 450, "{zoom}: {all}");
            assert!(seen <= 200, "{zoom}: {seen}");
        }
        assert_eq!(count(401.0), (0, 0));
        assert_eq!(count(26_000.0), (0, 0));
    }

    #[test]
    fn a_shorter_reach_keeps_fewer_patches_and_no_clumps_close_by() {
        use crate::quality::Quality;
        let standing = |share| {
            let eye = Vec3::new(0.0, 30.0, 0.0);
            TIERS.map(|tier| wanted(eye, [0.0; 2], 90.0, (tier, share), 0.0, |_| 0.0).len())
        };
        let low = Quality::Low.levers().grass_reach;
        for (fewer, all) in standing(low).into_iter().zip(standing(1.0)) {
            assert!(fewer > 0 && fewer < all);
        }
        // grass.wesl fades a plant near the eye only if it ends beyond 150 m,
        // which every broad far clump must.
        for level in Quality::ALL {
            let share = level.levers().grass_reach;
            assert!(Tier::Far.end_m(share, 0.0) > 150.0, "{level:?}");
        }
    }

    #[test]
    fn reeds_stand_along_the_water_and_cost_little() {
        for land in kepler_sim::Homeland::ALL {
            let valley = kepler_sim::valley::Valley::generate_in(land, 7);
            let worn = site::trodden(&valley, 40);
            let banks: Vec<_> = crate::terrain::river::reaches(&valley, 800)
                .iter()
                .map(|r| (r.at, r.half))
                .collect();
            let square = valley.square;
            let site = Site::around(&valley, &worn, 800, &[], [square; 2], square, 0.0);
            let bridge = Vec2::from(Bridge::new(&valley).mid);
            let (mesh, _) = patch::reeds(&site, &banks, bridge).expect("reeds");
            let triangles = patch::triangles(&mesh);
            println!("{land}: {triangles} triangles of reeds");
            assert!((2_000..25_000).contains(&triangles), "{land}: {triangles}");
        }
    }

    #[test]
    fn june_is_taller_than_january_and_has_flowers() {
        let valley = Biome::of(kepler_sim::Homeland::Valley);
        let june = look(valley, Season::default(), 6, 0.0);
        let january = look(valley, Season::default(), 1, 2_000.0);
        assert!(june.vigour > 2.0 * january.vigour);
        assert!(june.bloom > 0.9 && january.bloom == 0.0);
        assert!(january.wind > june.wind);
    }

    /// Counted on a real valley: what stands around a camera at the village.
    #[test]
    fn the_triangles_stay_within_the_budget() {
        for land in kepler_sim::Homeland::ALL {
            budget(land);
        }
    }

    fn budget(land: kepler_sim::Homeland) {
        let valley = kepler_sim::valley::Valley::generate_in(land, 7);
        let worn = site::trodden(&valley, 40);
        let blocks = site::blocks(&valley, &worn);
        let centre = Vec2::from(valley.square) + Vec2::new(-90.0, 90.0);
        for zoom in [25.0f32, 90.0, 200.0] {
            let pitch = 0.42f32;
            let eye = Vec3::new(0.0, zoom * pitch.sin(), 0.0);
            let under = centre - Vec2::new(0.0, zoom * pitch.cos());
            let (mut all, mut seen, mut vertices) = (0, 0, 0);
            for tier in TIERS {
                for cell in wanted(eye, under.to_array(), zoom, (tier, 1.0), 0.0, |_| 0.0) {
                    let size = tier.cell_m();
                    let mid = Vec2::new(cell.0 as f32 + 0.5, cell.1 as f32 + 0.5) * size;
                    let site = Site::around(
                        &valley,
                        &worn,
                        800,
                        &blocks,
                        [[0.0; 2]; 2],
                        mid.to_array(),
                        size,
                    );
                    let Some((mesh, _)) = patch::build(&site, tier, cell, 1.0) else {
                        continue;
                    };
                    let triangles = patch::triangles(&mesh);
                    let to = mid - under;
                    let half = 0.61 + (size / to.length().max(size)).asin();
                    all += triangles;
                    vertices += mesh.count_vertices();
                    if to.angle_to(Vec2::Y).abs() < half {
                        seen += triangles;
                    }
                }
            }
            println!(
                "{land} {zoom} m: {seen} triangles in view, {all} standing, {vertices} vertices"
            );
            assert!(seen < 1_500_000, "{land} {zoom}: {seen}");
        }
    }
}
