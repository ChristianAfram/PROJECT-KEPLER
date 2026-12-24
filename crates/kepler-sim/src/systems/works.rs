//! Works: what a village builds together, and why.

use crate::clock::{DAY, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Works;

impl System for Works {
    const NAME: &'static str = "works";
    const PERIOD: Tick = DAY;

    fn run(_world: &mut World) {}
}
