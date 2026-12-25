//! Faith: what people make of what they lived through.
//!
//! Owns [`crate::gods::Gods::faith`] and the favour that people give. Runs daily
//! after all systems of everyday life, so that it sees what the day brought, and
//! does nothing in a world without gods.
//!
//! So far it only keeps the lists: in whom anybody believes, which events have been
//! looked at, and when a god is forgotten. Still to come here:
//! - Blame and thanks. The events from `Gods::judged` on that touched somebody are
//!   credited to a god or to nobody, by what people saw: `World::credit`. Nobody may
//!   look at whether it is right.
//! - Trust and fear. `World::sway` with the event as the reason, and what is not
//!   renewed fades: people turn away.
//! - Prayer, thanks and offerings bring favour: `World::emit_favour` and
//!   `World::offer_food`.
//! - `World::tell_of_faith` once the mood of the village has moved.

use crate::clock::{DAY, Tick};
use crate::gods::God;
use crate::systems::System;
use crate::world::World;

pub struct Faith;

impl System for Faith {
    const NAME: &'static str = "faith";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        if world.gods.is_none() {
            return;
        }
        let seen = world.events.len() as u32;
        if let Some(gods) = &mut world.gods {
            gods.judged = seen;
        }
        keep_watch(world);
    }
}

/// A god is forgotten when nobody has believed in it for a year. Where roads lead
/// to other lands they have a say too: see [`crate::realm`].
fn keep_watch(world: &mut World) {
    let forgotten = world.watch_believers();
    for god in God::ALL {
        if forgotten[god as usize] && !world.on_a_road {
            world.forget_god(god);
        }
    }
}
