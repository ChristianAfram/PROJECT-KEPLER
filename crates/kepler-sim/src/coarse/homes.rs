//! What each home earns, buys and eats, and what hunger does to those who live in it.
//!
//! The rules of `systems::economy` for a household and of `systems::people` for a
//! meal.

use super::numbers::{economy as e, people as p};
use super::{Counts, Home, Lived, Soul};
use crate::people::{MAX, daily_need};
use crate::systems::people::HUNGRY_AT;
use crate::works::Gains;
use crate::world::StoreBand;

/// Pay is reckoned in this part of a penny.
const PENNY: i64 = 1_000_000;

impl Counts {
    /// The common store pays every day for what was done for it, by the hour; what
    /// crafters make is sold beyond the map.
    pub(super) fn pay_wages(&mut self, gains: &Gains) {
        let hours = &self.hours;
        let worked = hours.iter().zip(self.hands);
        let total: i64 = worked.map(|(hours, hands)| hands * hours[0]).sum();
        let pool = self.market.treasury / e::PAYOUT_DIVISOR;
        let pay = hours.map(|[common, own]| {
            let share = i128::from(pool) * i128::from(common) * i128::from(PENNY);
            let share = share.checked_div(i128::from(total)).unwrap_or(0);
            let craft = own * e::CRAFT_PENCE_PER_100_MIN * gains.craft;
            [share as i64, craft * (PENNY / 1000) / 100_000].map(per_minute)
        });
        let wages_for = pay.map(|[wage, _]| wage);
        // Only crafters and woodcutters sell.
        let sales_for = [pay[4][1], pay[5][1]];
        let (mut wages, mut sales) = (0, 0);
        for home in &mut self.homes {
            let wage = earned(&home.hands, &wages_for);
            let sale = earned(&home.hands[4..], &sales_for);
            wages += wage;
            sales += sale;
            home.purse += wage + sale;
            let earned = wage + sale;
            home.income = if home.income == 0 {
                earned
            } else {
                // Rounded away from zero so the average can reach its target.
                let gap = earned - home.income;
                let step = gap.unsigned_abs().div_ceil(e::INCOME_DAYS as u64) as i64;
                home.income + if gap < 0 { -step } else { step }
            };
        }
        self.market.treasury -= wages;
        self.money.earned += sales;
    }

    pub(super) fn feed_homes(&mut self, ration: i64) {
        let relief = self.customs.relief();
        let ample = self.market.band == StoreBand::Ample;
        let mut table = Table {
            store_g: self.market.store_g,
            paid: 0,
            eaten: 0,
            spent: 0,
            price: self.market.price,
            ration,
            ample,
            relief: if ample {
                [e::RELIEF_KEPT, relief.ample]
            } else {
                [relief.workerless, relief.scarce]
            },
            now: self.months(),
            hands: self.hands,
        };
        let mut went_short = false;
        for home in &mut self.homes {
            let was_short = home.short;
            home.live(&mut table);
            went_short |= home.short && !was_short;
        }
        self.market.store_g = table.store_g;
        self.market.treasury += table.paid;
        self.food.eaten += table.eaten;
        self.money.spent += table.spent;
        self.hands = table.hands;
        if went_short {
            self.live_through(Lived::WentShort, self.market.band_event);
        }
    }
}

/// Four thousand pence a minute are more than any store can pay.
fn per_minute(pay: i64) -> u32 {
    u32::try_from(pay).unwrap_or(u32::MAX)
}

/// Pence for the minutes of each trade. Six products of two numbers of 32 bits fit
/// by far, so the sum needs no check, and unchecked it is done several at a time.
fn earned(minutes: &[u32], pay: &[u32]) -> i64 {
    let each = minutes.iter().zip(pay);
    let each = each.map(|(minutes, pay)| u64::from(*minutes) * u64::from(*pay));
    (each.fold(0, u64::wrapping_add) / PENNY as u64) as i64
}

/// What every home finds on the market of the day, and what they all took and gave.
struct Table {
    store_g: i64,
    paid: i64,
    eaten: i64,
    spent: i64,
    price: i64,
    ration: i64,
    ample: bool,
    /// Share of their need the poor are given, without and with somebody who works.
    relief: [i64; 2],
    now: i32,
    /// Minutes of work an hour, by trade.
    hands: [i64; 6],
}

/// `amount / of`, for an amount that is never below nothing, which is quicker.
fn part(amount: i64, of: u64) -> i64 {
    (amount as u64 / of) as i64
}

// ---- hunger ----------------------------------------------------------------

/// The `part`th third of a daily amount.
const fn third(daily: i64, part: i64) -> i64 {
    daily * (part + 1) / 3 - daily * part / 3
}

pub(super) fn ceiling(age: i32) -> i32 {
    let lost = (age - p::AGEING_AGE).max(0) * p::CEILING_LOSS_PER_YEAR;
    (MAX - lost).max(p::CEILING_FLOOR)
}

