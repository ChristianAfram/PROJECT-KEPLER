//! The planet seen from orbit: the whole ball of `Planet::new(seed)` for the
//! seed of the world being played, with its lands, seas, air, clouds, day and
//! night, and the places of the four first villages. Up while the screen is
//! [`Screen::Planet`]; the village's camera sleeps meanwhile.
//!
//! The planet is made off the main thread, and so is every square of its
//! ground (`patch.rs`); `lod.rs` says which are wanted.
//!
//! In a world of many ([`many`]) the planet is that world's, with its villages.
//!
//! `approximate`: the villages of the game do not yet stand on this planet.
//! What the sim knows ends at its cells, rivers and sites: colour, snow line,
//! clouds, storms, waves and stars are made for the eye.

use std::collections::BTreeMap;
use std::sync::Arc;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::math::DVec3;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use kepler_sim::planet::{Ground as Land, Planet, Site};

use crate::bridge::{Phase, Timeline};
use crate::camera::MainCamera;
use crate::capture::Capture;
use crate::screen::Screen;

pub mod camera;
mod clouds;
mod colour;
pub mod cube;
pub mod dale;
pub mod data;
pub mod down;
mod hud;
pub mod lod;
pub mod many;
mod material;
mod near;
mod noise;
pub mod patch;
pub mod places;
pub mod sun;

#[cfg(test)]
mod tests;

pub use camera::{GlobeView, Orbit};
pub use places::{Place, Places};

use camera::{ARRIVAL_KM, LENS};
use cube::Key;
use data::Terrain;
use material::{Cloud, Ground, Sky};

/// What only the globe's camera sees.
const LAYER: usize = 7;
/// Where clouds float, kilometres; as in cloud.wesl.
const CLOUD_HEIGHT_KM: f64 = 14.0;
/// Squares kept once made, shown or not.
const KEPT: usize = 420;
/// How quickly the land takes on another season, a second.
const SEASON_EASE: f32 = 3.0;
/// Squares handed to the graphics card in one frame at most.
const UPLOADS: usize = 6;

/// The way from the planet to a village: the view five kilometres over a site,
/// and the ground there. Joining it to the village's own picture comes later.
pub fn arrival(planet: &Planet, site: &Site) -> (GlobeView, Land) {
    let view = GlobeView::over(DVec3::from(site.place), ARRIVAL_KM);
    (view, planet.ground(site))
}

/// What an unattended run may ask of the planet.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Start {
    /// Latitude and longitude in degrees, height in kilometres, and if given
    /// the heading and the tilt in degrees.
    pub view: Option<(f64, f64, f64, Option<f64>, Option<f64>)>,
    /// The place to choose, the weightiest being 0.
    pub place: Option<usize>,
}

/// Whether the planet's picture is complete; true while it is not up.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Settled(pub bool);

impl Default for Settled {
    fn default() -> Self {
        Self(true)
    }
}

/// The minute by which sun and seasons stand, where the village's clock does not
/// say.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct Hour(pub Option<f64>);

/// The order within the frame: the planet's picture first, what lies on it after.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Globe {
    Picture,
}

/// The planet of one seed, ready to be shown.
struct Made {
    seed: u64,
    season: usize,
    terrain: Arc<Terrain>,
    clouds: Vec<u8>,
    waves: Vec<u8>,
}

fn make(seed: u64, season: usize) -> Made {
    let planet = Arc::new(Planet::new(seed));
    let clouds = clouds::bake(&planet, season, clouds::SIZE);
    Made {
        seed,
        season,
        terrain: Arc::new(Terrain::new(planet)),
        clouds,
        waves: noise::volume(),
    }
}

/// What the player sees of the planet, once it is made.
#[derive(Resource)]
pub struct Atlas {
    pub terrain: Arc<Terrain>,
    pub places: Places,
    /// Longitude whose noon is the clock's, radians.
    meridian: f64,
}

