//! Shrines and feasts: what faith builds and how it is kept up.
//!
//! Owns [`crate::gods::Gods::shrines`]. Runs daily after faith, and does nothing in a
//! world without gods.
//!
//! Nothing is built yet. To come here:
//! - A village with enough trust in a god, or fear of it, begins the shrine of that
//!   god and feeling, on its own site (`Valley::shrine`), with its own hands.
//! - Visits. Prayer goes there, and `last_visit` says when. A shrine to which nobody
//!   comes wears, is worn below `works::SOUND`, and falls to ruin.
//! - Feasts, on food from the common store, through the food ledger.

use crate::clock::{DAY, Tick};
use crate::systems::System;
use crate::world::World;

pub struct Shrines;

impl System for Shrines {
    const NAME: &'static str = "shrines";
    const PERIOD: Tick = DAY;

    fn run(_world: &mut World) {}
}
