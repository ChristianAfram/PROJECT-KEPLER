//! Sky: sun, moonlight, cloud, rain and snow, all driven by the sim.
//!
//! - The sun is a `DirectionalLight` placed from `Timeline::now()` for a site at
//!   48 degrees north; Bevy's `Atmosphere` colours the sky and filters the light.
//! - Exposure opens as the sun goes down, so noon, the golden hours and a moonlit
//!   night are all readable. The moon and stars are decoration.
//! - `cloud` greys sun and sky and draws a cloud layer; `rain_um_h` above zero
//!   shows rain (snow when freezing) and thickens the haze (`rain.rs`).
//! - Weather changes ease over a second or two of real time; night is lifted as
//!   the speed rises so that days do not strobe.

mod rain;
pub mod sun;

pub use rain::snowiness;
pub use sun::sun_direction;

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::camera::Exposure;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::{
    Atmosphere, CascadeShadowConfig, CascadeShadowConfigBuilder, NotShadowCaster,
    NotShadowReceiver, SunDisk,
};
use bevy::math::Affine2;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::ColorGrading;

use crate::bridge::{Phase, Timeline};
use crate::camera::{MainCamera, Rig};
use sun::{Look, smooth};

/// How quickly weather on screen catches up with the sim, 1/s.
const EASE: f32 = 1.8;
/// Speeds between which the night is gradually lifted.
const RACING: (f32, f32) = (5.0, 100.0);
/// Fog per metre: clear air, extra under full cloud, extra in pouring rain.
const HAZE_CLEAR: f32 = 0.5e-6;
const HAZE_CLOUD: f32 = 2.0e-6;
const HAZE_RAIN: f32 = 6.0e-5;
/// The atmosphere is stretched by this, which thins the blue veil over distant
/// land to suit a valley that is looked at from tens of kilometres away.
const AIR_STRETCH: f32 = 14.0;
/// Haze never exceeds this over the distance to what is looked at.
const HAZE_MOST: f32 = 0.45;
/// Radii of the sky shells, metres: beyond the valley, within the far plane.
const STARS_AT: f32 = 130_000.0;
const CLOUDS_AT: f32 = 120_000.0;
const STARS: usize = 1_400;
/// Texels per side of the repeating cloud picture.
const CLOUD_TEXELS: usize = 256;
/// Cloud cover must move this much before the picture is redrawn.
const REDRAW: f32 = 0.03;
/// Height of the point that stands for the cloud dome when see-through things
/// are sorted: far underground, so that rain is drawn over the clouds.
const SORT_BELOW: f32 = -8.0e6;
/// Cloud pictures passed per sim day, the wind.
const DRIFT_PER_DAY: f64 = 1.5;

/// The weather as shown: the sim's, eased.
#[derive(Resource, Default)]
struct Mood {
    cloud: f32,
    rain_um_h: f32,
    snow: f32,
    racing: f32,
    daylight: f32,
    /// False until the first frame has taken the sim's values as they are.
    started: bool,
}

#[derive(Component)]
struct Sun;

#[derive(Component)]
struct Moon;

#[derive(Component)]
struct Stars(Handle<StandardMaterial>);

/// Broken clouds drifting, closing into a grey sheet when overcast.
#[derive(Component)]
struct Clouds {
    material: Handle<StandardMaterial>,
    image: Handle<Image>,
    noise: Vec<f32>,
    drawn: f32,
}

fn ease(time: Res<Time<Real>>, timeline: Res<Timeline>, mut mood: ResMut<Mood>) {
    let weather = &timeline.world().weather;
    let t = if mood.started {
        1.0 - (-EASE * time.delta_secs()).exp()
    } else {
        1.0
    };
    mood.started = true;
    mood.cloud = mood.cloud.lerp(weather.cloud as f32, t);
    mood.rain_um_h = mood.rain_um_h.lerp(weather.rain_um_h as f32, t);
    mood.snow = mood.snow.lerp(rain::snowiness(weather.temperature_c), t);
    let racing = smooth(RACING.0, RACING.1, timeline.speed() as f32);
    mood.racing = mood.racing.lerp(racing, t);
}

fn colour(v: Vec3) -> Color {
    Color::linear_rgb(v.x, v.y, v.z)
}

fn spawn_lights(mut commands: Commands, mut media: ResMut<Assets<ScatteringMedium>>) {
    let air = Atmosphere::earth(media.add(ScatteringMedium::default()));
    let centre = -Vec3::Y * air.inner_radius * AIR_STRETCH;
    commands.spawn((
        Transform::from_translation(centre).with_scale(Vec3::splat(AIR_STRETCH)),
        GlobalTransform::from(
            Transform::from_translation(centre).with_scale(Vec3::splat(AIR_STRETCH)),
        ),
        air,
    ));
    commands.spawn((
        Sun,
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        SunDisk::EARTH,
        Transform::default(),
    ));
    commands.spawn((
        Moon,
        DirectionalLight {
            color: Color::linear_rgb(0.4, 0.58, 1.0),
            illuminance: 0.0,
            ..default()
        },
        SunDisk {
            angular_size: 0.014,
            intensity: 0.12,
        },
        Transform::default(),
    ));
}

