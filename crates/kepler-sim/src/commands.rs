//! Player interventions. The only way anything outside the sim changes it.
//! Every command is logged as an event with no cause: the player is a root.

use serde::{Deserialize, Serialize};

use crate::clock::{Tick, YEAR};
use crate::events::EventKind;
use crate::ids::EventId;
use crate::ledger::{Food, Water};
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Hold the weather in its drought regime for this many years.
    Drought { years: u32 },
    /// Pour this much extra rain on the valley at once.
    Rain { mm: u32 },
    /// Put this much grain into the village granary.
    GiftGrain { tons: u32 },
}

/// A command and when it was given. Seed plus commands is the whole history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedCommand {
    pub tick: Tick,
    pub command: Command,
    pub event: EventId,
}

impl std::fmt::Display for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Drought { years } => write!(f, "drought {years}"),
            Self::Rain { mm } => write!(f, "rain {mm}"),
            Self::GiftGrain { tons } => write!(f, "gift-grain {tons}"),
        }
    }
}

pub(crate) fn apply(world: &mut World, command: Command) -> EventId {
    let event = world.emit(EventKind::Command(command), &[]);
    match command {
        Command::Drought { years } => {
            let from = world
                .weather
                .drought_until
                .unwrap_or(world.tick)
                .max(world.tick);
            world.weather.drought_until = Some(from + Tick::from(years) * YEAR);
            world.weather.drought_command = Some(event);
        }
        Command::Rain { mm } => {
            let um = i64::from(mm) * 1000;
            world.water.transfer(Water::Summoned, Water::Falling, um);
            world.weather.rain_command = Some((world.tick, event));
        }
        Command::GiftGrain { tons } => {
            let grams = i64::from(tons) * 1_000_000;
            world.food.transfer(Food::Gift, Food::Granary, grams);
            world.economy.gift = Some((world.tick, event));
        }
    }
    world.commands.push(LoggedCommand {
        tick: world.tick,
        command,
        event,
    });
    event
}
