//! Player interventions. The only way anything outside the sim changes it.
//! Every command is logged as an event with no cause: the player is a root.
//!
//! Amounts are bounded here and nowhere else: [`Command::check`] says whether
//! an amount makes sense, for a front end to refuse; `apply` cuts what is too
//! large down to the maximum before logging it. A command with amount 0 is
//! logged, does nothing, and is therefore never cited.
//!
//! Commands add up, so the ones still at work are kept in lists: held weather in
//! the order they take effect, rain and gifts as [`Recent`]. The systems that
//! cite them drop those whose effect has passed.

use serde::{Deserialize, Serialize};

use crate::clock::{Tick, YEAR};
use crate::events::EventKind;
use crate::ids::EventId;
use crate::ledger::{Food, Water};
use crate::world::{Regime, World};

pub const MAX_DROUGHT_YEARS: u32 = 100;
pub const MAX_COLD_YEARS: u32 = 100;
pub const MAX_RAIN_MM: u32 = 1_000;
pub const MAX_GIFT_TONS: u32 = 10_000;
/// Most rains or gifts remembered at once. Beyond that the smallest is no
/// longer cited; its command stays in the log.
const MAX_RECENT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Hold the weather in its drought regime for this many years.
    Drought { years: u32 },
    /// Pour this much extra rain on the valley at once.
    Rain { mm: u32 },
    /// Put this much grain into the village granary.
    GiftGrain { tons: u32 },
    /// Hold the weather in its cold regime for this many years.
    Cold { years: u32 },
}

impl Command {
    fn amount(self) -> u32 {
        match self {
            Self::Drought { years } | Self::Cold { years } => years,
            Self::Rain { mm } => mm,
            Self::GiftGrain { tons } => tons,
        }
    }

    /// The command with its amount cut down to the maximum.
    fn bounded(self) -> Self {
        match self {
            Self::Drought { years } => Self::Drought {
                years: years.min(MAX_DROUGHT_YEARS),
            },
            Self::Rain { mm } => Self::Rain {
                mm: mm.min(MAX_RAIN_MM),
            },
            Self::GiftGrain { tons } => Self::GiftGrain {
                tons: tons.min(MAX_GIFT_TONS),
            },
            Self::Cold { years } => Self::Cold {
                years: years.min(MAX_COLD_YEARS),
            },
        }
    }

    /// `Err` says in one sentence why the amount makes no sense.
    pub fn check(self) -> Result<(), String> {
        let (what, max, unit) = match self {
            Self::Drought { .. } => ("a drought", MAX_DROUGHT_YEARS, "years"),
            Self::Rain { .. } => ("rain", MAX_RAIN_MM, "mm"),
            Self::GiftGrain { .. } => ("a gift of grain", MAX_GIFT_TONS, "t"),
            Self::Cold { .. } => ("a cold spell", MAX_COLD_YEARS, "years"),
        };
        if (1..=max).contains(&self.amount()) {
            Ok(())
        } else {
            Err(format!(
                "{what} must be between 1 and {max} {unit}, not {}",
                self.amount()
            ))
        }
    }
}

/// A drought or cold command whose years are not over. They run one after the
/// other: each holds the weather from the end of the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldWeather {
    pub regime: Regime,
    pub until: Tick,
    pub event: EventId,
}

/// Something that changed the stocks lately and may still be felt: a rain (in
/// micrometres), a gift (in grams), or people lost to the valley (heads).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub tick: Tick,
    pub amount: i64,
    pub event: EventId,
}

/// Add to a list kept in id order, dropping the smallest when it is full.
fn remember(list: &mut Vec<Recent>, item: Recent) {
    list.push(item);
    if list.len() > MAX_RECENT {
        let smallest = (0..list.len()).min_by_key(|i| list[*i].amount);
        list.remove(smallest.unwrap_or(0));
    }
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
            Self::Cold { years } => write!(f, "cold {years}"),
        }
    }
}

/// Hold the weather after whatever holds it already.
fn hold(world: &mut World, regime: Regime, years: u32, event: EventId) {
    let from = world.weather.held_until.unwrap_or(world.tick);
    let until = from.max(world.tick) + Tick::from(years) * YEAR;
    world.weather.held_until = Some(until);
    world.weather.held.push(HeldWeather {
        regime,
        until,
        event,
    });
}

pub(crate) fn apply(world: &mut World, command: Command) -> EventId {
    let command = command.bounded();
    let event = world.emit(EventKind::Command(command), &[]);
    let tick = world.tick;
    match command {
        _ if command.amount() == 0 => {}
        Command::Drought { years } => hold(world, Regime::Drought, years, event),
        Command::Cold { years } => hold(world, Regime::Cold, years, event),
        Command::Rain { mm } => {
            let amount = i64::from(mm) * 1000;
            world
                .water
                .transfer(Water::Summoned, Water::Falling, amount);
            let rain = Recent {
                tick,
                amount,
                event,
            };
            remember(&mut world.weather.rain_commands, rain);
        }
        Command::GiftGrain { tons } => {
            let amount = i64::from(tons) * 1_000_000;
            world.food.transfer(Food::Gift, Food::Granary, amount);
            let gift = Recent {
                tick,
                amount,
                event,
            };
            remember(&mut world.economy.gifts, gift);
        }
    }
    world.commands.push(LoggedCommand {
        tick: world.tick,
        command,
        event,
    });
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Sim;

    #[test]
    fn amounts_are_checked_and_cut_to_the_maximum() {
        assert!(Command::GiftGrain { tons: 10_000 }.check().is_ok());
        assert!(Command::GiftGrain { tons: 10_001 }.check().is_err());
        assert!(Command::Rain { mm: 1_001 }.check().is_err());
        assert!(Command::Drought { years: 101 }.check().is_err());
        let mut sim = Sim::new(1);
        let id = sim.apply(Command::GiftGrain { tons: u32::MAX });
        let logged = Command::GiftGrain {
            tons: MAX_GIFT_TONS,
        };
        let w = sim.world();
        assert_eq!(w.events.get(id).unwrap().kind, EventKind::Command(logged));
        assert_eq!(w.commands[0].command, logged);
        assert_eq!(w.food.volume(Food::Gift), 10_000_000_000);
    }

    #[test]
    fn nothing_is_logged_but_has_no_effect() {
        let nothing = [
            Command::Drought { years: 0 },
            Command::Rain { mm: 0 },
            Command::GiftGrain { tons: 0 },
            Command::Cold { years: 0 },
        ];
        let mut sim = Sim::new(1);
        for command in nothing {
            assert!(command.check().is_err());
            sim.apply(command);
        }
        let w = sim.world();
        assert_eq!(w.commands.len(), 4);
        assert_eq!(w.weather.held_until, None);
        assert!(w.weather.held.is_empty());
        assert!(w.weather.rain_commands.is_empty() && w.economy.gifts.is_empty());
    }

    #[test]
    fn a_full_list_forgets_the_smallest() {
        let mut list = Vec::new();
        for n in 0..=MAX_RECENT as u32 {
            let amount = if n == 3 { 1 } else { 5 };
            remember(
                &mut list,
                Recent {
                    tick: 0,
                    amount,
                    event: EventId(n),
                },
            );
        }
        assert_eq!(list.len(), MAX_RECENT);
        assert!(list.iter().all(|r| r.event != EventId(3)));
        assert!(list.is_sorted_by_key(|r| r.event));
    }
}
