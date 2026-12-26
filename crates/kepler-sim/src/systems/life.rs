//! The life the player lives, see [`crate::life`]. Nothing yet: `commands` refuses to
//! begin one, and says so.

use crate::clock::DAY;
use crate::systems::System;
use crate::world::World;

pub struct Life;

impl System for Life {
    const NAME: &'static str = "life";
    const PERIOD: i64 = DAY;

    fn run(_world: &mut World) {}
}