fn dress_camera(mut commands: Commands, camera: Single<Entity, With<MainCamera>>) {
    commands.entity(*camera).insert((
        ColorGrading::default(),
        DistanceFog {
            color: Color::NONE,
            falloff: FogFalloff::Exponential { density: 0.0 },
            ..default()
        },
    ));
}

fn haze_density(cloud: f32, rain_um_h: f32) -> f32 {
    let rain = if rain_um_h > 1.0 {
        0.4 + 0.6 * (rain_um_h / 6_000.0).min(1.0)
    } else {
        0.0
    };
    HAZE_CLEAR + HAZE_CLOUD * sun::overcast(cloud) + HAZE_RAIN * rain
}

/// The colour of the air near the horizon, as it should appear on screen.
fn horizon(look: &Look, cloud: f32) -> Vec3 {
    let clear =
        Vec3::new(0.38, 0.52, 0.72).lerp(Vec3::new(0.62, 0.42, 0.32), look.golden * look.day);
    let lit = clear.lerp(Vec3::new(0.36, 0.40, 0.46), sun::overcast(cloud));
    Vec3::new(0.008, 0.012, 0.028).lerp(lit, look.day)
}

fn light(
    timeline: Res<Timeline>,
    mut mood: ResMut<Mood>,
    rig: Res<Rig>,
    mut sun: Single<(&mut DirectionalLight, &mut Transform), (With<Sun>, Without<Moon>)>,
    mut moon: Single<(&mut DirectionalLight, &mut Transform), (With<Moon>, Without<Sun>)>,
    mut ambient: ResMut<GlobalAmbientLight>,
    camera: Single<(&mut Exposure, &mut DistanceFog, &mut ColorGrading), With<MainCamera>>,
) {
    let now = timeline.now();
    let towards_sun = sun::sun_direction(now);
    let towards_moon = sun::moon_direction(now);
    let look = sun::look(towards_sun, mood.cloud, mood.racing);
    mood.daylight = look.day;

    let (sun_light, sun_at) = &mut *sun;
    sun_light.illuminance = look.sun_lux;
    sun_light.color = colour(look.sun_colour);
    sun_light.shadow_maps_enabled = towards_sun.y > 0.0;
    sun_at.look_to(-towards_sun, Vec3::Y);

    let (moon_light, moon_at) = &mut *moon;
    moon_light.illuminance = look.moon_lux;
    moon_light.shadow_maps_enabled = towards_sun.y <= 0.0 && look.moon_lux > 0.0;
    moon_at.look_to(-towards_moon, Vec3::Y);

    ambient.color = colour(look.fill_colour);
    ambient.brightness = look.fill;

    let (mut exposure, mut fog, mut grading) = camera.into_inner();
    grading.global.post_saturation = look.saturation;
    grading.global.temperature = look.temperature;
    exposure.ev100 = look.ev100;
    fog.color = colour(horizon(&look, mood.cloud));
    fog.falloff = FogFalloff::Exponential {
        density: haze_density(mood.cloud, mood.rain_um_h).min(HAZE_MOST / rig.distance()),
    };
}

/// Shadow cascades that cover what the eye can make out from where it is.
fn shadow_reach(distance: f32) -> (f32, f32) {
    let first = (distance * 0.9).max(60.0);
    let farthest = (distance * 3.0).clamp(3_000.0, 60_000.0);
    (first, farthest)
}

fn shadows(
    mut commands: Commands,
    rig: Res<Rig>,
    lights: Query<Entity, With<DirectionalLight>>,
    mut built_for: Local<f32>,
) {
    let distance = rig.distance();
    if (distance / built_for.max(1.0) - 1.0).abs() < 0.15 {
        return;
    }
    *built_for = distance;
    let (first, farthest) = shadow_reach(distance);
    let cascades: CascadeShadowConfig = CascadeShadowConfigBuilder {
        num_cascades: 4,
        minimum_distance: 1.0,
        maximum_distance: farthest,
        first_cascade_far_bound: first.min(farthest * 0.5),
        overlap_proportion: 0.2,
    }
    .build();
    for light in &lights {
        commands.entity(light).insert(cascades.clone());
    }
}

