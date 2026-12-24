//! Fire: what storms and the player set alight, and what it costs.

use crate::clock::{DAY, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Fire;

impl System for Fire {
    const NAME: &'static str = "fire";
    const PERIOD: Tick = DAY;

    fn run(_world: &mut World) {}
}
