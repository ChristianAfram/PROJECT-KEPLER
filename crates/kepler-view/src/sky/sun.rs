//! Where the sun and moon stand, and what light that makes. Pure functions.

use std::f32::consts::TAU;

use bevy::math::{FloatExt, Vec3};
use kepler_sim::clock::{DAY, HOUR, YEAR};

/// Degrees north. The valley's climate is that of central Europe.
const LATITUDE: f32 = 48.0;
const AXIS_TILT: f32 = 23.44;
/// Days from the winter solstice to the new year.
const SOLSTICE_LEAD: f32 = 10.0;
/// The moon never hangs lower than this (sine of elevation), so nights stay readable.
const MOON_LOWEST: f32 = 0.35;

/// Exposure against sun elevation in degrees: the eye opening as light goes. By
/// day it shows a grey card on sunlit ground as grey; from sunset on it lags
/// behind the failing light, by three steps in the end, and night is dark.
const EV100: [(f32, f32); 7] = [
    (-12.0, 4.9),
    (-9.0, 5.0),
    (-5.0, 6.4),
    (0.0, 9.8),
    (6.0, 11.2),
    (18.0, 12.8),
    (45.0, 14.4),
];
/// Exposure steps opened under a full overcast, as the eye would.
const OVERCAST_EV: f32 = 0.8;
/// And so much more while the sun behind it is high: a cloudy noon is a third as
/// bright as a clear one, and nobody sees it as dusk.
const HIGH_OVERCAST_EV: f32 = 0.7;
/// Exposure steps taken off at night when time races, to soften day and night.
const RACING_NIGHT_EV: f32 = 0.8;

/// Cloud below this leaves the sun alone; above the second value it is overcast.
const OVERCAST: (f32, f32) = (0.55, 0.95);
/// Share of the sun a full overcast takes away.
const OVERCAST_LOSS: f32 = 0.93;
/// The sun before the air filters it, lux.
const SUNLIGHT: f32 = 130_000.0;
const MOONLIGHT: f32 = 75.0;
/// Fill from the whole grey sky when overcast at noon, cd/m2.
/// What that makes of the clouds on screen is what `sky` draws, or the ground
/// would be lit by another sky than the one above it.
const GREY_SKY: f32 = 9_000.0;
/// Stars and the glow of the air, cd/m2: more than there is, so that the eye can
/// find its way. A clear day has no such fill; its sky is worked out.
const NIGHT_FILL: f32 = 2.2;
/// Cool fill in the shade while the sun is low, cd/m2. Not physics, that sky is
/// worked out: an eye used to golden light sees the shade bluer than it is.
const LOW_SUN_FILL: f32 = 320.0;
/// The same under a high sun, so that a face turned from it is still a face.
const HIGH_SUN_FILL: f32 = 2_400.0;
/// The hue of the fill by night, by a low sun, by a high one and under cloud. The
/// shade of a clear noon is lit by the blue half of the sky.
const NIGHT_HUE: Vec3 = Vec3::new(0.27, 0.47, 1.0);
const LOW_SUN_HUE: Vec3 = Vec3::new(0.55, 0.7, 1.0);
const HIGH_SUN_HUE: Vec3 = Vec3::new(0.40, 0.62, 1.0);
const GREY_HUE: Vec3 = Vec3::new(0.72, 0.78, 0.86);
/// Noon a touch cooler than it is. The light on open ground comes out neutral, but
/// the scanned soil is brown and fills half the picture.
const NOON: Vec3 = Vec3::new(0.98, 1.0, 1.03);

/// Unit vector towards the sun in render space (x east, y up, -z north).
/// `minutes` is sim time, fraction included.
pub fn sun_direction(minutes: f64) -> Vec3 {
    let day = (minutes.rem_euclid(YEAR as f64) / DAY as f64) as f32;
    let hour = (minutes.rem_euclid(DAY as f64) / HOUR as f64) as f32;
    let year = (YEAR / DAY) as f32;
    let tilt = -AXIS_TILT.to_radians() * (TAU * (day + SOLSTICE_LEAD) / year).cos();
    let turn = TAU * (hour - 12.0) / 24.0;
    let lat = LATITUDE.to_radians();
    let east = -tilt.cos() * turn.sin();
    let north = lat.cos() * tilt.sin() - lat.sin() * tilt.cos() * turn.cos();
    let up = lat.sin() * tilt.sin() + lat.cos() * tilt.cos() * turn.cos();
    Vec3::new(east, up, -north).normalize()
}

/// The sim has no moon; this one is decoration, always up when the sun is not.
pub fn moon_direction(minutes: f64) -> Vec3 {
    let mut at = sun_direction(minutes + (DAY / 2) as f64);
    at.y = at.y.max(MOON_LOWEST);
    at.normalize()
}

/// The same day in its last golden light, for the title.
pub fn golden(minutes: f64) -> f64 {
    const HIGH_DEG: f32 = 9.0;
    let day = DAY as f64;
    let midnight = (minutes / day).floor() * day;
    let noon = midnight + day / 2.0;
    (0..DAY / 4)
        .map(|k| noon + (2 * k) as f64)
        .find(|at| elevation_deg(sun_direction(*at)) < HIGH_DEG)
        .unwrap_or(noon)
}

pub fn elevation_deg(direction: Vec3) -> f32 {
    direction.y.clamp(-1.0, 1.0).asin().to_degrees()
}

pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn curve(points: &[(f32, f32)], x: f32) -> f32 {
    let next = points.iter().position(|p| p.0 > x);
    match next {
        Some(0) => points[0].1,
        None => points[points.len() - 1].1,
        Some(i) => {
            let (a, b) = (points[i - 1], points[i]);
            a.1.lerp(b.1, (x - a.0) / (b.0 - a.0))
        }
    }
}