/// A shell of quads about the origin, seen from inside.
fn shell_material(alpha_mode: AlphaMode) -> StandardMaterial {
    StandardMaterial {
        unlit: true,
        alpha_mode,
        cull_mode: None,
        fog_enabled: false,
        ..default()
    }
}

fn mesh(
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    colours: Vec<[f32; 4]>,
    at: Vec<u32>,
) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
    .with_inserted_indices(Indices::U32(at))
}

/// The upper half of a sphere, a little past the horizon. The texture lies on it
/// as on a flat ceiling, fading out towards the horizon.
fn dome(radius: f32) -> Mesh {
    const AROUND: u32 = 96;
    const UP: u32 = 40;
    let (mut positions, mut uvs, mut colours, mut at) = (vec![], vec![], vec![], vec![]);
    for ring in 0..=UP {
        let rise = -0.08 + 1.08 * (ring as f32 / UP as f32).powf(1.5);
        let y = (rise * TAU / 4.0).sin();
        let flat = (rise * TAU / 4.0).cos();
        for step in 0..=AROUND {
            let turn = TAU * step as f32 / AROUND as f32;
            let d = Vec3::new(flat * turn.cos(), y, flat * turn.sin());
            positions.push((d * radius).to_array());
            let plane = Vec2::new(d.x, d.z) / (d.y.max(0.0) + 0.16);
            uvs.push((plane * 0.22).to_array());
            let alpha = smooth(-0.02, 0.07, d.y);
            colours.push([1.0, 1.0, 1.0, alpha]);
        }
    }
    for ring in 0..UP {
        for step in 0..AROUND {
            let a = ring * (AROUND + 1) + step;
            let b = a + AROUND + 1;
            at.extend([a, a + 1, b, b, a + 1, b + 1]);
        }
    }
    // A vertex no triangle uses; it only moves the centre of the mesh's bounds.
    positions.push([0.0, SORT_BELOW, 0.0]);
    uvs.push([0.0; 2]);
    colours.push([0.0; 4]);
    mesh(positions, uvs, colours, at)
}

fn stars() -> Mesh {
    let (mut positions, mut uvs, mut colours, mut at) = (vec![], vec![], vec![], vec![]);
    for i in 0..STARS {
        // A golden-angle spiral spreads them without clumps or rows.
        let y = 1.0 - 1.9 * (i as f32 + 0.5) / STARS as f32;
        let turn = i as f32 * 2.399_963 + (i as f32 * 12.9898).sin() * 3.0;
        let flat = (1.0 - y * y).sqrt();
        let d = Vec3::new(flat * turn.cos(), y, flat * turn.sin());
        let chance = ((i as f32 * 78.233).sin() * 43_758.55).rem_euclid(1.0);
        let size = STARS_AT * (0.0006 + 0.0012 * chance.powi(4));
        let side = d.any_orthonormal_vector() * size;
        let up = d.cross(side);
        let first = positions.len() as u32;
        for corner in [side, up, -side, -up] {
            positions.push((d * STARS_AT + corner).to_array());
            uvs.push([0.0, 0.0]);
            let glow = 0.25 + 0.75 * chance * chance;
            colours.push([glow, glow, glow * (0.9 + 0.2 * chance), 1.0]);
        }
        at.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
    }
    mesh(positions, uvs, colours, at)
}

/// Repeating value noise in 0..1, several octaves.
fn cloud_noise() -> Vec<f32> {
    let lattice = |x: usize, y: usize, period: usize| {
        let n = ((x % period) * 374_761 + (y % period) * 668_265 + period * 1_274_126) as u32;
        let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
        (n >> 8) as f32 / (1u32 << 24) as f32
    };
    let octave = |x: usize, y: usize, period: usize| {
        let cell = CLOUD_TEXELS / period;
        let (i, j) = (x / cell, y / cell);
        let fx = smooth(0.0, 1.0, (x % cell) as f32 / cell as f32);
        let fy = smooth(0.0, 1.0, (y % cell) as f32 / cell as f32);
        let south = lattice(i, j, period).lerp(lattice(i + 1, j, period), fx);
        let north = lattice(i, j + 1, period).lerp(lattice(i + 1, j + 1, period), fx);
        south.lerp(north, fy)
    };
    (0..CLOUD_TEXELS * CLOUD_TEXELS)
        .map(|k| {
            let (x, y) = (k % CLOUD_TEXELS, k / CLOUD_TEXELS);
            let sum: f32 = [(8, 0.52), (16, 0.26), (32, 0.14), (64, 0.08)]
                .iter()
                .map(|&(period, weight)| weight * octave(x, y, period))
                .sum();
            sum
        })
        .collect()
}

