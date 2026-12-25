//! The rival: a god that wants the same people as the player.
//!
//! Runs daily after everything else, on what the day has brought, and does nothing
//! in a world without gods or once it is forgotten. It owns nothing. It acts
//! only through `commands::act(world, God::Rival, command, causes)`: the commands of
//! the player at the same prices, out of its favour in this land, logged as
//! `RivalDeed` with what moved it as the causes.
//!
//! It must know nothing that a player cannot see, so it reads the world as it stands
//! and the log, never the seed or dice of other systems.
//!
//! It does not do anything yet.

use crate::clock::{DAY, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Rival;

impl System for Rival {
    const NAME: &'static str = "rival";
    const PERIOD: Tick = DAY;

    fn run(_world: &mut World) {}
}
