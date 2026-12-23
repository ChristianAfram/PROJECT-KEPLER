//! Migration: leave or arrive based on food and work stress.
//!
//! CONTRACT. Calls `world.depart`, `come_back`, `newcomers`. Runs monthly,
//! households in id order.
//! - Leaving. A household with `short` open and `short_days` >= 20 leaves with a
//!   probability rising with `short_days`, hungry members and how low the granary
//!   is (about 4 % a month at first, 35 % at worst): `LeaveReason::Hunger`,
//!   causes `household.short` and up to two members' `hungry`.
//!   With `workless` open and `idle_days` >= 90: a single adult of 18-30 who lives with
//!   others goes alone (5 % a month), or the whole household goes (2 %):
//!   `LeaveReason::NoWork`, cause `workless`. People who are `weak` cannot
//!   travel, nor can a household where every adult is weak. Never leave children
//!   behind without an adult.
//! - Arriving. Only if nobody is `short` and the store band is Ample. Attraction
//!   from plenty: `days_of_food` beyond the next harvest and price at or below base.
//!   From work: fields underworked, counted as fewer than 1 farmer per 3.4 ha of
//!   `arable_ha`. Expect about 1 household every 4 months when both pull, none when
//!   neither does.
//! - First ask households that are `Away`, longest away first but at most 15
//!   years: 60 % of arrivals should be returns while any are left. Otherwise
//!   `newcomers`, 75 % couples with 0-3 children.
//! - Causes of arriving: `Plenty` cites `economy.store_event` and
//!   `agriculture.last_harvest`; `Work` cites `agriculture.labour_lost` (if
//!   empty, `last_harvest`). A return also cites the household's own `Left` event.

use crate::clock::{MONTH, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Migration;

impl System for Migration {
    const NAME: &'static str = "migration";
    const PERIOD: Tick = MONTH;

    fn run(_world: &mut World) {}
}
