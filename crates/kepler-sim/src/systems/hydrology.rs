//! Hydrology: river level and soil moisture from rainfall.
//!
//! CONTRACT. Owns `world.hydrology`. Runs daily. All water moves by
//! `world.water.transfer`, whole micrometres.
//! - Route everything in `Falling`: `land.runoff_permille` of it (more when the
//!   soil is nearly full) to `River`, the rest to `Soil`, and what exceeds
//!   `SOIL_CAPACITY_UM` to `River`.
//! - `Soil -> Evaporated` by temperature and by how wet the soil is; more forest
//!   evaporates slightly more. `Soil -> Groundwater` percolation when moist,
//!   `Groundwater -> River` baseflow, `River -> Outflow` a large daily share.
//! - `soil_permille` = Soil / `SOIL_CAPACITY_UM`. `river_level_mm` is a monotone
//!   function of the `River` stock, near 800 in an ordinary spring.
//! - Targets with real weather: Normal regime gives about 450-650 in summer, 700+
//!   in winter; Dry summers fall to about 300; three months of Drought regime
//!   bring it under 180; one wet month repairs it.
//! - Bands with hysteresis so they do not flicker: soil Parched < 180, Dry < 330,
//!   Good, Waterlogged > 930. River Low, Normal, Flood. A change must last three
//!   days or be large before it counts (derive this from thresholds; there is no
//!   counter field). On change emit `SoilTurned` / `RiverTurned` and store the id.
//! - Causes: `weather.regime_event`; plus `rain_command` if younger than 30 days
//!   and the change is towards wetter; plus `heavy_rain` if younger than 3 days and
//!   towards wetter.

use crate::clock::{DAY, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Hydrology;

impl System for Hydrology {
    const NAME: &'static str = "hydrology";
    const PERIOD: Tick = DAY;

    fn run(_world: &mut World) {}
}
