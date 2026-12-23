//! People: hunger, health, an hourly routine. Age, occupation and household
//! changes belong to demography.
//!
//! CONTRACT. Owns `hunger`, `health`, `place`, `activity`, `hungry`, `weak` of
//! residents, and adds to `labour_minutes`, `farm_minutes`, `craft_minutes`. This
//! is the hot loop, 200 people x 864,000 hours per century: no allocation per
//! person, no event-log scans, aim for under 30 ns per person.
//! - Routine by local hour, shifted 0 or 1 h by id so the village does not move in
//!   lockstep: sleep about 21-5; meals 6, 12, 18 at home; work 7-12 and 13-18 (from
//!   November to February 8-12 and 13-16); evening on the square or at home;
//!   every seventh day no work except farmers while Sowing or Harvesting. Farmers
//!   go to Fields, Woodcutters to Forest, Crafters to Workshop; Children play on
//!   the square or at home; Elders rest at home or on the square. Heavy rain (over
//!   4 mm/h) keeps people indoors except workers in Harvesting. `weak` people
//!   stay home.
//! - An hour of work is 60 minutes x health/1000. Farmers add it to
//!   `agriculture.labour_minutes` and `household.farm_minutes`; the others to
//!   `craft_minutes`.
//! - Three meals a day, a third of `daily_need(age)` each, `Pantry -> Eaten`. If the
//!   pantry cannot cover the household's meal, everyone gets the same share of
//!   what they need, children under 14 first up to their full need.
//! - Hunger rises by what was missed: about 25 days of nothing take 0 to 1000; half
//!   rations settle near 600. Full meals bring it down in about a week. Above 500
//!   health falls (at 1000, about 0 after 30 more days); below 300 it recovers, about
//!   +8 a day, towards a ceiling that sinks slowly after age 50.
//! - Events with hysteresis: `WentHungry` at hunger 350, `HungerEnded` under 100,
//!   `Weakened` at health 450, `Regained` over 600; store the open one in `hungry` /
//!   `weak`. Causes: hungry from `household.short`, else `economy.store_event`;
//!   weak from `hungry` (if none, `origin`: age); an ending cites its opening.

use crate::clock::{HOUR, Tick};
use crate::systems::System;
use crate::world::World;

pub struct People;

impl System for People {
    const NAME: &'static str = "people";
    const PERIOD: Tick = HOUR;

    fn run(_world: &mut World) {}
}