#[derive(Resource, Default)]
struct Making {
    task: Option<Task<Made>>,
    /// Kept when the player leaves, to come back at once.
    kept: Option<Arc<Made>>,
}

/// A square with all that the graphics card is to be given, made off the frame.
struct Laid {
    key: Key,
    middle: DVec3,
    mesh: Mesh,
    bounds: Aabb,
    /// Colour, leans, climate, fields and traits; the last two only from near.
    pictures: [Option<Image>; 5],
}

impl Laid {
    fn of(patch: patch::Patch) -> Self {
        let (mesh, bounds) = mesh_of(&patch, patch::indices());
        let near = patch.is_near();
        let picture = |data: Vec<u8>, srgb: bool| {
            let side = (data.len() / 4).isqrt();
            let (data, levels) = patch::with_mips(data, side, srgb);
            material::picture(data, side, levels, srgb)
        };
        Self {
            key: patch.key,
            middle: patch.middle,
            mesh,
            bounds,
            pictures: [
                Some(picture(patch.albedo, true)),
                Some(picture(patch.normal, false)),
                Some(picture(patch.climate, false)),
                near.then(|| picture(patch.fields, false)),
                near.then(|| picture(patch.traits, false)),
            ],
        }
    }
}

enum Square {
    Making(Task<Laid>),
    Ready {
        entity: Entity,
        material: Handle<Ground>,
        used: u64,
    },
}

#[derive(Resource)]
struct Scene {
    clouds: Handle<Image>,
    waves: Handle<Image>,
    /// In place of the pictures that squares seen from afar have not.
    blank: Handle<Image>,
    squares: BTreeMap<Key, Square>,
    shown: Vec<Key>,
    season: Vec4,
    /// Of the planet's own date, eased.
    year: Option<Vec4>,
    likeness: (Handle<Image>, material::Likeness),
    frame: u64,
}

#[derive(Component)]
struct OfGlobe;

#[derive(Component)]
pub struct GlobeCamera;

#[derive(Component)]
struct Sunlight;

/// The place the player has chosen, in [`Places`].
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen(pub Option<usize>);

fn up(screen: Option<Res<Screen>>) -> bool {
    screen.is_some_and(|s| *s == Screen::Planet)
}

fn minutes(hour: &Hour, timeline: Option<&Timeline>) -> f64 {
    hour.0.unwrap_or_else(|| timeline.map_or(0.0, |t| t.now()))
}

/// Shares of the seasons in a world of many: by its date while it stands or goes by year
/// by year, and all four at once when years fly past.
fn seasons_of(many: &many::Snapshot) -> [f32; 4] {
    match many.pace {
        many::Pace::Paused | many::Pace::Year => sun::seasons(many.tick as f64),
        many::Pace::Decade | many::Pace::Century | many::Pace::Until => [0.25; 4],
    }
}

/// Nothing is left of the planet that was shown.
fn take_down(world: &mut World) {
    let mut all = world.query_filtered::<Entity, With<OfGlobe>>();
    let all: Vec<Entity> = all.iter(world).collect();
    for entity in all {
        // A parent may have taken it along already.
        if let Ok(entity) = world.get_entity_mut(entity) {
            entity.despawn();
        }
    }
    if let Some(mut settled) = world.get_resource_mut::<Settled>() {
        settled.0 = true;
    }
    world.remove_resource::<Scene>();
    world.remove_resource::<Atlas>();
    if let Some(mut watched) = world.get_resource_mut::<many::Watched>() {
        watched.0 = None;
    }
}

