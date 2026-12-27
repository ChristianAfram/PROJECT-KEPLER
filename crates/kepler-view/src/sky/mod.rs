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
//! - Far air takes the colour of the sky low over the land, warmer towards a low
//!   sun (`light::Horizon`). Lamps glow in rain and mist.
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

pub(crate) use air::air_pass;
pub use rain::snowiness;
pub use sun::sun_direction;

use std::f32::consts::{PI, TAU};

use bevy::camera::Exposure;
use bevy::diagnostic::FrameCount;
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::{
    Atmosphere, CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap, SunDisk,
};
use bevy::post_process::auto_exposure::AutoExposure;
use bevy::prelude::*;
use bevy::render::view::ColorGrading;
use kepler_sim::valley::Valley;

use crate::bridge::{Phase, Timeline};
use crate::camera::{MainCamera, Rig};
use crate::light::dome::Shine;
use crate::light::grade::{self, grade};
use crate::light::shafts::{Stuff, shafts};
use crate::light::{Daylight, Horizon, Relight};
use crate::moving::{Leave, Visited, forget};
use crate::quality::Setting;
use crate::scans::biome::Biome;
use crate::screen::Screen;
use crate::space;
use air::{Air, LAMPS};
use lightning::Flash;
use sun::{Look, elevation_deg, smooth};

/// A faint light behind what is looked at, at night only, so that people and
/// roofs stand out against the dark by their edges: its strength in lux, how far
/// to the side of the far end of the view it stands (radians) and how high. It
/// throws no shadow, so that any more of it greys the whole night.
const RIM_LUX: f32 = 9.0;
const RIM_SIDE: f32 = 0.7;
const RIM_HIGH: f32 = 0.42;
const MOON_COLOUR: Vec3 = Vec3::new(0.32, 0.52, 1.0);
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
/// How much of the hue of far air is that of the sky low over it; the rest is
/// chosen, cooler, or the hills turn green at sunset. The brightness is the sky's.
const AIR_HUE: f32 = 0.45;
/// Far air is never shown brighter than this; the sky about the sun is.
const BRIGHTEST_AIR: f32 = 0.9;
/// What wet air turns aside per metre near a lamp, in pouring rain and in thick
/// mist, and from how far such a glow is drawn.
const RAIN_TURNS: f32 = 0.0028;
const MIST_TURNS: f32 = 0.006;
const HALOS_TO_M: f32 = 160.0;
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
    /// Power, gain and lift by which the light is graded before the tone curve.
    pub curve: Vec3,
    /// Colour of the haze, and how much of it a metre at the square adds.
    pub haze: Vec4,
    /// Metres over which it thins to a third.
    pub haze_height: f32,
}

/// Optical depth of the air from the top down, by colour: `approximate`, after the
/// Earth's.
const DEPTH: Vec3 = Vec3::new(0.055, 0.105, 0.235);
/// What open land sends back of its light, by which the eye adapts.
const LAND: Vec3 = Vec3::new(0.13, 0.12, 0.07);
/// What the rest of the way to the screen does to the ground, small shades and the air's
/// own blue among it: the share of the light, and of the haze. Measured in two pictures
/// of one land, `approximate`.
const SHADED: Vec3 = Vec3::new(0.83, 0.79, 0.84);
const AERIAL: f32 = 2.1;

