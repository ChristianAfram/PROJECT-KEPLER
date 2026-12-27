//! What a village does when loads leave it for another or come from one.
//!
//! It sells to a village that offers more than food is worth at home and the way costs,
//! but never its seed. [`crate::continent::trade`] brings the two together.
//!
//! `approximate`: the drivers are paid, but do their work at home as well.

use serde::{Deserialize, Serialize};

use super::Counts;
use super::log::Told;
use crate::commands::Recent;
use crate::continent::trade::Deal;
use crate::events::EventKind;
use crate::ids::EventId;
use crate::ledger::{Food, Money};
use crate::road::{DRIVERS, need_event};
use crate::settlements::Cited;
use crate::systems::economy;
use crate::world::{StoreBand, World};

/// Loads to and from other villages since the counting began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loads {
    /// Grams and pence.
    pub out_g: i64,
    pub out_pence: i64,
    pub in_g: i64,
    pub in_pence: i64,
    /// The last that came.
    pub(super) came: Option<EventId>,
}

/// Dues to and from other villages since the counting began, grams and pence. They are
/// part of what [`super::FoodBook`] and [`super::MoneyBook`] count as sent and received.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Dues {
    pub out_g: i64,
    pub out_pence: i64,
    pub in_g: i64,
    pub in_pence: i64,
}

impl Counts {
    pub(crate) fn treasury(&self) -> i64 {
        self.market.treasury
    }

    /// Why it buys: food is dear, the store is low or, if that is well, the haul does
    /// not suffice alone.
    pub(crate) fn why_buy(&self) -> EventId {
        let need = match self.market.band {
            StoreBand::Ample => self.market.haul,
            _ => self.market.band_event,
        };
        self.market.dear.unwrap_or(need)
    }

    pub(crate) fn sell(&mut self, deal: &Deal, called_by: Cited) -> EventId {
        let pence = deal.pence();
        self.market.store_g -= deal.grams;
        self.food.sent += deal.grams;
        self.market.treasury += pence;
        self.money.received += pence;
        self.loads.out_g += deal.grams;
        self.loads.out_pence += pence;
        self.pay_drivers(deal.wages());
        let told = Told::LoadsSent {
            called_by,
            kg: deal.kg(),
            ask: deal.ask as u16,
        };
        self.tell(told, &[self.market.haul])
    }

    /// The poorest homes with somebody who can work earn it.
    fn pay_drivers(&mut self, wages: i64) {
        let works = |n: &usize| self.homes[*n].hands.iter().any(|h| *h > 0);
        let mut homes: Vec<usize> = (0..self.homes.len()).filter(works).collect();
        homes.sort_by_key(|n| (self.homes[*n].purse, *n));
        let share = wages.min(self.market.treasury) / DRIVERS as i64;
        for n in homes.into_iter().take(DRIVERS) {
            self.homes[n].purse += share;
            self.market.treasury -= share;
        }
    }

    pub(crate) fn buy(&mut self, deal: &Deal, sent: Cited) -> EventId {
        let pence = deal.pence();
        self.market.store_g += deal.grams;
        self.food.received += deal.grams;
        self.market.treasury -= pence;
        self.money.sent += pence;
        self.loads.in_g += deal.grams;
        self.loads.in_pence += pence;
        let told = Told::LoadsCame {
            sent,
            kg: deal.kg(),
            ask: deal.ask as u16,
        };
        let event = self.tell(told, &[self.why_buy()]);
        self.loads.came = Some(event);
        event
    }

    /// Its share of a bridge that others build with it, for stone, iron and hands from
    /// elsewhere.
    pub(crate) fn pay_bridge(&mut self, pence: i64) -> EventId {
        self.market.treasury -= pence;
        self.pay_out(pence);
        let last = self.latest(|t| matches!(t, Told::LoadsSent { .. } | Told::LoadsCame { .. }));
        let told = Told::Bridge {
            pence: pence as u32,
        };
        self.tell(told, &[last.unwrap_or(self.origin)])
    }
}

impl World {
    /// As [`Counts::why_buy`].
    pub(crate) fn why_buy(&self) -> EventId {
        self.economy.dear_event.unwrap_or_else(|| need_event(self))
    }

    /// As [`Counts::sell`], where somebody looks.
    pub(crate) fn sell_loads(&mut self, deal: &Deal, called_by: Cited) -> EventId {
        self.food.transfer(Food::Granary, Food::Road, deal.grams);
        self.money
            .transfer(Money::Road, Money::Treasury, deal.pence());
        let share = deal.wages() / DRIVERS as i64;
        for home in self.drivers() {
            self.money
                .transfer(Money::Treasury, Money::Purse(home), share);
        }
        let told = Told::LoadsSent {
            called_by,
            kg: deal.kg(),
            ask: deal.ask as u16,
        };
        self.emit(EventKind::Counted(told), &[economy::main_supply(self)])
    }

    /// As [`Counts::buy`].
    pub(crate) fn buy_loads(&mut self, deal: &Deal, sent: Cited) -> EventId {
        self.food.transfer(Food::Road, Food::Granary, deal.grams);
        self.money
            .transfer(Money::Treasury, Money::Road, deal.pence());
        let told = Told::LoadsCame {
            sent,
            kg: deal.kg(),
            ask: deal.ask as u16,
        };
        let event = self.emit(EventKind::Counted(told), &[self.why_buy()]);
        self.livings.hauls.push(Recent {
            tick: self.tick,
            amount: deal.grams,
            event,
        });
        event
    }

    /// As [`Counts::pay_bridge`].
    pub(crate) fn pay_bridge(&mut self, pence: i64) -> EventId {
        self.money
            .transfer(Money::Treasury, Money::Hinterland, pence);
        let loads = |kind: &EventKind| {
            let EventKind::Counted(told) = kind else {
                return false;
            };
            matches!(told, Told::LoadsSent { .. } | Told::LoadsCame { .. })
        };
        let last = self.events.iter().rev().find(|e| loads(&e.kind));
        let because = last.map_or(EventId(0), |e| e.id);
        let told = Told::Bridge {
            pence: pence as u32,
        };
        self.emit(EventKind::Counted(told), &[because])
    }
}