/// Put the globe up or take it down as the screen changes.
fn open_close(
    mut commands: Commands,
    screen: Option<Res<Screen>>,
    cameras: Query<Entity, With<GlobeCamera>>,
    mut village: Query<(Entity, &mut Camera), With<MainCamera>>,
    mut settled: ResMut<Settled>,
    down: Option<Res<down::Down>>,
) {
    let wanted = down::is_drawn(screen, down);
    let is_up = !cameras.is_empty();
    if wanted == is_up {
        return;
    }
    for (entity, mut camera) in &mut village {
        camera.is_active = !wanted;
        // Bevy 0.20.1 crashes on a sky's light probe while no camera draws
        // that sky: it sleeps with its camera.
        if wanted {
            commands
                .entity(entity)
                .remove::<AtmosphereEnvironmentMapLight>();
        } else {
            commands
                .entity(entity)
                .insert(AtmosphereEnvironmentMapLight::default());
        }
    }
    settled.0 = !wanted;
    if !wanted {
        commands.queue(many::let_go);
        commands.queue(take_down);
        return;
    }
    commands.spawn((
        OfGlobe,
        GlobeCamera,
        Camera3d::default(),
        Camera {
            order: 1,
            clear_color: Color::BLACK.into(),
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            near: 0.1,
            far: 100_000.0,
            fov: LENS as f32,
            ..default()
        }),
        Msaa::Sample4,
        Tonemapping::None,
        DebandDither::Disabled,
        IsDefaultUiCamera,
        RenderLayers::layer(LAYER),
    ));
    commands.spawn((
        OfGlobe,
        Sunlight,
        DirectionalLight {
            illuminance: 1.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::default(),
        RenderLayers::layer(LAYER),
    ));
}

/// Make the planet if it is not made, and set it up once it is.
fn prepare(
    mut commands: Commands,
    scene: Option<Res<Scene>>,
    timeline: Option<Res<Timeline>>,
    start: Res<Start>,
    hour: Res<Hour>,
    many: Option<Res<many::Many>>,
    mut watched: Option<ResMut<many::Watched>>,
    mut making: ResMut<Making>,
    mut chosen: ResMut<Chosen>,
    images: Option<ResMut<Assets<Image>>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    clouds: Option<ResMut<Assets<Cloud>>>,
    skies: Option<ResMut<Assets<Sky>>>,
    mut down: ResMut<down::Down>,
) {
    if scene.is_some() {
        return;
    }
    let (Some(mut images), Some(mut meshes), Some(mut cloudy), Some(mut skies)) =
        (images, meshes, clouds, skies)
    else {
        return;
    };
    let seed = match &many {
        // The thread says which planet its villages found room on.
        Some(many) if many.snapshot.villages.is_empty() => match many.planet {
            Some(seed) => seed,
            None => return,
        },
        Some(many) => many.snapshot.seed,
        None => timeline.as_ref().map_or(7, |t| t.seed()),
    };
    let now = minutes(&hour, timeline.as_deref());
    let shares = sun::seasons(now);
    let season = (0..4)
        .max_by(|a, b| shares[*a].total_cmp(&shares[*b]))
        .unwrap_or(0);
    let made = match &making.kept {
        Some(made) if made.seed == seed && made.season == season => made.clone(),
        _ => {
            let task = making.task.get_or_insert_with(|| {
                AsyncComputeTaskPool::get().spawn(async move { make(seed, season) })
            });
            let Some(made) = block_on(poll_once(task)) else {
                return;
            };
            making.task = None;
            info!("the planet of seed {seed} is made");
            // Another world came in while this one was made.
            if made.seed != seed {
                return;
            }
            let made = Arc::new(made);
            making.kept = Some(made.clone());
            made
        }
    };
    let terrain = made.terrain.clone();
    let places = places::first_places(&terrain);
    let home = terrain
        .planet
        .first_sites()
        .map_or(DVec3::X, |sites| DVec3::from(sites[0].place));
    let meridian = home.y.atan2(home.x);
    chosen.0 = start.place.filter(|p| *p < places.len());

    let mut farthest = camera::FARTHEST_KM;
    if let Some(watched) = watched.as_mut()
        && many.is_some()
    {
        chosen.0 = None;
        watched.0 = start.place.map(|p| p as u32);
        // Near enough to see the first villages apart.
        farthest = 3_600.0;
    }
    let mut view = GlobeView::over(home, farthest);
    if let Some((lat, lon, height, heading, tilt)) = start.view {
        let target = DVec3::from(kepler_sim::planet::sphere::from_lat_lon(lat, lon));
        view = GlobeView::over(target, height);
        view.heading = heading.map_or(view.heading, f64::to_radians);
        view.tilt = tilt.map_or(view.tilt, f64::to_radians);
        let mut lower = view;
        lower.height_km = height;
        down.then = (height < camera::NEAREST_KM && many.is_some()).then_some(lower);
    }
    let mut orbit = Orbit::at(view);
    if start.view.is_some() && many.is_some() {
        // It falls there from a little above, as a player would come.
        orbit.shown.height_km = view.height_km * 1.1;
    }
    commands.insert_resource(orbit);

    let clouds_image = images.add(material::cloud_cube(made.clouds.clone(), clouds::SIZE));
    let radius = (kepler_sim::planet::RADIUS_KM + CLOUD_HEIGHT_KM) as f32;
    let layer = Sphere::new(radius).mesh().uv(256, 128);
    commands.spawn((
        OfGlobe,
        Mesh3d(meshes.add(layer)),
        MeshMaterial3d(cloudy.add(Cloud {
            clouds: clouds_image.clone(),
        })),
        RenderLayers::layer(LAYER),
    ));
    commands.spawn((
        OfGlobe,
        Mesh3d(meshes.add(Cuboid::default())),
        MeshMaterial3d(skies.add(Sky {})),
        NoFrustumCulling,
        RenderLayers::layer(LAYER),
    ));
    commands.insert_resource(Scene {
        clouds: clouds_image,
        waves: images.add(material::waves(made.waves.clone())),
        blank: images.add(material::picture(vec![0; 4], 1, 1, false)),
        squares: BTreeMap::new(),
        shown: Vec::new(),
        season: Vec4::from_array(shares),
        year: None,
        likeness: default(),
        frame: 0,
    });
    commands.insert_resource(Atlas {
        terrain,
        places,
        meridian,
    });
}

