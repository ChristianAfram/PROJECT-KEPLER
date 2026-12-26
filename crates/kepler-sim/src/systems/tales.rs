//! What a village tells of its past, see [`crate::tales`].

use crate::clock::YEAR;
use crate::systems::System;
use crate::world::World;

pub struct TalesSystem;

impl System for TalesSystem {
    const NAME: &'static str = "tales";
    const PERIOD: i64 = YEAR;

    fn run(_world: &mut World) {}
}
