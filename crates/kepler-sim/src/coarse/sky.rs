//! Weather and water of a far settlement, day by day.
//!
//! The same dice as `systems::weather`, thrown once a day and not once an hour: the
//! same seed has the same weather on the same day, whichever model looks at it.
//! Water runs as in `systems::hydrology`.

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use super::numbers::{hydrology as h, weather as w};
use crate::clock::{DAY, Date, HOUR, MONTH, Tick, YEAR};
use crate::dice::Dice;
use crate::homeland::{Climate, Profile};
use crate::ids::EventId;
use crate::world::{Land, Regime, RiverBand, SOIL_CAPACITY_UM, SoilBand};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sky {
    pub regime: Regime,
    pub regime_event: EventId,
    /// At midnight, and its running mean, thousandths of a degree C.
    pub now_mc: i32,
    pub mean_mc: i32,
    /// Where winter rules the year: whether it is here.
    pub frozen: bool,
}

/// Micrometres of depth over the catchment, as in `ledger::Water`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Waters {
    pub soil_um: i64,
    pub ground_um: i64,
    pub river_um: i64,
    pub snow_um: i64,
    /// All that ever came in, with what was there at first, and all that went.
    pub came_um: i64,
    pub went_um: i64,
    pub soil_band: SoilBand,
    pub river_band: RiverBand,
    pub river_mm: i32,
}

/// One day of weather.
pub(super) struct Day {
    pub offset_c: f64,
    /// Bit `h` set: it rains in hour `h`.
    pub wet_hours: u32,
    pub rain_um: i64,
}

impl Day {
    /// `DayPlan::draw`.
    pub fn draw(climate: &Climate, seed: u64, midnight: Tick, regime: Regime) -> Self {
        let mut dice = Dice::new(seed, "weather-day", midnight);
        let mut day = Self {
            offset_c: w::TEMP_NOISE_C * dice.bell(),
            wet_hours: 0,
            rain_um: 0,
        };
        // How cloudy a dry day is, which nobody here asks.
        dice.unit();
        let scale = rain_factor(climate, regime).sqrt();
        if !dice.chance(climate.wet_day_share * scale) {
            return day;
        }
        let storm = if dice.chance(w::STORM_SHARE) {
            w::STORM_FACTOR
        } else {
            1.0
        };
        let season = climate.season_rain[Date::at(midnight).season() as usize];
        let depth = -(1.0 - dice.unit()).ln();
        let days = (YEAR / DAY) as f64;
        let wet_days = days * climate.wet_day_share;
        let ordinary_um =
            climate.normal_year_um / (wet_days * (1.0 + w::STORM_SHARE * (w::STORM_FACTOR - 1.0)));
        day.rain_um = (ordinary_um * storm * season * scale * depth).round() as i64;
        day.wet_hours = shower(&mut dice);
        if dice.chance(w::SECOND_SHOWER_SHARE) {
            day.wet_hours |= shower(&mut dice);
        }
        day
    }

    /// Hours in which it rains too hard to work outside.
    pub fn downpour(&self, heavy_um_h: i64) -> u32 {
        let hours = i64::from(self.wet_hours.count_ones()).max(1);
        if self.rain_um / hours > heavy_um_h {
            self.wet_hours
        } else {
            0
        }
    }
}

fn shower(dice: &mut Dice) -> u32 {
    let length = w::SHOWER_MIN_H + dice.below(w::SHOWER_MAX_H - w::SHOWER_MIN_H + 1);
    let from = dice.below(24 - length + 1);
    ((1 << length) - 1) << from
}

fn rain_factor(climate: &Climate, regime: Regime) -> f64 {
    let row = climate.regimes.iter().find(|r| r.regime == regime);
    row.map_or(1.0, |r| r.rain)
}

pub(super) fn warmth(climate: &Climate, regime: Regime) -> f64 {
    let row = climate.regimes.iter().find(|r| r.regime == regime);
    row.map_or(0.0, |r| r.warmth_c)
}

/// The regime of the month that begins at `start`, if it turns.
pub(super) fn turn(climate: &Climate, seed: u64, start: Tick, held: Regime) -> Option<Regime> {
    if start % MONTH != 0 {
        return None;
    }
    let mut dice = Dice::new(seed, "weather-regime", start + HOUR);
    if dice.chance(w::REGIME_STAY) {
        return None;
    }
    let mut left = dice.unit();
    let mut drawn = Regime::Wet;
    for row in &climate.regimes {
        if left < row.share {
            drawn = row.regime;
            break;
        }
        left -= row.share;
    }
    (drawn != held).then_some(drawn)
}

/// The day's mean temperature of the season alone.
fn seasonal(climate: &Climate, day: f64) -> f64 {
    let yearly = (TAU * (day - w::COLDEST_DAY_OF_YEAR) / (YEAR / DAY) as f64).cos();
    climate.mean_c - climate.year_swing_c * yearly
}

impl Sky {
    /// The day that ends at `now`.
    pub(super) fn pass(&mut self, climate: &Climate, now: Tick, day: &Day) {
        let off = day.offset_c + warmth(climate, self.regime);
        let of_year = (now.rem_euclid(YEAR) / DAY) as f64;
        let midnight = (TAU * -w::COLDEST_HOUR / 24.0).cos();
        let now_c = seasonal(climate, of_year) - climate.day_swing_c * midnight + off;
        self.now_mc = (now_c * 1000.0).round() as i32;
        let whole_day = seasonal(climate, of_year - 0.5) + off;
        let share = 1.0 - (1.0 - w::MEAN_SHARE).powi(24);
        let gap = whole_day * 1000.0 - f64::from(self.mean_mc);
        self.mean_mc += (gap * share).round() as i32;
    }