/// The pose of the eye over the ground as it is seen.
fn pose_of(world: &Atlas, orbit: &Orbit) -> camera::Pose {
    orbit.pose(|d| world.terrain.surface_km(d))
}

fn fly(
    time: Res<Time<Real>>,
    world: Option<Res<Atlas>>,
    timeline: Option<Res<Timeline>>,
    hour: Res<Hour>,
    (near, plan): (Res<down::Near>, Option<Res<Capture>>),
    orbit: Option<ResMut<Orbit>>,
    mut camera: Query<(&mut Transform, &mut Projection), (With<GlobeCamera>, Without<Sunlight>)>,
    mut light: Query<&mut Transform, With<Sunlight>>,
) {
    let (Some(world), Some(mut orbit)) = (world, orbit) else {
        return;
    };
    // Nobody sees the way of an unattended run, whose frames are slow.
    let most = if plan.is_some_and(|p| p.frames.is_some()) {
        1.0
    } else {
        0.1
    };
    if orbit.led.is_none() {
        orbit.follow(f64::from(time.delta_secs().min(most)));
    }
    let pose = pose_of(&world, &orbit);
    let (eye, forward, upward) = lod::eye_in_picture(&pose);
    for (mut at, mut projection) in &mut camera {
        if let Projection::Perspective(lens) = &mut *projection
            && lens.fov != pose.lens as f32
        {
            lens.fov = pose.lens as f32;
        }
        *at = Transform::from_translation(eye.as_vec3())
            .looking_to(forward.as_vec3(), upward.as_vec3());
    }
    let own = sun::direction(minutes(&hour, timeline.as_deref()), world.meridian);
    let towards = cube::render_f32(near.sun(own));
    for mut at in &mut light {
        at.look_to(-towards, towards.any_orthonormal_vector());
    }
}

