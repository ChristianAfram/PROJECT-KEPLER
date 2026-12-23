//! Agriculture: crop yield from soil moisture, season and labour.
//!
//! CONTRACT. Owns `world.agriculture`. Runs daily; consumes `labour_minutes`
//! (effective minutes farmers worked since the last run) and zeroes it.
//! - Fallow until month 3. Sowing in months 3-4: labour turns into `sown_ha`
//!   (about 1500 min/ha) up to `land.arable_ha`; each hectare takes 90 kg of seed
//!   `Granary -> Sown`, and without seed nothing is sown. At the start of month 5
//!   emit `FieldsSown`, caused by `last_harvest` (or the founding), and by
//!   `labour_lost` if labour, or `economy.store_event` if seed, was what limited
//!   it. Reset `season_causes` when sowing starts.
//! - Growing, months 5 to mid 8: `growth` gains a daily share that would reach 1.0
//!   in a perfect season, times a moisture factor from `soil_permille` (1.0 across
//!   about 450-850, falling to about 0.1 at 100, 0.7 when waterlogged) and a
//!   weeding factor (0.8..1.0 by labour got against labour wanted). Whenever the
//!   soil band is not Good, `note_cause(season_causes, soil_event)`. On entering a
//!   river flood lose 5 % of growth and note `river_event`.
//! - Harvesting, mid 8 to end of 10: `standing_grams` starts as `sown_ha` x
//!   650 kg x growth. Labour brings it in, about 1.2 kg per minute,
//!   `Harvest -> Granary`. When nothing stands, or at the start of month 11 with the
//!   rest lost, emit `HarvestDone`. Causes: `season_causes` (if empty, the
//!   current `soil_event`), `last_sowing`, and `labour_lost` if over 5 % was lost.
//!   Then store `last_harvest*`, clear `labour_lost`, go Fallow.
//! - `labour_wanted`: minutes per day the stage could use right now; about 4000
//!   for upkeep in Fallow.

use crate::clock::{DAY, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Agriculture;

impl System for Agriculture {
    const NAME: &'static str = "agriculture";
    const PERIOD: Tick = DAY;

    fn run(_world: &mut World) {}
}
