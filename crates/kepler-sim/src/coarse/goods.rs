//! What a village does when its people pay each other for what they make, by the rule
//! of goods.
//!
//! Homes lay aside for goods what they always did. It is no longer gone beyond the
//! map: it waits in the village until [`crate::continent::goods`] holds the next fair,
//! and goes to those who made what is bought. They are paid by the hour they worked,
//! day by day until the fair after.
//!
//! `approximate`: all who work at a craft or in the forest share alike in what the
//! village sold, whichever workshop made it.

use super::Counts;
use super::log::Told;
use super::numbers::people::DAYS_PER_WEEK;
use crate::clock::{DAY, YEAR};
use crate::continent::goods::Good;
use crate::ids::EventId;
use crate::settlements::Cited;
use crate::world::BASE_PRICE;

/// Days from one fair to the next.
pub(crate) const FAIR_DAYS: i64 = 90;
/// Minutes that somebody well works at a craft on a day, in the mean of the year.
pub(crate) const MINUTES_A_DAY: i64 = 440;
/// What a hand asks for a day's work at the least, percent of what those eat who live
/// by it: with less a home counts as one without work, and they buy goods as well.
const LIVING_PERCENT: i64 = 140;

/// Silver on its way from those who buy goods to those who make them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Wares {
    /// Laid aside for goods since the last fair, pence.
    pub orders: i64,
    /// Got for goods at the last one and not yet paid out.
    pub till: i64,
    /// Minutes of work at crafts since the last one.
    pub minutes: i64,
}

/// Pence since the counting began, by the rule of bonds: part of what
/// [`super::MoneyBook`] counts as earned and spent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Silver {
    /// Dug out of the ground.
    pub mined: i64,
    /// Worn away and lost.
    pub worn: i64,
    /// How dear all is for the silver that there is in the village, of 1000. 0 where
    /// nobody has asked yet, which counts as 1000.
    level: i64,
}

/// Days of food that all silver of a village buys at the normal price where things cost
/// what they always did. Where there is less of it all is cheaper.
const HELD_DAYS: i64 = 120;
/// Prices are whole pence, and nobody reckons in less.
const LEVEL: (i64, i64) = (50, 5000);

/// Of all silver so many parts are lost in a year.
const WORN_OF: i64 = 200;

/// What a village brings to the fair.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stall {
    pub orders: i64,
    /// What its hands could have made since the last one, minutes of plain work.
    pub made: f64,
    /// Those who work at a craft.
    pub hands: f64,
    /// Pence for a minute of plain work that feeds who does it.
    pub living: f64,
    /// Times that a minute's work is worth more for the works that help with it.
    pub skill: f64,
    /// How much of what they eat people spend on goods, 1 being as much again.
    pub ease: f64,
    /// How dear all is there, 1 being as ever.
    pub level: f64,
}

impl Counts {
    /// What is spent on stone, iron and hands, or on goods.
    pub(super) fn pay_out(&mut self, pence: i64) {
        if self.rules.goods {
            self.wares.orders += pence;
        } else {
            self.money.spent += pence;
        }
    }

    /// Millionths of a penny that are paid today for a minute at a craft.
    pub(super) fn craft_pay(&mut self, minutes: i64) -> i64 {
        self.wares.minutes += minutes;
        let today = self.tick / DAY - 1;
        let fair = (today / FAIR_DAYS + 1) * FAIR_DAYS;
        let works = |day: &i64| day % DAYS_PER_WEEK != DAYS_PER_WEEK - 1;
        let days = (today..fair).filter(works).count() as i128;
        let pay = i128::from(self.wares.till) * 1_000_000;
        pay.checked_div(days * i128::from(minutes)).unwrap_or(0) as i64
    }

    pub(crate) fn stall(&self) -> Stall {
        let workers: i64 = self.homes.iter().map(|h| i64::from(h.workers)).sum();
        let a_day = self.need as f64 / workers.max(1) as f64 * self.market.price as f64 / 1000.0;
        let skill = self.works.gains().craft as f64 / 1000.0;
        let eaten = self.need * FAIR_DAYS * self.market.price / 1000;
        Stall {
            orders: self.wares.orders,
            made: self.wares.minutes as f64,
            hands: (self.of_trade[4] + self.of_trade[5]) as f64,
            living: a_day * LIVING_PERCENT as f64 / 100.0 / MINUTES_A_DAY as f64,
            skill,
            ease: self.wares.orders as f64 / eaten.max(1) as f64,
            level: self.level() as f64 / 1000.0,
        }
    }

