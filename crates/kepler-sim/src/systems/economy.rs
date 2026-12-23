//! Food economy: storage, sale, wages, a price.
//!
//! CONTRACT. Owns `world.economy`, the granary, the treasury, every purse, and
//! the household fields from `farm_minutes` down. Runs daily, in this order.
//! 1. Wages. Treasury pays out about 1/45 of itself per day, split by
//!    `farm_minutes`. Hinterland pays about 0.35 pence per `craft_minutes`. Zero
//!    both. `income` is a 30-day running average.
//! 2. Granary loses about 12 % a year to spoilage. Stock beyond 500 days is sold to
//!    the hinterland, 2 % of the excess a day, at half price into the treasury.
//! 3. `days_of_food` = granary / `daily_need()`. Price moves 5 % a day towards a
//!    target: `BASE_PRICE` when the store comfortably lasts beyond the next harvest
//!    (mid month 9), up to 6x as it falls short, down to 0.6x in a glut.
//!    Emit `PriceRose` / `PriceFell` when 25 % off `price_logged`.
//! 4. Store bands with hysteresis: `GranaryLow` when it will not last until the next
//!    harvest, `GranaryEmpty`, `GranaryRecovered`.
//! 5. Each household refills its pantry to 7 days of need, paying the price. When
//!    the store will not last, sales are rationed per head, never below 45 % of
//!    need. Who cannot pay gets relief grain for free up to 80 % of need, unless the
//!    store is Low, then up to 50 %.
//! 6. Purses above 60 days of food cost spend 1 % of the excess a day on goods,
//!    `Purse -> Hinterland`.
//! 7. `short_days` counts days with under 85 % of need obtainable. `HouseholdShort`
//!    at 3, `HouseholdFed` when over. `idle_days` counts days `income` is
//!    below the household's food cost; `WorkScarce` at 45, `WorkReturned`.
//!
//! Causes: price from `store_event`; store from `last_harvest` (or founding), or
//! from `gift` if younger than 60 days and recovering; short from `store_event` if
//! rationed, `price_event` and `workless` if too poor; work from `price_event`;
//! an ending cites its opening event plus what ended it.

use crate::clock::{DAY, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Economy;

impl System for Economy {
    const NAME: &'static str = "economy";
    const PERIOD: Tick = DAY;

    fn run(_world: &mut World) {}
}
