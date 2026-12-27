//! Sky and air: sun, moonlight, clouds, haze, mist, rain and snow, all driven by
//! the sim.
//!
//! - The sun is a `DirectionalLight` placed from `Timeline::now()` for a site at
//!   48 degrees north; Bevy's `Atmosphere` colours the sky, filters the light and
//!   lights the shaded sides.
//! - Exposure opens as the sun goes down, so noon, the golden hours and a moonlit
//!   night are all readable. The moon and stars are decoration.
//! - `air.rs` draws the rest over the frame. `cloud` greys sun and sky and sets
//!   how much of the sky the clouds take (their shapes are decoration);
//!   `rain_um_h` above zero shows rain (snow when freezing) and thickens the
//!   haze. Mist on cool mornings is decoration keyed to the sim's temperature.
//! - Weather changes ease over a second or two of real time; night is lifted as
//!   the speed rises so that days do not strobe.
//! - Behind the title, where nobody asks the hour, it is always the evening of
//!   the sim's day with the sun low: `clock`.
//! - How dusty, clear or misty the air of a land is stands in `scans/biome.rs`;
//!   where it never snows, what falls in frost is drawn as rain.

mod air;
mod lightning;
mod noise;
mod rain;
pub mod sun;

pub use rain::snowiness;
pub use sun::sun_direction;

use std::f32::consts::TAU;

use bevy::camera::Exposure;
use bevy::diagnostic::FrameCount;
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::{
    Atmosphere, CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap, SunDisk,
};
use bevy::prelude::*;
use bevy::render::view::ColorGrading;
use kepler_sim::valley::Valley;

use crate::bridge::{Phase, Timeline};
use crate::camera::{MainCamera, Rig};
use crate::moving::{Leave, Visited, forget};
use crate::quality::Setting;
use crate::scans::biome::Biome;
use crate::screen::Screen;
use crate::space;
use air::Air;
use lightning::Flash;
use sun::{Look, elevation_deg, smooth};

/// A little contrast, as a photograph has over the flat AgX curve.
const CONTRAST: f32 = 1.24;
/// Gain of the darkest tones, so that deep shade reaches towards black.
const SHADE: f32 = 0.82;
/// Under rain the eye does not open as far as under a dry grey sky, in exposure
/// steps, and the wet shows its darks: more contrast.
const RAIN_EV: f32 = 0.55;
const RAIN_CONTRAST: f32 = 0.14;
/// A faint light behind what is looked at, at night only, so that people and
/// roofs stand out against the dark by their edges: its strength in lux, how far
/// to the side of the far end of the view it stands (radians) and how high.
const RIM_LUX: f32 = 95.0;
const RIM_SIDE: f32 = 0.7;
const RIM_HIGH: f32 = 0.42;
/// How quickly weather on screen catches up with the sim, 1/s.
const EASE: f32 = 1.8;
/// Speeds between which the night is gradually lifted.
const RACING: (f32, f32) = (5.0, 100.0);
/// Haze per metre: clear air, extra under full cloud, extra in pouring rain.
const HAZE_CLEAR: f32 = 2.6e-5;
const HAZE_CLOUD: f32 = 1.6e-5;
const HAZE_RAIN: f32 = 5.0e-4;
/// The atmosphere is stretched by this, which thins the blue veil over distant
/// land to suit a valley that is looked at from tens of kilometres away.
const AIR_STRETCH: f32 = 11.0;
/// Haze never exceeds this over the distance to what is looked at.
const HAZE_MOST: f32 = 0.28;
/// Valley mist: how far over the river it is thickest and how quickly it thins
/// upwards, metres, and the most it takes per metre.
const MIST_OVER_M: f32 = 0.5;
const MIST_DEPTH: f32 = 5.5;
const MIST_MOST: f32 = 0.0055;
/// Exposure steps taken off in the dark between two shots of the title.
const DARK_EV: f32 = 9.0;
/// Metres the clouds travel per sim minute, east and south.
const WIND: Vec2 = Vec2::new(9.0, 3.0);
/// The cloud pictures repeat over this many metres, as in `air.wesl`.
const MAP_M: f64 = 14_000.0;
/// Rain and snow fall, in picture heights per second, and where that wraps.
const RAIN_FALL: f32 = 1.3;
const SNOW_FALL: f32 = 0.07;
const FALL_WRAP: f32 = 64.0;
/// Cloud cover between which broken cloud closes into one sheet.
const SHEET: (f32, f32) = (0.68, 0.95);
/// How much of the light a cloud's shadow takes on a clear day.
const CLOUD_SHADOW: f32 = 0.42;