fn tell(
    sun: Single<(&DirectionalLight, &Transform), With<Sun>>,
    (daylight, low): (Res<Daylight>, Res<Horizon>),
    camera: Single<(&Exposure, &ColorGrading, &Air, Has<AutoExposure>), With<MainCamera>>,
    mut seen: ResMut<Seen>,
) {
    let ((sun, at), (exposure, grading, air, adapts)) = (sun.into_inner(), camera.into_inner());
    let high = at.back().y;
    let rgb = |c: Color| {
        let c = c.to_linear();
        Vec3::new(c.red, c.green, c.blue)
    };
    let set = exposure.exposure() * grading.global.exposure.exp2();
    let through = (-DEPTH / high.max(0.04)).map(f32::exp);
    let direct =
        rgb(sun.color) * sun.illuminance / PI * SHADED * through * smooth(-0.02, 0.05, high);
    let opens = if adapts {
        grade::adapted(&daylight, LAND * (direct * high.max(0.0) + low.level), set)
    } else {
        1.0
    };
    let to_eye = set * opens;
    let graded = grading.midtones;
    seen.set_if_neq(Seen {
        sun: direct * to_eye,
        sky: low.level * to_eye,
        saturation: grading.global.post_saturation,
        curve: Vec3::new(1.0 / graded.gamma, graded.gain, graded.lift),
        haze: (air.haze.truncate() * opens).extend(AERIAL * air.haze.w),
        haze_height: air.mist.w,
    });
}