impl Home {
    /// Shop, eat and be judged for a day.
    fn live(&mut self, table: &mut Table) {
        let need = self.need;
        // A day's food in thousandths of a penny, and in pence.
        let worth = need * table.price;
        let cost = part(worth, 1000);
        // Most homes on most days fill up what they ate yesterday, and that is all.
        let full = self.settled && !self.short && self.pantry == (e::PANTRY_DAYS - 1) * need;
        if full && table.ration >= 1000 && table.store_g >= need {
            let paid = cost + i64::from(cost * 1000 < worth);
            if self.purse >= paid {
                self.purse -= paid;
                table.paid += paid;
                table.store_g -= need;
                table.eaten += need;
                self.short_days = 0;
                self.spend(worth, table);
                self.judge_work(cost);
                return;
            }
        }
        let mut want = (e::PANTRY_DAYS * need - self.pantry).max(0);
        if table.ration < 1000 {
            want = want.min(need * table.ration / 1000);
        }
        let poor = self.purse * 1000 < want * table.price;
        let means = if poor {
            self.purse * 1000 / table.price
        } else {
            want
        };
        let bought = means.min(table.store_g);
        let paid = ((bought * table.price + 999) / 1000).min(self.purse);
        self.purse -= paid;
        table.paid += paid;
        table.store_g -= bought;
        self.pantry += bought;
        if poor {
            let share = table.relief[usize::from(self.works())].min(table.ration);
            let given = (need * share / 1000 - self.pantry).clamp(0, table.store_g);
            table.store_g -= given;
            self.pantry += given;
        }

        self.spend(worth, table);
        self.judge_food(table);
        self.judge_work(cost);

        let ate = self.pantry.min(need);
        self.pantry -= ate;
        table.eaten += ate;
        if ate < need || !self.settled {
            let before = self.hands;
            self.feel(ate, table.now);
            for slot in 0..before.len() {
                table.hands[slot] += i64::from(self.hands[slot]) - i64::from(before[slot]);
            }
        }
    }

    /// Goods from beyond the map, for what is not kept for bad times.
    fn spend(&mut self, worth: i64, table: &mut Table) {
        let excess = self.purse - part(e::SAVINGS_DAYS * worth, 1000);
        if excess > 0 {
            let goods = part(excess * e::GOODS_PERCENT, 100);
            self.purse -= goods;
            table.spent += goods;
        }
    }

    fn judge_food(&mut self, table: &Table) {
        let short = self.pantry * 1000 < self.need * e::SHORT_BELOW;
        let fed = self.pantry * 1000 >= self.need * e::FED_FROM;
        if short {
            self.short_days += 1;
        } else if !self.short || fed {
            self.short_days = 0;
        }
        if !self.short {
            self.short = self.short_days >= e::SHORT_AFTER_DAYS;
        } else if fed && (table.ample || self.pantry >= e::STOCKED_DAYS * self.need) {
            self.short = false;
        }
    }

    /// `cost` of a day's food against the income.
    fn judge_work(&mut self, cost: i64) {
        if !self.works() {
            // Nobody here looks for work; the village keeps them.
            (self.idle_days, self.workless) = (0, false);
            return;
        }
        if self.income < cost {
            self.idle_days += 1;
        } else {
            self.idle_days = 0;
        }
        if self.idle_days >= e::WORK_SCARCE_AFTER_DAYS {
            self.workless = true;
        } else if self.income * 100 >= cost * e::WORK_RETURNED_PERCENT {
            self.workless = false;
        }
    }

    /// Live a day on `got` grams, as `systems::people` serves it: the same share
    /// for all up to what does no lasting harm, then the children first.
    fn feel(&mut self, got: i64, now: i32) {
        let is_child = |s: &Soul| s.age(now) < 14;
        let of = |s: &Soul| daily_need(s.age(now));
        let child_need: i64 = self.souls.iter().filter(|s| is_child(s)).map(of).sum();
        let need = self.need.max(1);
        let base = need * p::SUBSISTENCE_PERMILLE / 1000;
        let child_got = if got <= base {
            got * child_need / need
        } else {
            (child_need * p::SUBSISTENCE_PERMILLE / 1000 + got - base).min(child_need)
        };
        let missed = |need: i64, got: i64| {
            if need == 0 {
                0
            } else {
                ((need - got) * 1000 + need - 1) / need
            }
        };
        let child_missed = missed(child_need, child_got);
        let adult_missed = missed(need - child_need, got - child_got);
        let mut settled = true;
        for soul in &mut self.souls {
            let age = soul.age(now);
            let missed = if age < 14 { child_missed } else { adult_missed };
            let ceiling = ceiling(age);
            let (mut hunger, mut health) = (i32::from(soul.hunger), i32::from(soul.health));
            for meal in 0..3 {
                hunger = next_hunger(hunger, missed, meal);
                health = next_health(health, hunger, ceiling, meal);
            }
            (soul.hunger, soul.health) = (hunger as i16, health as i16);
            if hunger >= HUNGRY_AT {
                soul.hungry = true;
            } else if hunger < p::FED_BELOW {
                soul.hungry = false;
            }
            if health <= p::WEAK_AT {
                soul.weak = true;
            } else if health > p::REGAINED_AT {
                soul.weak = false;
            }
            settled &= hunger == 0 && health >= ceiling;
        }
        self.settled = settled;
        self.count_hands();
    }
}

fn next_hunger(hunger: i32, missed_permille: i64, meal: i64) -> i32 {
    let target = (p::HUNGER_TARGET_SPAN * missed_permille / 1000).min(i64::from(MAX)) as i32;
    if hunger < target {
        let rise = (third(p::HUNGER_PER_DAY, meal) * missed_permille + 999) / 1000;
        (hunger + rise as i32).min(target)
    } else {
        hunger - ((hunger - target) * p::HUNGER_RELIEF_PERMILLE + 999) / 1000
    }
}

fn next_health(health: i32, hunger: i32, ceiling: i32, meal: i64) -> i32 {
    let health = health - i32::from(health > ceiling && meal == 0);
    if hunger > p::HARMFUL_HUNGER {
        let span = MAX - p::HARMFUL_HUNGER;
        let loss = ((hunger - p::HARMFUL_HUNGER) * p::HEALTH_LOSS_PER_MEAL + span / 2) / span;
        (health - loss).max(0)
    } else if hunger < p::RECOVERY_HUNGER && health < ceiling {
        (health + third(p::HEALTH_GAIN_PER_DAY, meal) as i32).min(ceiling)
    } else {
        health
    }
}