/// The light, the air and the eye of the village's picture, for whoever draws the same
/// land in another way: the planet's ground close by (`globe/tone.wesl`). Nothing here
/// is set, it is read from what the lights, the camera and [`Air`] were given.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    /// What a white level face sends to the eye for a sun straight above it.
    pub sun: Vec3,
    /// And what it sends from the whole sky.
    pub sky: Vec3,
    pub saturation: f32,
    pub contrast: f32,
    /// Colour of the haze, and how much of it a metre at the square adds.
    pub haze: Vec4,
    /// Metres over which it thins to a third.
    pub haze_height: f32,
}

/// Optical depth of the air from the top down, by colour: `approximate`, after the
/// Earth's.
const DEPTH: Vec3 = Vec3::new(0.055, 0.105, 0.235);
/// The clear sky's light on level ground as a share of the sun's above the air.
const SKYLIGHT: Vec3 = Vec3::new(0.055, 0.075, 0.105);
/// What the rest of the way to the screen does to the ground, small shades and the air's
/// own blue among it: the share of the light, and of the haze. Measured in two pictures
/// of one land, `approximate`.
const SHADED: Vec3 = Vec3::new(0.82, 0.87, 0.89);
const AERIAL: f32 = 2.1;

fn tell(
    sun: Single<(&DirectionalLight, &Transform), With<Sun>>,
    ambient: Res<GlobalAmbientLight>,
    camera: Single<(&Exposure, &ColorGrading, &Air), With<MainCamera>>,
    mut seen: ResMut<Seen>,
) {
    let ((sun, at), (exposure, grading, air)) = (sun.into_inner(), camera.into_inner());
    let high = at.back().y;
    let rgb = |c: Color| {
        let c = c.to_linear();
        Vec3::new(c.red, c.green, c.blue)
    };
    let to_eye = exposure.exposure() * grading.global.exposure.exp2();
    let above = rgb(sun.color) * sun.illuminance / std::f32::consts::PI * to_eye;
    let through = (-DEPTH / high.max(0.04)).map(f32::exp);
    let day = smooth(-0.1, 0.25, high);
    seen.set_if_neq(Seen {
        sun: above * SHADED * through * smooth(-0.02, 0.05, high),
        sky: above * SKYLIGHT * day + rgb(ambient.color) * ambient.brightness * to_eye,
        saturation: grading.global.post_saturation,
        contrast: grading.midtones.contrast,
        haze: air.haze.truncate().extend(AERIAL * air.haze.w),
        haze_height: air.mist.w,
    });
}

/// The weather as shown: the sim's, eased.
#[derive(Resource, Default)]
struct Mood {
    cloud: f32,
    rain_um_h: f32,
    snow: f32,
    racing: f32,
    daylight: f32,
    /// Picture heights the rain has fallen, wrapped.
    fallen: f32,
    /// False until the first frame has taken the sim's values as they are.
    started: bool,
}

#[derive(Component)]
struct Sun;

#[derive(Component)]
struct Moon;

#[derive(Component)]
struct Rim;

/// Towards the rim light of a camera that looks along `forward`.
fn rim_direction(forward: Vec3) -> Vec3 {
    let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::NEG_Z);
    let turned = Quat::from_rotation_y(RIM_SIDE) * flat;
    (turned + Vec3::Y * RIM_HIGH).normalize()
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
    let snowing = rain::snowiness(timeline.world().homeland, weather.temperature_c);
    mood.snow = mood.snow.lerp(snowing, t);
    let racing = smooth(RACING.0, RACING.1, timeline.speed() as f32);
    mood.racing = mood.racing.lerp(racing, t);
    let rate = RAIN_FALL.lerp(SNOW_FALL, mood.snow);
    mood.fallen = (mood.fallen + time.delta_secs().min(0.1) * rate) % FALL_WRAP;
}

