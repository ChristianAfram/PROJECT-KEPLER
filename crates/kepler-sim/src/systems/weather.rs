//! Weather: seasonal temperature and rainfall with seeded variation.
//!
//! CONTRACT. Owns `world.weather`. Runs hourly.
//! - A regime (Drought, Dry, Normal, Wet) scales rainfall by about 0.25, 0.65,
//!   1.0, 1.45. It is redrawn at each month start from a persistent Markov chain
//!   (mean spell a few months; long-run share about 6/22/50/22 %), so that some
//!   years are bad and a few are terrible. On a change emit `WeatherTurned`
//!   with no causes and store it in `regime_event`.
//! - While `drought_until > tick` the regime is Drought. The first run after the
//!   command turns it at once and emits `WeatherTurned` caused by
//!   `drought_command`, even if it already was Drought. After it ends, clear both
//!   fields and draw normally.
//! - Rain: a normal year brings about 800 mm, somewhat more in autumn and winter
//!   than in summer. Whole wet days with showers of a few hours, not drizzle at
//!   every hour. To plan a day consistently across its 24 runs use
//!   `Dice::new(seed, "weather-day", tick of last midnight)`.
//! - Each hour move the fallen amount `Water::Sky -> Water::Falling` and add it to
//!   `rain_today_um` (zeroed at midnight). `rain_um_h` is what falls now.
//! - `HeavyRain`, caused by `regime_event`, once per day when `rain_today_um`
//!   passes 40 mm; store it in `heavy_rain`.
//! - Temperature: yearly wave (about 0 C in January, 18 C in July), daily wave
//!   (coldest near 05:00), day-to-day noise. `cloud` is high when it rains.

use crate::clock::{HOUR, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Weather;

impl System for Weather {
    const NAME: &'static str = "weather";
    const PERIOD: Tick = HOUR;

    fn run(_world: &mut World) {}
}