    /// The books of a fair: what was paid for goods from here and from elsewhere, and
    /// what was got, both with what stayed in the village.
    pub(crate) fn after_fair(&mut self, paid: i64, own: i64, got: i64) {
        let wares = &mut self.wares;
        assert!(own <= paid && own <= got && paid <= wares.orders);
        let left = std::mem::take(&mut wares.orders) - paid;
        if self.rules.bonds {
            // What nobody made near enough neighbours do for each other.
            self.market.treasury += left;
        } else {
            // It comes from beyond the map, as it always did.
            self.money.spent += left;
        }
        wares.till += got;
        wares.minutes = 0;
        self.money.sent += paid - own;
        self.money.received += got - own;
    }

    /// Those who work at a craft dug silver and are paid with it until the next fair.
    pub(crate) fn mine(&mut self, pence: i64) {
        self.wares.till += pence;
        self.money.earned += pence;
        self.silver.mined += pence;
    }

    pub(crate) fn tell_mined(&mut self, pence: i64, left: i64) {
        let told = Told::SilverDug {
            pence: u32::try_from(pence).unwrap_or(u32::MAX),
            left: left as u8,
        };
        self.tell(told, &[self.market.haul]);
    }

    /// Pence for what costs so much where silver is as common as it always was.
    pub(super) fn dear(&self, pence: i64) -> i64 {
        match self.silver.level {
            0 => pence,
            level => (pence * level / 1000).max(1),
        }
    }

    pub(super) fn level(&self) -> i64 {
        self.dear(1000)
    }

    /// Pence in purses, in the treasury and on the way to goods and back.
    pub fn silver_held(&self) -> i64 {
        let purses: i64 = self.homes.iter().map(|h| h.purse).sum();
        purses + self.market.treasury + self.wares.orders + self.wares.till
    }

    /// Prices follow the silver there is, within about a year.
    pub(super) fn follow_silver(&mut self) {
        let silver = self.silver_held();
        let normal = HELD_DAYS * self.people_need() * BASE_PRICE / 1000;
        let now = (silver * 1000 / normal.max(1)).clamp(LEVEL.0, LEVEL.1);
        let level = &mut self.silver.level;
        if *level == 0 {
            *level = now;
            self.market.price = self.dear(self.market.price);
            self.market.price_logged = self.market.price;
        } else {
            *level += (now - *level) / 12;
        }
    }

    /// Once a year.
    pub(super) fn wear_silver(&mut self) {
        let purses = self.homes.iter_mut().map(|h| &mut h.purse);
        let common = [
            &mut self.market.treasury,
            &mut self.wares.orders,
            &mut self.wares.till,
        ];
        for purse in purses.chain(common) {
            let lost = *purse / WORN_OF;
            *purse -= lost;
            self.money.spent += lost;
            self.silver.worn += lost;
        }
    }

    /// What feeds the hands here, and who came last to lend one.
    fn why_make(&self) -> Vec<EventId> {
        let mut because = vec![self.market.haul];
        because.extend(self.moves.latest_arrival(self.tick));
        because
    }

    /// What people here pay with.
    pub(crate) fn why_order(&self) -> EventId {
        self.market.haul
    }

    pub(crate) fn open_shop(
        &mut self,
        good: Good,
        buyers: u32,
        called_by: Option<Cited>,
    ) -> EventId {
        let because = self.why_make();
        let told = Told::ShopOpened {
            good,
            buyers,
            called_by,
        };
        self.tell(told, &because)
    }

    /// `lost` is what took most of its custom elsewhere, if that is known; else the
    /// buyers have less, or too few hands are left here.
    pub(crate) fn close_shop(
        &mut self,
        good: Good,
        opened: Option<EventId>,
        lost: Option<Cited>,
    ) -> EventId {
        let opened = opened.unwrap_or(self.origin);
        let mut because = vec![opened];
        let left = |t: &Told| matches!(t, Told::Left { .. });
        because.extend(self.latest(left).filter(|l| *l > opened));
        self.tell(Told::ShopClosed { good, lost }, &because)
    }

    /// A shop that opened in the last twelve years, the latest first.
    pub(super) fn shop_opened(&self) -> Option<EventId> {
        let event = self.latest(|t| matches!(t, Told::ShopOpened { .. }))?;
        let entry = self.log.get(event)?;
        (self.tick - entry.tick() < 12 * YEAR).then_some(event)
    }

    /// Once a year: what goods brought in and cost, both with elsewhere.
    pub(crate) fn tell_goods(&mut self, sold: Option<(u32, Cited)>, bought: Option<(u32, Cited)>) {
        let because = [self.market.haul];
        if let Some((pence, called_by)) = sold {
            self.tell(Told::GoodsSold { pence, called_by }, &because);
        }
        if let Some((pence, made_by)) = bought {
            self.tell(Told::GoodsBought { pence, made_by }, &because);
        }
    }
}