/// Texels for a cover of 0..=1: white puffs shaded where thick, clear sky
/// between them, and a mottled grey sheet once overcast.
fn cloud_picture(noise: &[f32], cover: f32) -> Vec<u8> {
    let edge = 0.80 - 0.55 * cover;
    let sheet = sun::overcast(cover);
    noise
        .iter()
        .flat_map(|&n| {
            let puff = smooth(edge, edge + 0.22, n);
            let alpha = (puff * 0.92).max(sheet * (0.9 + 0.1 * puff));
            let thick = smooth(edge + 0.08, edge + 0.35, n);
            let shade = 255 - (thick * 75.0 + sheet * (1.0 - n) * 90.0) as u8;
            [shade, shade, shade, (alpha * 255.0) as u8]
        })
        .collect()
}

fn spawn_shells(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let noise = cloud_noise();
    let mut image = Image::new(
        Extent3d {
            width: CLOUD_TEXELS as u32,
            height: CLOUD_TEXELS as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        cloud_picture(&noise, 0.0),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    let image = images.add(image);

    let star = materials.add(shell_material(AlphaMode::Add));
    let puffs = materials.add(StandardMaterial {
        base_color_texture: Some(image.clone()),
        ..shell_material(AlphaMode::Blend)
    });
    let shell = |mesh, material| {
        (
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::default(),
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
        )
    };
    commands.spawn((Stars(star.clone()), shell(meshes.add(stars()), star)));
    commands.spawn((
        Clouds {
            material: puffs.clone(),
            image,
            noise,
            drawn: 0.0,
        },
        shell(meshes.add(dome(CLOUDS_AT)), puffs),
    ));
}

/// Cloud colour on screen: white by day, rosy when low, dark blue at night, and
/// heavier when it rains.
fn cloud_colour(day: f32, golden: f32, rain: f32) -> Vec3 {
    let lit = Vec3::new(0.82, 0.85, 0.9)
        .lerp(Vec3::new(1.7, 0.95, 0.62), golden)
        .lerp(Vec3::new(0.3, 0.34, 0.41), rain);
    Vec3::new(0.012, 0.018, 0.038).lerp(lit, day)
}

fn sky_shells(
    timeline: Res<Timeline>,
    mood: Res<Mood>,
    camera: Single<&Transform, With<MainCamera>>,
    mut stars: Single<(&Stars, &mut Transform), Without<MainCamera>>,
    mut clouds: Single<(&mut Clouds, &mut Transform), (Without<MainCamera>, Without<Stars>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let now = timeline.now();
    let eye = camera.translation;
    let look = sun::look(sun::sun_direction(now), mood.cloud, mood.racing);
    let grey = sun::overcast(mood.cloud);
    let rain = (mood.rain_um_h / 1_000.0).min(1.0);
    let base = cloud_colour(look.day, look.golden, rain);
    let turn = (now.rem_euclid(1_440.0) / 1_440.0) as f32 * TAU;

    let (star_material, star_at) = &mut *stars;
    star_at.translation = eye;
    // The celestial pole stands north, as high as the latitude.
    star_at.rotation = Quat::from_axis_angle(Vec3::new(0.0, 0.743, -0.669).normalize(), -turn);
    if let Some(mut m) = materials.get_mut(&star_material.0) {
        let shine = (1.0 - look.day).powi(3) * (1.0 - grey) * 0.9;
        m.base_color = Color::linear_rgb(shine, shine, shine);
    }

    let (clouds, clouds_at) = &mut *clouds;
    clouds_at.translation = eye;
    if (mood.cloud - clouds.drawn).abs() > REDRAW {
        clouds.drawn = mood.cloud;
        if let Some(mut image) = images.get_mut(&clouds.image) {
            image.data = Some(cloud_picture(&clouds.noise, clouds.drawn));
        }
    }
    let drift = (now / 1_440.0 * DRIFT_PER_DAY).fract() as f32;
    if let Some(mut m) = materials.get_mut(&clouds.material) {
        m.base_color = colour(base * (1.0 - 0.2 * grey));
        m.uv_transform = Affine2::from_translation(Vec2::new(drift, 0.0));
    }
}

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Mood>()
            .add_systems(Startup, (spawn_lights, spawn_shells, rain::spawn))
            .add_systems(PostStartup, dress_camera)
            .add_systems(
                Update,
                (ease, light, shadows, sky_shells, rain::fall)
                    .chain()
                    .in_set(Phase::Show),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_cover_shows_in_the_picture_and_the_haze() {
        let noise = cloud_noise();
        let covered = |cover| {
            cloud_picture(&noise, cover)
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 127)
                .count() as f32
                / noise.len() as f32
        };
        assert!(covered(0.0) < 0.02);
        assert!(covered(0.4) < covered(0.95) && covered(0.95) > 0.7);
        assert!(haze_density(0.95, 3_000.0) > 4.0 * haze_density(0.2, 0.0));
    }
}