/// How much of that the eye makes up for where cloud has taken most of the sun.
const EYE_IN_SHADE: f32 = 0.7;
/// By what share a closed sky is brighter than the clouds' own colours say while
/// the sun behind it is high, as the eye is opened by as much.
const BRIGHT_COVER: f32 = 0.5;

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
        shafts(),
        Transform::default(),
    ));
    commands.spawn((
        Moon,
        DirectionalLight {
            color: colour(MOON_COLOUR),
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

/// The part of the sky's light that far air shows: what the picture's own sky has
/// there is thinned the same way by `air.wesl`.
fn far_air(horizon: &Horizon, near: Vec3, scale: f32) -> (Vec3, Vec3) {
    let shown = |v: Vec3| (v * scale).min(Vec3::splat(BRIGHTEST_AIR));
    let aside = shown(horizon.aside);
    let aside = (near * (aside.y / near.y.max(1e-4))).lerp(aside, AIR_HUE);
    (aside, (shown(horizon.towards) - aside).max(Vec3::ZERO))
}

/// The nearest lamps that burn, and how strong they are as shown.
fn burning(lamps: &Lamps, eye: Vec3, scale: f32) -> (usize, [Vec4; LAMPS], [Vec4; LAMPS]) {
    let mut near: Vec<_> = lamps
        .iter()
        .filter(|(lamp, _, seen)| seen.get() && lamp.intensity > 0.0)
        .map(|(lamp, at, _)| (at.translation().distance_squared(eye), lamp, at))
        .filter(|(away, ..)| *away < HALOS_TO_M * HALOS_TO_M)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut places, mut lights) = ([Vec4::ZERO; LAMPS], [Vec4::ZERO; LAMPS]);
    for ((_, lamp, at), i) in near.iter().zip(0..LAMPS) {
        let hue = lamp.color.to_linear().to_vec3();
        // Candela, and once more over the sphere into which the air turns it.
        let strength = lamp.intensity / (4.0 * PI) / (4.0 * PI) * scale;
        places[i] = at.translation().extend(lamp.range);
        lights[i] = (hue * strength).extend(0.0);
    }
    (near.len().min(LAMPS), places, lights)
}

type Lamps<'w, 's> = Query<
    'w,
    's,
    (
        &'static PointLight,
        &'static GlobalTransform,
        &'static InheritedVisibility,
    ),
>;

/// The colour of the air near the horizon under cloud and by night, as it should
/// appear on screen.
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
    mut daylight: ResMut<Daylight>,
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

    // The light of the sky reaches the shade by way of `light`.
    ambient.brightness = 0.0;
    let shine = |towards: Vec3, lux: Vec3| (lux != Vec3::ZERO).then_some(Shine { towards, lux });
    daylight.set_if_neq(Daylight {
        sun: shine(towards_sun, look.sun_colour * look.sun_lux),
        moon: shine(towards_moon, MOON_COLOUR * look.moon_lux),
        cover: look.fill_colour * look.fill,
        closed: look.grey * look.day,
    });

    let (mut exposure, mut grading) = camera.into_inner();
    let wet = rain::share(mood.rain_um_h) * look.day;
    *grading = grade(&look, wet);
    grading.global.exposure = -DARK_EV * (1.0 - rig.light());
    exposure.ev100 = grade::exposure(&look, wet);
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
    let closed = Vec3::new(0.50, 0.52, 0.56) * (1.0 + BRIGHT_COVER * look.high);
    let below = Vec3::new(0.27, 0.32, 0.44).lerp(closed, grey) * dark;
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
    (low, lamps, mut stuff): (Res<Horizon>, Lamps, ResMut<Stuff>),
    mut river: Local<Visited<Option<f32>>>,
    camera: Single<(&Camera, &Transform, &Projection, &Exposure, &mut Air), With<MainCamera>>,
) {
    let (camera, eye, projection, exposure, mut air) = camera.into_inner();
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
    let hour = (now.rem_euclid(1_440.0) / 60.0) as f32;
    let temperature = timeline.world().weather.temperature_c as f32;
    let misty = mistiness(hour, temperature, rain) * land.mist;
    let mist = MIST_MOST * misty;
    stuff.set_if_neq(Stuff {
        mist: misty.min(1.0),
        dust: land.haze,
        wet: rain,
    });
    let valley = timeline.valley();
    let river = *river.of(&timeline).get_or_insert_with(|| lowest(valley));
    let scale = exposure.exposure();
    let near = horizon(&look, mood.cloud);
    let (aside, towards) = far_air(&low, near, scale);
    let clear = (1.0 - grey) * look.day;
    let horizon_colour = near.lerp(aside, clear) * Vec3::from(land.horizon);
    let glow = towards * clear;
    let turned = RAIN_TURNS * rain * (1.0 - mood.snow) + MIST_TURNS * misty;
    let (burn, places, lights) = if turned > 0.0 {
        burning(&lamps, eye.translation, scale)
    } else {
        default()
    };
    let wind = |speed: f32| (now * f64::from(speed)).rem_euclid(MAP_M) as f32;
    let tan_up = (lens.fov * 0.5).tan();
    let height = camera
        .physical_viewport_size()
        .map_or(900.0, |size| size.y as f32);
    let shadow = CLOUD_SHADOW
        * (1.0 - EYE_IN_SHADE * grey)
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
        // The first two are set by `air`, from the quality level.
        march: air.march.xy().extend(burn as f32).extend(turned),
        lamps: places,
        lamplight: lights,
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
            )
            // `light` sets the sun, `Relight` finds the sky it makes, `air` takes its haze
            // from that sky, and `tell` reports all three: last, so that the planet's
            // ground is lit by the sky of this very frame and not of the one before.
            .configure_sets(Update, Relight.after(light).before(air));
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

    /// What falls on the ground, as a grey card shows it: brightness on screen of
    /// a surface of this colour, before the tone curve, and the same after the
    /// grade.
    struct Shown {
        scale: f32,
        grading: ColorGrading,
        level: f32,
        sun: f32,
        sky: f32,
    }

    impl Shown {
        /// The sun this high in the south, under this much cloud.
        fn at(degrees: f32, cloud: f32) -> Self {
            let towards = crate::light::dome::at_height(degrees);
            let look = sun::look(towards, cloud, 0.0);
            // As in `light`: a sun that has set still lights the sky.
            let bodies = [
                Shine {
                    towards,
                    lux: look.sun_colour * look.sun_lux,
                },
                Shine {
                    towards: sun::moon_direction(0.0),
                    lux: MOON_COLOUR * look.moon_lux,
                },
            ];
            let dome = crate::light::dome::Dome::new(&bodies, look.fill_colour * look.fill);
            let bright = |v: Vec3| v.dot(Vec3::new(0.2126, 0.7152, 0.0722));
            let grey = smooth(SHEET.0, SHEET.1, cloud);
            let (_, _, below) = cloud_light(towards, &look, grey, 0.0);
            Self {
                scale: Exposure {
                    ev100: grade::exposure(&look, 0.0),
                }
                .exposure(),
                grading: grade(&look, 0.0),
                level: bright(dome.level()),
                sun: dome
                    .direct
                    .iter()
                    .map(|s| bright(s.lux) * s.towards.y / PI)
                    .sum(),
                sky: bright(below),
            }
        }

        /// Steps over a grey card of something on open, level ground, `sun` and
        /// `sky` being the shares of each that reach it.
        fn steps(&self, colour: f32, sun: f32, sky: f32) -> f32 {
            let light = (self.sun * sun + self.level * sky) * self.scale;
            self.of(colour * light)
        }

        fn of(&self, shown: f32) -> f32 {
            let part = self.grading.midtones;
            ((shown * part.gain + part.lift).powf(1.0 / part.gamma) / 0.18).log2()
        }
    }

    const GRASS: f32 = 0.11;
    const LIME: f32 = 0.72;
    const CARD: f32 = 0.18;

    #[test]
    fn a_clear_noon_has_the_steps_of_a_photograph() {
        let noon = Shown::at(60.0, 0.1);
        // Beside a house half the sky is hidden.
        let lit = noon.sun + noon.level;
        let shade = 0.5 * noon.level;
        println!("sun to shade 1:{:.1}", lit / shade);
        assert!((8.0..14.0).contains(&(lit / shade)));
        let shown = noon.steps(CARD, 1.0, 1.0) - noon.steps(CARD, 0.0, 0.5);
        println!(
            "shown {shown:.1} steps; card {:+.1}",
            noon.steps(CARD, 1.0, 1.0)
        );
        assert!((3.0..4.8).contains(&shown));
        assert!(noon.steps(CARD, 1.0, 1.0).abs() < 0.6);
        // White walls keep their detail, and so does the shade.
        assert!((1.5..3.5).contains(&noon.steps(LIME, 1.0, 1.0)));
        assert!(noon.steps(GRASS, 0.0, 0.5) > -6.0);
    }

    #[test]
    fn under_a_closed_sky_the_sky_is_the_brightest_thing() {
        let dull = Shown::at(60.0, 1.0);
        let grass = GRASS * (dull.sun + dull.level) * dull.scale;
        println!("sky to grass {:.1}:1", dull.sky / grass);
        assert!((4.5..8.0).contains(&(dull.sky / grass)));
        let wall = LIME * 0.6 * (dull.sun + dull.level) * dull.scale;
        assert!(wall < dull.sky, "{wall} {}", dull.sky);
        assert!(wall > 0.3 * dull.sky);
        // The clouds that are drawn are those that light the land.
        let drawn = dull.sky / (dull.level * dull.scale);
        assert!((0.7..1.4).contains(&drawn), "{drawn}");
    }

    #[test]
    fn night_is_dark_and_blue_and_does_not_brighten_after_dusk() {
        let night = Shown::at(-15.0, 0.1);
        let noon = Shown::at(60.0, 0.1);
        let under = noon.steps(GRASS, 1.0, 1.0) - night.steps(GRASS, 1.0, 1.0);
        println!("the meadow lies {under:.1} steps under noon");
        assert!((2.5..5.0).contains(&under));
        let mut before = f32::MAX;
        for degrees in [8.0, 3.0, -1.0, -4.0, -7.0, -10.0, -14.0] {
            let meadow = Shown::at(degrees, 0.1).steps(GRASS, 1.0, 1.0);
            println!("{degrees}: {meadow:+.1}");
            assert!(meadow < before + 0.2, "{degrees}");
            before = meadow;
        }
        // The light without shadows is the least of it.
        let level = RIM_LUX * rim_direction(Vec3::NEG_Z).y / PI;
        assert!(level < 0.3 * (night.sun + night.level), "{level}");
    }
}
