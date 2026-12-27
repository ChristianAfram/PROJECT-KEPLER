//! Where the sun stands over the planet, by the sim's calendar, and how far
//! each season's weather is heard today. Pure functions.
//!
//! The clock's hour is that of the meridian the first village stands on.

use std::f64::consts::TAU;

use bevy::math::DVec3;
use kepler_sim::clock::{DAY, HOUR, YEAR};

const AXIS_TILT: f64 = 23.44;
/// Days from the winter solstice to the new year, as for the village's sun.
const SOLSTICE_LEAD: f64 = 10.0;
/// The middle days of spring, summer, autumn and winter.
const MIDDLES: [f64; 4] = [105.0, 195.0, 285.0, 15.0];

fn day(minutes: f64) -> f64 {
    minutes.rem_euclid(YEAR as f64) / DAY as f64
}

/// Unit vector towards the sun in the planet's frame. `meridian` is the
/// longitude, in radians, whose noon is the clock's.
pub fn direction(minutes: f64, meridian: f64) -> DVec3 {
    let year = (YEAR / DAY) as f64;
    let tilt = -AXIS_TILT.to_radians() * (TAU * (day(minutes) + SOLSTICE_LEAD) / year).cos();
    let hour = minutes.rem_euclid(DAY as f64) / HOUR as f64;
    let longitude = meridian - TAU * (hour - 12.0) / 24.0;
    let (sin, cos) = longitude.sin_cos();
    DVec3::new(tilt.cos() * cos, tilt.cos() * sin, tilt.sin())
}

/// Shares of spring, summer, autumn and winter; they add up to 1.
pub fn seasons(minutes: f64) -> [f32; 4] {
    let year = (YEAR / DAY) as f64;
    let apart = year / 4.0;
    let today = day(minutes);
    MIDDLES.map(|middle| {
        let off = (today - middle + year / 2.0).rem_euclid(year) - year / 2.0;
        (1.0 - off.abs() / apart).max(0.0) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kepler_sim::clock::MONTH;

    #[test]
    fn noon_is_over_the_meridian_and_summer_tips_north() {
        let noon = (12 * HOUR) as f64 + (5 * MONTH) as f64 + (20 * DAY) as f64;
        let sun = direction(noon, 0.5);
        assert!((sun.y.atan2(sun.x) - 0.5).abs() < 1e-9);
        assert!(sun.z > 0.38, "{sun}");
        let midnight = direction(noon + 12.0 * HOUR as f64, 0.5);
        assert!(midnight.x * sun.x + midnight.y * sun.y < 0.0);
    }

    #[test]
    fn the_seasons_add_up_and_each_has_its_middle() {
        for day in 0..360 {
            let weights = seasons((day * DAY) as f64);
            assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{day}");
        }
        assert_eq!(seasons((105 * DAY) as f64), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(seasons((15 * DAY) as f64), [0.0, 0.0, 0.0, 1.0]);
    }
}