/// The moment whose sky is shown.
fn clock(timeline: &Timeline, screen: Option<&Screen>) -> f64 {
    let now = timeline.now();
    if screen == Some(&Screen::Title) {
        sun::golden(now)
    } else {
        now
    }
}

/// Height of the river by the village, where the land's cold air gathers.
fn lowest(valley: &Valley) -> f32 {
    let river = valley.river.iter().map(|p| space::ground(valley, *p));
    river
        .min_by(|a, b| a.with_y(0.0).length().total_cmp(&b.with_y(0.0).length()))
        .map_or(0.0, |at| at.y)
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
            contact_shadows_enabled: true,
            shadow_normal_bias: 1.2,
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
            angular_size: 0.0095,
            intensity: 0.2,
        },
        Transform::default(),
    ));
    commands.spawn((
        Rim,
        DirectionalLight {
            color: Color::linear_rgb(0.5, 0.66, 1.0),
            illuminance: 0.0,
            ..default()
        },
        Transform::default(),
    ));
}

fn dress_camera(mut commands: Commands, camera: Single<Entity, With<MainCamera>>) {
    commands
        .entity(*camera)
        .insert((ColorGrading::default(), Air::default()));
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
        Vec3::new(0.40, 0.52, 0.68).lerp(Vec3::new(0.62, 0.45, 0.36), 0.7 * look.golden * look.day);
    let lit = clear.lerp(Vec3::new(0.42, 0.45, 0.50), sun::overcast(cloud));
    Vec3::new(0.006, 0.010, 0.022).lerp(lit, look.day)
}

type RimOnly = (With<Rim>, Without<Sun>, Without<Moon>);

fn light(
    timeline: Res<Timeline>,
    screen: Option<Res<Screen>>,
    rig: Res<Rig>,
    mut mood: ResMut<Mood>,
    mut sun: Single<(&mut DirectionalLight, &mut Transform), (With<Sun>, Without<Moon>)>,
    mut moon: Single<(&mut DirectionalLight, &mut Transform), (With<Moon>, Without<Sun>)>,
    mut rim: Single<(&mut DirectionalLight, &mut Transform), RimOnly>,
    eye: Single<&Transform, (With<MainCamera>, Without<DirectionalLight>)>,
    mut ambient: ResMut<GlobalAmbientLight>,
    camera: Single<(&mut Exposure, &mut ColorGrading), With<MainCamera>>,
) {
    let now = clock(&timeline, screen.as_deref());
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

    let (rim_light, rim_at) = &mut *rim;
    rim_light.illuminance = if look.moon_lux > 0.0 { RIM_LUX } else { 0.0 };
    rim_at.look_to(-rim_direction(*eye.forward()), Vec3::Y);

    ambient.color = colour(look.fill_colour);
    ambient.brightness = look.fill;

    let (mut exposure, mut grading) = camera.into_inner();
    grading.global.exposure = -DARK_EV * (1.0 - rig.light());
    let wet = rain::share(mood.rain_um_h) * look.day;
    grading.midtones.contrast = CONTRAST + RAIN_CONTRAST * wet;
    grading.shadows.gain = SHADE;
    grading.global.post_saturation = look.saturation;
    grading.global.temperature = look.temperature;
    exposure.ev100 = look.ev100 + RAIN_EV * wet;
}

/// Light on the clouds, from the sky on their tops and on their bases.
fn cloud_light(towards: Vec3, look: &Look, grey: f32, rain: f32) -> (Vec3, Vec3, Vec3) {
    let elevation = elevation_deg(towards);
    // The long way through the air takes the blue out of a low sun.
    let way = 1.0 / (towards.y.max(0.0) + 0.07) - 1.0 / 1.07;
    let low = Vec3::new(
        (-0.018 * way).exp(),
        (-0.052 * way).exp(),
        (-0.11 * way).exp(),
    );
    let direct = low * 1.1 * smooth(-5.0, 3.0, elevation) * (1.0 - 0.75 * grey);
    let moon = Vec3::new(0.022, 0.030, 0.052) * (1.0 - look.day) * (1.0 - grey);
    let dark = 1.0 - 0.5 * rain;
    let night = Vec3::new(0.012, 0.017, 0.035);
    let above = Vec3::new(0.40, 0.50, 0.72)
        .lerp(Vec3::new(0.52, 0.48, 0.64), 0.6 * look.golden)
        .lerp(Vec3::new(0.66, 0.69, 0.74), grey)
        * dark;
    let below = Vec3::new(0.27, 0.32, 0.44).lerp(Vec3::new(0.50, 0.52, 0.56), grey) * dark;
    (
        direct * dark + moon,
        night.lerp(above, look.day),
        night.lerp(below, look.day),
    )
}

