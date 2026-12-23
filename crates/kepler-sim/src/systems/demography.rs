//! Demography: births, deaths, household formation, coming of age.
//!
//! CONTRACT. Owns `occupation`, and calls `world.birth`, `death`, `marry`,
//! `take_in`. Runs monthly, residents in id order.
//! - Deaths. Yearly background risk: about 6 % in the first two years, 0.8 % to 14,
//!   0.6 % to 40, then doubling every 9 years. Multiply by up to 12 as health falls from
//!   500 to 1; health 0 is certain death. Reason: `Starvation` if health was 0
//!   and `hungry`; `Weakness` if hunger made the difference (the same roll would
//!   have been survived at full health); `OldAge` over 60; else `Misfortune`.
//!   Causes: `troubles()` first for the first two, `origin` for the last two.
//! - People away age and die by the background risk only (`Away`, approximate).
//! - Births. Women 18-42 with a living, resident partner in the same household:
//!   about 1 in 34 a month at best, falling with age over 32, with hunger (zero above
//!   500) and with health under 500; none within 20 months of the last birth.
//!   Causes: `married` or, if none, `origin`; plus `agriculture.last_harvest` if
//!   hunger or plenty changed the odds.
//! - At 14 `CameOfAge`: usually a parent's trade, but Farmer if the fields went
//!   underworked last season (`sown_ha` well under `arable_ha`), and not Farmer if
//!   there are more than 1 farmer per 2.2 ha. At 62 `Retired`. Causes: `origin`.
//! - Marriage. Unattached residents 18-45, opposite sex, ages within 10 years, not
//!   siblings or parent and child, not of one household; likelier in good times.
//!   `marry` puts them in a new home; no free plot, no wedding. Causes: both
//!   `origin`s.
//! - Households left with nobody over 13, and lone elders over 70, are `take_in`-ed by
//!   relatives if any live in the valley, else by the best-stocked household. Causes:
//!   the deaths or departures that left them alone, from their own or their
//!   parents' history; else `origin`.

use crate::clock::{MONTH, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Demography;

impl System for Demography {
    const NAME: &'static str = "demography";
    const PERIOD: Tick = MONTH;

    fn run(_world: &mut World) {}
}