fn mesh_of(patch: &patch::Patch, indices: Vec<u32>) -> (Mesh, Aabb) {
    let (low, high) = patch
        .positions
        .iter()
        .fold((Vec3::MAX, Vec3::MIN), |(low, high), p| {
            (low.min(*p), high.max(*p))
        });
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    let positions: Vec<[f32; 3]> = patch.positions.iter().map(|p| p.to_array()).collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, patch.uvs.clone());
    mesh.insert_indices(Indices::U32(indices));
    (mesh, Aabb::from_min_max(low, high))
}

/// Choose the squares for where the eye is, set the making of the missing going
/// and take what has been made.
fn stream(
    mut commands: Commands,
    world: Option<Res<Atlas>>,
    scene: Option<ResMut<Scene>>,
    orbit: Option<Res<Orbit>>,
    timeline: Option<Res<Timeline>>,
    (hour, many, near, time): (
        Res<Hour>,
        Option<Res<many::Many>>,
        Res<down::Near>,
        Option<Res<Time<Real>>>,
    ),
    window: Query<&Window>,
    mut settled: ResMut<Settled>,
    mut visible: Query<&mut Visibility>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    images: Option<ResMut<Assets<Image>>>,
    materials: Option<ResMut<Assets<Ground>>>,
) {
    let (Some(world), Some(mut scene), Some(orbit)) = (world, scene, orbit) else {
        return;
    };
    let (Some(mut meshes), Some(mut images), Some(mut materials)) = (meshes, images, materials)
    else {
        return;
    };
    scene.frame += 1;
    let frame = scene.frame;
    let size = window
        .iter()
        .next()
        .map_or(Vec2::new(1600.0, 900.0), |w| w.physical_size().as_vec2());
    let pose = pose_of(&world, &orbit);
    let sight = lod::Sight::of(&pose, f64::from(size.x), f64::from(size.y), pose.lens);

    // The season turns slowly: told to every square when it can be seen. So does the
    // land of a village that somebody comes to.
    let wanted = Vec4::from_array(match &many {
        Some(many) => seasons_of(&many.snapshot),
        None => sun::seasons(minutes(&hour, timeline.as_deref())),
    });
    let ease = 1.0 - (-SEASON_EASE * time.map_or(1.0, |t| t.delta_secs())).exp();
    scene.year = scene
        .year
        .map_or(wanted, |year| year.lerp(wanted, ease))
        .into();
    let season = near.season(scene.year.unwrap_or(wanted).to_array());
    let mut likeness = match &near.likeness {
        Some((picture, at)) => (picture.clone(), *at),
        None => (scene.blank.clone(), default()),
    };
    likeness.1.middle.w = near.share as f32;
    let turns = scene.likeness.1.differs(&likeness.1);
    if season.distance(scene.season) > 0.02 || likeness.0 != scene.likeness.0 || turns {
        scene.season = season;
        scene.likeness = likeness;
        let (picture, at) = scene.likeness.clone();
        for square in scene.squares.values() {
            if let Square::Ready { material, .. } = square
                && let Some(mut material) = materials.get_mut(material)
            {
                material.season = season;
                material.likeness = picture.clone();
                material.village = at;
            }
        }
    }

    // What has been made.
    let mut uploads = 0;
    let mut ready: Vec<Laid> = Vec::new();
    for square in scene.squares.values_mut() {
        if uploads >= UPLOADS {
            break;
        }
        if let Square::Making(task) = square
            && let Some(patch) = block_on(poll_once(task))
        {
            ready.push(patch);
            uploads += 1;
        }
    }
    for made in ready {
        let blank = scene.blank.clone();
        let [albedo, leans, climate, fields, traits] = made
            .pictures
            .map(|p| p.map_or_else(|| blank.clone(), |p| images.add(p)));
        let told = material::told(made.key);
        let material = materials.add(Ground {
            season: scene.season,
            village: scene.likeness.1,
            likeness: scene.likeness.0.clone(),
            square: told.square,
            reading: told.reading,
            right: told.right,
            above: told.above,
            fields,
            traits,
            waves: scene.waves.clone(),
            albedo,
            leans,
            climate,
            clouds: scene.clouds.clone(),
        });
        let entity = commands
            .spawn((
                OfGlobe,
                Mesh3d(meshes.add(made.mesh)),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(cube::render_f32(made.middle)),
                made.bounds,
                Visibility::Hidden,
                RenderLayers::layer(LAYER),
            ))
            .id();
        scene.squares.insert(
            made.key,
            Square::Ready {
                entity,
                material,
                used: frame,
            },
        );
    }

    // One made this frame is not yet there to be shown.
    let choice = lod::choose(
        &sight,
        |k| matches!(scene.squares.get(&k), Some(Square::Ready { entity, .. }) if visible.contains(*entity)),
    );
    for key in &choice.used {
        if let Some(Square::Ready { used, .. }) = scene.squares.get_mut(key) {
            *used = frame;
        }
    }

    // Start on the most wanted, a few at a time.
    let pool = AsyncComputeTaskPool::get();
    let most = (4 * pool.thread_num()).max(8);
    let mut busy = scene
        .squares
        .values()
        .filter(|s| matches!(s, Square::Making(_)))
        .count();
    for key in &choice.want {
        if busy >= most {
            break;
        }
        if !scene.squares.contains_key(key) {
            let (terrain, key) = (world.terrain.clone(), *key);
            let task = pool.spawn(async move { Laid::of(patch::build(&terrain, key)) });
            scene.squares.insert(key, Square::Making(task));
            busy += 1;
        }
    }
    let done = choice.want.is_empty() && busy == 0 && uploads == 0;
    if done && !settled.0 {
        debug!(
            "the planet: {} squares shown, {} kept",
            choice.show.len(),
            scene.squares.len()
        );
    }
    if frame.is_multiple_of(10) {
        debug!(
            "frame {frame}: {} wanted, {busy} being made",
            choice.want.len()
        );
    }
    // A world of many is waited for until its years have passed.
    settled.0 = done && many.is_none_or(|m| m.snapshot.ready);

    // Show the chosen and hide the rest.
    let shown = choice.show;
    for (keys, wanted) in [
        (&scene.shown, Visibility::Hidden),
        (&shown, Visibility::Inherited),
    ] {
        for key in keys {
            if wanted == Visibility::Hidden && shown.contains(key) {
                continue;
            }
            if let Some(Square::Ready { entity, .. }) = scene.squares.get(key)
                && let Ok(mut visibility) = visible.get_mut(*entity)
            {
                visibility.set_if_neq(wanted);
            }
        }
    }
    // A square new this frame has no `Visibility` yet and is shown next frame.
    scene.shown = shown;

    // Forget what has not been looked at for longest.
    let ready = scene
        .squares
        .iter()
        .filter_map(|(k, s)| match s {
            Square::Ready { used, entity, .. } if k.level > 0 && *used < frame => {
                Some((*used, *k, *entity))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    if scene.squares.len() > KEPT {
        let mut ready = ready;
        ready.sort_unstable_by_key(|r| (r.0, r.1));
        for (_, key, entity) in ready.into_iter().take(scene.squares.len() - KEPT) {
            commands.entity(entity).despawn();
            scene.squares.remove(&key);
        }
    }
}

pub struct GlobePlugin;

impl Plugin for GlobePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Start>()
            .init_resource::<Settled>()
            .init_resource::<Making>()
            .init_resource::<Chosen>()
            .init_resource::<Hour>()
            .add_systems(
                Update,
                (
                    open_close,
                    (prepare, fly, stream)
                        .chain()
                        .in_set(Globe::Picture)
                        .run_if(down::is_drawn),
                )
                    .chain()
                    .after(Phase::Show),
            )
            .add_plugins((hud::HudPlugin, many::ManyPlugin, down::DownPlugin));
    }
}

/// The parts that need a graphics card.
pub struct GlobePicturePlugin;

impl Plugin for GlobePicturePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "veil.wesl");
        app.add_plugins((
            material::GlobeMaterialsPlugin,
            UiMaterialPlugin::<down::Veil>::default(),
        ));
    }
}