/// How thick the mist lies: after cool nights, until the sun is well up.
fn mistiness(hour: f32, temperature_c: f32, rain_share: f32) -> f32 {
    let morning = smooth(2.0, 5.0, hour) * (1.0 - smooth(7.0, 10.0, hour));
    let cool = 1.0 - smooth(4.0, 13.0, temperature_c);
    morning * cool * (1.0 - rain_share)
}

fn air(
    time: Res<Time<Real>>,
    frame: Res<FrameCount>,
    timeline: Res<Timeline>,
    screen: Option<Res<Screen>>,
    mood: Res<Mood>,
    flash: Res<Flash>,
    rig: Res<Rig>,
    mut river: Local<Visited<Option<f32>>>,
    camera: Single<(&Camera, &Transform, &Projection, &mut Air), With<MainCamera>>,
) {
    let (camera, eye, projection, mut air) = camera.into_inner();
    let Projection::Perspective(lens) = projection else {
        return;
    };
    let now = clock(&timeline, screen.as_deref());
    let towards_sun = sun::sun_direction(now);
    let by_day = towards_sun.y > -0.08;
    let light = if by_day {
        towards_sun
    } else {
        sun::moon_direction(now)
    };
    let look = sun::look(towards_sun, mood.cloud, mood.racing);
    let grey = sun::overcast(mood.cloud);
    let rain = rain::share(mood.rain_um_h);
    let sheet = smooth(SHEET.0, SHEET.1, mood.cloud);
    let (sunlit, above, below) = cloud_light(towards_sun, &look, sheet, rain);
    // Lightning lights the clouds from within.
    let lit = Vec3::new(1.4, 1.55, 2.0) * flash.0;
    let (above, below) = (above + lit, below + 1.5 * lit);
    let haze = haze_density(mood.cloud, mood.rain_um_h) * (1.0 + 0.25 * look.golden * (1.0 - grey));
    let land = Biome::of(timeline.world().homeland).air;
    let haze = (haze * land.haze).min(HAZE_MOST * land.haze.max(1.0).sqrt() / rig.distance());
    let glow = Vec3::new(0.22, 0.13, 0.05) * (look.golden + 0.15 * look.day) * (1.0 - grey);
    let hour = (now.rem_euclid(1_440.0) / 60.0) as f32;
    let temperature = timeline.world().weather.temperature_c as f32;
    let mist = MIST_MOST * mistiness(hour, temperature, rain) * land.mist;
    let valley = timeline.valley();
    let river = *river.of(&timeline).get_or_insert_with(|| lowest(valley));
    let horizon_colour = horizon(&look, mood.cloud) * Vec3::from(land.horizon);
    let wind = |speed: f32| (now * f64::from(speed)).rem_euclid(MAP_M) as f32;
    let tan_up = (lens.fov * 0.5).tan();
    let height = camera
        .physical_viewport_size()
        .map_or(900.0, |size| size.y as f32);
    let shadow = CLOUD_SHADOW
        * smooth(2.0, 12.0, elevation_deg(towards_sun))
        * (1.0 - sheet)
        * smooth(0.02, 0.15, mood.cloud);
    let turn = (now.rem_euclid(1_440.0) / 1_440.0) as f32 * TAU;

    *air = Air {
        eye: eye.translation.extend(lens.near),
        forward: eye.forward().extend((frame.0 % 64) as f32),
        right: (*eye.right() * tan_up * lens.aspect_ratio).extend(time.elapsed_secs_wrapped()),
        up: (*eye.up() * tan_up).extend(mood.cloud),
        sun: light.extend(sheet),
        sunlit: sunlit.extend(shadow),
        above: above.extend((1.0 - look.day).powi(3) * (1.0 - grey)),
        below: below.extend(rain),
        // Rain takes the brightness out of the distance.
        haze: (horizon_colour * (1.0 - 0.34 * rain)).extend(haze),
        glow: glow.extend(turn),
        mist: Vec4::new(river + MIST_OVER_M, MIST_DEPTH, mist, land.haze_height),
        drift: Vec4::new(wind(WIND.x), wind(WIND.y), mood.fallen, mood.snow),
        weather: Vec4::new(
            rain,
            mood.daylight,
            lens.fov / height,
            land.veil * mood.daylight,
        ),
        // Set by `air`, from the quality level.
        march: air.march,
    };
}

