//! Whoever walks about in a village sees minutes, while the world goes by months. So
//! a settlement where somebody looks may run ahead of the others, within the month.
//!
//! Nothing from elsewhere reaches it meanwhile and nothing of it leaves: loads,
//! people and news cross at the month's end, when all have come there, exactly as if
//! it had not run ahead. Its last minute is always lived with the others.

use serde::{Deserialize, Serialize};

use super::{Life, LoggedOrder, Order, Settlement, Settlements};
use crate::clock::{MONTH, Tick};
use crate::continent::Continent;
use crate::gods::WithGods;
use crate::ids::SettlementId;
use crate::planet::Planet;

/// All that has to be kept of a world of many to have it again, minute included: what
/// was ordered in it. The rest follows from the planet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    /// The month's beginning.
    pub tick: Tick,
    pub orders: Vec<LoggedOrder>,
    /// By how much which settlements are ahead of it.
    pub ahead: Vec<(SettlementId, Tick)>,
}

impl Settlement {
    /// By how many minutes it is ahead of the month's beginning, where the others are.
    pub fn ahead(&self) -> Tick {
        match &self.life {
            Life::Full(sim) => sim.world().tick.rem_euclid(MONTH),
            Life::Coarse(_) => 0,
        }
    }
}

impl Settlements {
    /// Let one where somebody looks go on alone to so many minutes after the month's
    /// beginning, at most to its last. Whether it moved.
    pub fn run_ahead(&mut self, id: SettlementId, minutes: Tick) -> bool {
        let Some(settlement) = self.get_mut(id) else {
            return false;
        };
        let more = minutes.min(MONTH - 1) - settlement.ahead();
        match &mut settlement.life {
            Life::Full(sim) if more > 0 => {
                sim.advance(more);
                true
            }
            _ => false,
        }
    }

    /// Before a logged order is given again: a power is used at its minute.
    pub(super) fn run_to(&mut self, logged: &LoggedOrder) {
        if let Order::Give(id, _) = logged.order {
            self.run_ahead(id, logged.tick - self.tick());
        }
    }
}

impl Continent {
    pub fn moment(&self) -> Moment {
        let ahead = self.villages().iter().map(|v| (v.id, v.ahead()));
        Moment {
            tick: self.tick(),
            orders: self.orders().to_vec(),
            ahead: ahead.filter(|(_, by)| *by > 0).collect(),
        }
    }

    /// The world of many as it was at that moment. `None` if the planet has no room.
    pub fn at_moment(
        planet: Planet,
        gods: WithGods,
        moment: &Moment,
        threads: usize,
    ) -> Option<Self> {
        let mut now = Self::among(planet, gods)?;
        let advance_to = |now: &mut Self, tick: Tick| {
            let months = (tick - now.tick()).max(0) / MONTH;
            now.advance_months(months as u32, threads);
        };
        for logged in &moment.orders {
            advance_to(&mut now, logged.tick);
            if let Order::Give(id, _) = logged.order {
                now.run_ahead(id, logged.tick - now.tick());
            }
            now.apply(logged.order);
        }
        advance_to(&mut now, moment.tick);
        for (id, minutes) in &moment.ahead {
            now.run_ahead(*id, *minutes);
        }
        Some(now)
    }
}