/// How overcast the sky is, 0..=1, from the sim's cloud cover.
pub fn overcast(cloud: f32) -> f32 {
    smooth(OVERCAST.0, OVERCAST.1, cloud)
}

/// Everything the lights and the camera are set to.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub ev100: f32,
    pub sun_lux: f32,
    /// Linear RGB.
    pub sun_colour: Vec3,
    pub moon_lux: f32,
    pub fill: f32,
    pub fill_colour: Vec3,
    /// 0 at night, 1 in full day.
    pub day: f32,
    /// 1 in the golden hours.
    pub golden: f32,
    /// 1 while the sun stands high.
    pub high: f32,
    /// 1 under a closed sky.
    pub grey: f32,
}

/// `sun` points at the sun, `cloud` is 0..=1, `racing` 0..=1 for how fast time
/// runs.
pub fn look(sun: Vec3, cloud: f32, racing: f32) -> Look {
    let elevation = elevation_deg(sun);
    let grey = overcast(cloud);
    let day = smooth(-7.0, 9.0, elevation);
    let night = 1.0 - smooth(-9.0, -1.0, elevation);
    let high = smooth(6.0, 34.0, elevation);
    let golden = smooth(-6.0, 1.0, elevation) * (1.0 - high);
    // Mornings are rosy, evenings amber; east is +x.
    let evening = smooth(0.3, -0.3, sun.x);
    // A grey sky is only as bright as the sun behind it is high.
    let behind = (sun.y / 0.75).clamp(0.08, 1.0);
    let glow = Vec3::new(1.0, 0.88, 0.84).lerp(Vec3::new(1.0, 0.82, 0.71), evening);
    let warm = Vec3::ONE.lerp(NOON, high).lerp(glow, golden);
    let fill_colour = NIGHT_HUE
        .lerp(LOW_SUN_HUE.lerp(HIGH_SUN_HUE, high), day)
        .lerp(GREY_HUE, grey * day);
    Look {
        ev100: curve(&EV100, elevation)
            - RACING_NIGHT_EV * racing * night
            - (OVERCAST_EV + HIGH_OVERCAST_EV * high) * grey * day,
        sun_lux: SUNLIGHT * (1.0 - OVERCAST_LOSS * grey),
        sun_colour: warm.lerp(Vec3::new(0.8, 0.85, 0.92), grey),
        grey,
        moon_lux: MOONLIGHT * night * (1.0 - 0.6 * grey),
        fill: NIGHT_FILL * night
            + day * (LOW_SUN_FILL * golden + HIGH_SUN_FILL * high).lerp(GREY_SKY * behind, grey),
        fill_colour,
        day,
        golden,
        high,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minute of a day of the year (0 is 1 January) at an hour.
    fn at(day: i64, hour: i64) -> f64 {
        (day * DAY + hour * HOUR) as f64
    }

    #[test]
    fn rises_east_stands_south_and_sets_west() {
        let equinox = 80;
        let dawn = sun_direction(at(equinox, 6));
        let noon = sun_direction(at(equinox, 12));
        let dusk = sun_direction(at(equinox, 18));
        assert!(dawn.x > 0.95 && dawn.y.abs() < 0.05, "{dawn}");
        assert!(noon.z > 0.0 && noon.x.abs() < 0.01, "{noon}");
        assert!(dusk.x < -0.95 && dusk.y.abs() < 0.05, "{dusk}");
        for hour in 0..24 {
            assert!(sun_direction(at(equinox, hour)).y <= noon.y + 1e-6);
        }
        assert!(sun_direction(at(equinox, 0)).y < -0.5);
    }

    #[test]
    fn summer_is_higher_and_longer_than_winter() {
        let (summer, winter) = (171, 351);
        let high = |day| elevation_deg(sun_direction(at(day, 12)));
        assert!((high(summer) - 65.4).abs() < 1.0, "{}", high(summer));
        assert!((high(winter) - 18.6).abs() < 1.0, "{}", high(winter));
        let light = |day| {
            (0..24)
                .filter(|h| sun_direction(at(day, *h)).y > 0.0)
                .count()
        };
        assert!(light(summer) >= light(winter) + 6);
        assert!(sun_direction(at(summer, 0)).y < 0.0);
    }

    #[test]
    fn the_golden_hour_is_an_evening_of_the_same_day() {
        for day in (0..360).step_by(15) {
            let evening = golden(at(day, 3));
            assert!(evening > at(day, 12) && evening < at(day, 21));
            let sun = sun_direction(evening);
            assert!(
                (elevation_deg(sun) - 8.8).abs() < 0.4 && sun.x < 0.0,
                "{day}"
            );
        }
    }

    #[test]
    fn night_has_a_moon_and_cloud_takes_the_sun() {
        let at = |deg: f32| Vec3::new(0.0, deg.to_radians().sin(), deg.to_radians().cos());
        let midnight = look(at(-30.0), 0.0, 0.0);
        let noon = look(at(50.0), 0.0, 0.0);
        assert!(midnight.moon_lux > 0.0 && noon.moon_lux == 0.0);
        assert!(midnight.ev100 < noon.ev100 - 5.0);
        assert!(look(at(50.0), 1.0, 0.0).sun_lux < noon.sun_lux * 0.2);
        assert!(look(at(-30.0), 0.0, 1.0).ev100 < midnight.ev100);
        assert!(moon_direction(0.0).y >= 0.3);
    }
}