/// Shadow cascades that cover what the eye can make out from where it is: the
/// first holds what is looked at, sharply, the last reaches to the hills.
fn shadow_reach(distance: f32) -> (f32, f32) {
    let first = (distance * 1.2).max(30.0);
    let farthest = (distance * 10.0).clamp(2_000.0, 60_000.0);
    (first, farthest)
}

fn shadows(
    mut commands: Commands,
    rig: Res<Rig>,
    setting: Res<Setting>,
    mut map: ResMut<DirectionalLightShadowMap>,
    lights: Query<Entity, With<DirectionalLight>>,
    mut built_for: Local<(f32, usize)>,
) {
    let levers = setting.levers();
    if map.size != levers.shadow_map {
        map.size = levers.shadow_map;
    }
    let distance = rig.distance();
    let (built_at, cascades) = *built_for;
    if cascades == levers.cascades && (distance / built_at.max(1.0) - 1.0).abs() < 0.15 {
        return;
    }
    *built_for = (distance, levers.cascades);
    let (first, farthest) = shadow_reach(distance);
    let cascades: CascadeShadowConfig = CascadeShadowConfigBuilder {
        num_cascades: levers.cascades,
        minimum_distance: 0.5,
        maximum_distance: farthest,
        first_cascade_far_bound: first.min(farthest * 0.5),
        overlap_proportion: 0.2,
    }
    .build();
    for light in &lights {
        commands.entity(light).insert(cascades.clone());
    }
}

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        lightning::register(app);
        app.add_plugins(air::AirPlugin)
            .init_resource::<Mood>()
            .init_resource::<Seen>()
            .add_systems(Leave, forget::<Mood>)
            .add_systems(Startup, spawn_lights)
            .add_systems(PostStartup, dress_camera)
            .add_systems(
                Update,
                (ease, light, shadows, air, tell)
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
        let map = noise::cloud_map();
        let texels = map.as_chunks::<2>().0;
        let covered = |cover| {
            texels
                .iter()
                .filter(|t| noise::footprint(f32::from(t[0]) / 255.0, cover) > 0.15)
                .count() as f32
                / texels.len() as f32
        };
        assert!(covered(0.0) < 0.02);
        assert!(covered(0.4) < covered(0.95) && covered(0.95) > 0.7);
        assert!((covered(0.4) - 0.4).abs() < 0.08, "{}", covered(0.4));
        assert!(haze_density(0.95, 3_000.0) > 4.0 * haze_density(0.2, 0.0));
    }

    #[test]
    fn the_rim_light_stands_beyond_what_is_looked_at() {
        for forward in [Vec3::NEG_Z, Vec3::new(1.0, -0.8, 0.3), Vec3::NEG_Y] {
            let from = rim_direction(forward.normalize());
            let flat = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::NEG_Z);
            assert!(from.dot(flat) > 0.5 && from.y > 0.2, "{from}");
        }
    }

    #[test]
    fn mist_gathers_below_the_village() {
        for land in kepler_sim::Homeland::ALL {
            let floor = lowest(&Valley::generate_in(land, 7));
            println!("{land}: the river lies at {floor} m");
            assert!(floor < 0.0 && floor > -60.0, "{land}: {floor}");
        }
    }

    #[test]
    fn mist_lies_on_cool_mornings_only() {
        assert!(mistiness(6.0, 3.0, 0.0) > 0.9);
        assert!(mistiness(14.0, 3.0, 0.0) == 0.0);
        assert!(mistiness(6.0, 18.0, 0.0) == 0.0);
    }
}