    /// Whether lasting frost came or went, and how many days late.
    pub(super) fn season_turned(&mut self, climate: &Climate, now: Tick) -> Option<i32> {
        let usual = climate.winter.as_ref()?;
        let mean = f64::from(self.mean_mc) / 1000.0;
        let crossed = if self.frozen {
            mean > w::FROST_MARGIN_C
        } else {
            mean < -w::FROST_MARGIN_C
        };
        if !crossed {
            return None;
        }
        let today = i32::from(Date::at(now).day_of_year());
        let expected = if self.frozen {
            usual.ends
        } else {
            usual.begins
        };
        self.frozen = !self.frozen;
        Some(today - expected)
    }
}

impl Waters {
    pub fn soil_permille(&self) -> i64 {
        self.soil_um * 1000 / SOIL_CAPACITY_UM
    }

    /// Water that is there but never came, zero always.
    pub(super) fn error(&self) -> i64 {
        self.soil_um + self.ground_um + self.river_um + self.snow_um + self.went_um - self.came_um
    }

    /// The day that ends at `now`. `watered_ha` is the crop that drinks from the river.
    pub(super) fn pass(
        &mut self,
        profile: &Profile,
        land: &Land,
        sky: &Sky,
        now: Tick,
        rain_um: i64,
        watered_ha: f64,
    ) {
        let warm = f64::from(sky.now_mc) / 1000.0;
        self.came_um += rain_um;
        let mut fallen = rain_um;
        if profile.waters.snow_lies {
            if warm <= 0.0 {
                self.snow_um += fallen;
                fallen = 0;
            } else {
                let melt = ((warm * h::MELT_UM_PER_C).round() as i64).min(self.snow_um);
                self.snow_um -= melt;
                fallen += melt;
            }
        }
        let base = i64::from(land.runoff_permille);
        let over = (self.soil_permille() - h::SATURATING_PERMILLE).max(0);
        let extra = (h::FULL_SOIL_RUNOFF_PERMILLE - base).max(0);
        let runoff = base + extra * over / (1000 - h::SATURATING_PERMILLE);
        let soaking = fallen - fallen * runoff.min(1000) / 1000;
        let soaked = soaking.min((SOIL_CAPACITY_UM - self.soil_um).max(0));
        self.soil_um += soaked;
        self.river_um += fallen - soaked;

        if let Some(mountains) = &profile.waters.mountains {
            let day = (now.rem_euclid(YEAR) / DAY) as f64;
            let days = (YEAR / DAY) as f64;
            let season = 1.0 + mountains.melt_swing * (TAU * (day - h::MELT_PEAK_DAY) / days).cos();
            let factor = rain_factor(&profile.climate, sky.regime);
            let um = (mountains.year_um / days * season * factor).round() as i64;
            let springs = um * mountains.springs_permille / 1000;
            self.came_um += um;
            self.ground_um += springs;
            self.river_um += um - springs;
        }

        let led = profile.crop.irrigation_um * watered_ha / h::CATCHMENT_HA;
        let led = (led.round() as i64).min(self.river_um);
        self.river_um -= led;

        let demand =
            (h::EVAPORATION_BASE_UM + h::EVAPORATION_PER_C_UM * warm.max(0.0)).round() as i64;
        let forest = i64::from(land.forest_permille) * h::FOREST_EVAPORATION_PERMILLE / 1000;
        let wetness = self.soil_permille().min(h::EVAPORATION_FULL_PERMILLE) as f64
            / h::EVAPORATION_FULL_PERMILLE as f64;
        let supply = wetness.sqrt() * wetness.sqrt().sqrt();
        let up = ((demand * (1000 + forest) / 1000) as f64 * supply).round() as i64;
        let up = up.clamp(0, self.soil_um);
        self.soil_um -= up;

        let held = SOIL_CAPACITY_UM * h::PERCOLATION_FROM_PERMILLE / 1000;
        let down = (self.soil_um - held).max(0) * h::PERCOLATION_PERMILLE / 1000;
        self.soil_um -= down;
        self.ground_um += down;
        let springs = self.ground_um * h::BASEFLOW_PERMILLE / 1000;
        self.ground_um -= springs;
        self.river_um += springs;
        let out = self.river_um * h::OUTFLOW_PERMILLE / 1000;
        self.river_um -= out;
        self.went_um += led + up + out;

        self.river_mm = (self.river_um * profile.waters.rating_mm2_per_um).isqrt() as i32;
    }

    /// Whether the soil and the river turned to another band.
    pub(super) fn turn(&mut self) -> (bool, bool) {
        let soil =
            crate::systems::hydrology::soil_band(self.soil_permille() as i32, self.soil_band);
        let low = match self.river_band {
            RiverBand::Low => h::LOW_END_MM,
            _ => h::LOW_BELOW_MM,
        };
        let flood = match self.river_band {
            RiverBand::Flood => h::FLOOD_END_MM,
            _ => h::FLOOD_ABOVE_MM,
        };
        let river = if self.river_mm < low {
            RiverBand::Low
        } else if self.river_mm > flood {
            RiverBand::Flood
        } else {
            RiverBand::Normal
        };
        let turned = (soil != self.soil_band, river != self.river_band);
        (self.soil_band, self.river_band) = (soil, river);
        turned
    }
}
