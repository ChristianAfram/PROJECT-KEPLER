//! The climate of one place, in the words of a homeland's fixed profile.
//!
//! `approximate`: a mean over many years, read from seasons that are one steady
//! state each. How much warmer the day is than the night, how often it rains and
//! how droughts come and go stay those of the homeland.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use super::Planet;
use super::climate::PER_METRE;
use super::sphere::Dir;
use crate::homeland::{self, Homeland};

/// Mean of a season over the height of the wave at its middle.
const SEASON_OF_WAVE: f64 = 4.0 / PI * std::f64::consts::FRAC_1_SQRT_2;
/// The day of the year on which it is coldest, as in the weather of a village.
const COLDEST_DAY: f64 = 15.0;
/// Days by which the ten days' mean crosses 0 C later than the year's wave does,
/// in spring and in autumn, as it does in the profile of the snow land.
const LATER: (f64, f64) = (8.4, 1.6);
/// And so much flatter it is than the wave.
const FLATTER: f64 = 0.985;

/// Seasons here are the place's own, spring first: summer is warm on both halves
/// of the planet. A village lives by this calendar and needs no other.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalClimate {
    /// Whether that calendar is half a year off the one of the north.
    pub southern: bool,
    /// Mean of each season, degrees C.
    pub warmth_c: [f64; 4],
    /// Millimetres in each season, the mean of dry and wet years.
    pub rain_mm: [f64; 4],
    /// The same in the terms of [`homeland::Climate`]: mean of the year, half the
    /// span between summer and winter.
    pub mean_c: f64,
    pub year_swing_c: f64,
    /// Rain of a year that is neither dry nor wet, micrometres.
    pub normal_year_um: f64,
    /// Factors on the rain of each season. They average 1.
    pub season_rain: [f64; 4],
    /// Days of the year on which winter ends and begins; `None` where the mean of
    /// some days never falls below 0 C. Only in the snow land does a village make
    /// events of it, though the woods freeze too.
    pub winter: Option<(i32, i32)>,
    pub off: Deviation,
}

/// How a place differs from the profile of its homeland.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deviation {
    /// Degrees C warmer over the year.
    pub warmer_c: f64,
    /// Degrees C more between the mean and midsummer.
    pub swing_c: f64,
    /// Times the rain of the profile.
    pub rain: f64,
    /// Each season's share of the rain, more than in the profile.
    pub season_rain: [f64; 4],
}

impl LocalClimate {
    fn new(southern: bool, warmth_c: [f64; 4], rain_mm: [f64; 4], homeland: Homeland) -> Self {
        let usual = &homeland.profile().climate;
        let mean_c = warmth_c.iter().sum::<f64>() / 4.0;
        // Near the equator the calendar's summer need not be the warm one.
        let year_swing_c = ((warmth_c[1] - warmth_c[3]) / 2.0 / SEASON_OF_WAVE).max(0.0);
        let year_mm = rain_mm.iter().sum::<f64>();
        let normal_year_um = year_mm * 1_000.0 / mean_of_regimes(usual);
        let season_rain = rain_mm.map(|r| {
            if year_mm > 0.0 {
                4.0 * r / year_mm
            } else {
                1.0
            }
        });
        let mut more = season_rain;
        for (now, was) in more.iter_mut().zip(usual.season_rain) {
            *now -= was;
        }
        Self {
            southern,
            warmth_c,
            rain_mm,
            mean_c,
            year_swing_c,
            normal_year_um,
            season_rain,
            winter: winter(mean_c, year_swing_c),
            off: Deviation {
                warmer_c: mean_c - usual.mean_c,
                swing_c: year_swing_c - usual.year_swing_c,
                rain: normal_year_um / usual.normal_year_um,
                season_rain: more,
            },
        }
    }
}

/// Rain of the mean year over that of a normal one.
fn mean_of_regimes(climate: &homeland::Climate) -> f64 {
    let shares: f64 = climate.regimes.iter().map(|r| r.share).sum();
    let rain: f64 = climate.regimes.iter().map(|r| r.share * r.rain).sum();
    rain / shares
}

pub(crate) fn winter(mean_c: f64, swing_c: f64) -> Option<(i32, i32)> {
    let swing_c = swing_c * FLATTER;
    if swing_c <= mean_c || swing_c <= 0.0 {
        return None;
    }
    let half = (mean_c / swing_c).max(-1.0).acos() / TAU * 360.0;
    let day = |d: f64| d.rem_euclid(360.0).round() as i32 % 360;
    Some((
        day(COLDEST_DAY + half + LATER.0),
        day(COLDEST_DAY - half + LATER.1),
    ))
}

impl Planet {
    /// The climate at a point so many metres above the sea, compared with that of
    /// a homeland.
    pub fn climate_at(&self, place: Dir, height: f64, homeland: Homeland) -> LocalClimate {
        let southern = self.is_southern(place);
        let (mut warmth, mut rain) = ([0.0; 4], [0.0; 4]);
        for (c, share) in self.sphere.around(place) {
            let i = c.index();
            // Warmth is compared at one height and rain where it falls.
            let lower = self.height[i].max(0.0) - height.max(0.0);
            for season in 0..4 {
                let there = if southern { (season + 2) % 4 } else { season };
                warmth[season] += share * (self.warmth[i][there] + PER_METRE * lower);
                rain[season] += share * self.rain[i][there];
            }
        }
        LocalClimate::new(southern, warmth, rain, homeland)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place just like the profile has no deviation from it, in every land.
    #[test]
    fn the_profile_itself_deviates_in_nothing() {
        for land in Homeland::ALL {
            let usual = &land.profile().climate;
            let wave = usual.year_swing_c * SEASON_OF_WAVE;
            let mean = usual.mean_c;
            let warmth = [mean, mean + wave, mean, mean - wave];
            let year_mm = usual.normal_year_um / 1_000.0 * mean_of_regimes(usual);
            let rain = usual.season_rain.map(|s| s * year_mm / 4.0);
            let here = LocalClimate::new(false, warmth, rain, land);
            let off = here.off;
            assert!(off.warmer_c.abs() < 1e-9 && off.swing_c.abs() < 1e-9);
            assert!((off.rain - 1.0).abs() < 1e-9, "{land}: {off:?}");
            assert!(off.season_rain.iter().all(|s| s.abs() < 1e-9));
            if let Some(winter) = &usual.winter {
                assert_eq!(here.winter, Some((winter.ends, winter.begins)));
            }
        }
    }

    #[test]
    fn winter_is_as_long_as_it_is_cold() {
        assert_eq!(winter(5.0, 5.0), None);
        assert_eq!(winter(20.0, 0.0), None);
        let days = |mean| {
            let (ends, begins) = winter(mean, 10.0).expect("a winter");
            (ends - begins).rem_euclid(360)
        };
        assert!(days(5.0) < days(0.0) && days(0.0) < days(-5.0));
        assert!(days(-12.0) > 360 - 10 || days(-12.0) < 10);
    }
}
