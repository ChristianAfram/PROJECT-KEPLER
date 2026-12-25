//! What each home earns, buys and eats, and what hunger does to those who live in it.
//!
//! The rules of `systems::economy` for a household and of `systems::people` for a
//! meal.
//!
//! Every home lives every day, which is most of the work there is. So for the month
//! their purses and pantries are laid out by field, in [`Hearths`], and reckoned
//! several at a time. They are whole numbers in `f64`: that is exact below 2^53, and
//! [`Part`] divides them as integers are divided.

use super::numbers::{economy as e, people as p};
use super::{Counts, Home, Lived};
use crate::people::{MAX, daily_need};
use crate::systems::people::HUNGRY_AT;
use crate::works::Gains;
use crate::world::StoreBand;

/// Pay is reckoned in this part of a penny.
const PENNY: i64 = 1_000_000;

/// Homes that are reckoned in one go.
const ABREAST: usize = 8;
type Row = [f64; ABREAST];

/// No purse or pantry comes near this, and what is reckoned with them stays exact.
const MOST: i64 = 1 << 40;

const PANTRY_DAYS: f64 = e::PANTRY_DAYS as f64;

/// The homes of a month by field. Yes is 1 and no is 0. The last block is filled up
/// with homes that own nothing and need nothing.
#[derive(Clone, Debug, Default)]
struct Block {
    need: Row,
    purse: Row,
    income: Row,
    idle_days: Row,
    works: Row,
    workless: Row,
    /// Whether they lack nothing and have only to fill up what they ate yesterday, as
    /// most homes on most days.
    steady: Row,
    /// Minutes of work an hour by trade, and of all who fill the common store.
    hands: [Row; 6],
    gatherers: Row,
    // What the others are asked:
    pantry: Row,
    short_days: Row,
    short: Row,
    settled: Row,
}

/// Room for the homes of one settlement while it lives a month. Whoever steps many
/// settlements uses the same room for all.
#[derive(Clone, Debug, Default)]
pub struct Hearths {
    blocks: Vec<Block>,
    pub(super) homes: usize,
    pub(super) heads: i64,
    /// Homes that are short of food.
    pub(super) short: usize,
}

/// What a home finds on the market of the day.
struct Table {
    /// Left for whoever comes next.
    store: f64,
    price: f64,
    of_price: Part,
    ration: f64,
    ample: bool,
    /// Share of their need the poor are given, without and with somebody who works.
    relief: [f64; 2],
    now: i32,
}

/// What homes took and gave in a day.
#[derive(Default)]
struct Sums {
    taken: Row,
    paid: Row,
    spent: Row,
    eaten: Row,
}

/// Division of whole numbers by a whole number, with one product: the quotient is
/// moved to the middle between two parts, too far from any half for an error in its
/// last digits to matter, and rounded.
#[derive(Clone, Copy)]
struct Part {
    inverse: f64,
    middle: f64,
}

/// Up here `f64` has no room for fractions.
const NO_FRACTIONS: f64 = 6_755_399_441_055_744.0;

impl Part {
    const fn of(whole: f64) -> Self {
        Self {
            inverse: 1.0 / whole,
            middle: 0.5 - 0.5 / whole,
        }
    }

    #[inline(always)]
    fn down(self, x: f64) -> f64 {
        (x * self.inverse - self.middle + NO_FRACTIONS) - NO_FRACTIONS
    }

    #[inline(always)]
    fn up(self, x: f64) -> f64 {
        (x * self.inverse + self.middle + NO_FRACTIONS) - NO_FRACTIONS
    }
}

const PENNIES: Part = Part::of(PENNY as f64);
const THOUSANDTH: Part = Part::of(1000.0);
const HUNDREDTH: Part = Part::of(100.0);
const OF_INCOME: Part = Part::of(e::INCOME_DAYS as f64);

// These take one step for several homes, there being no NaN here.
#[inline(always)]
fn yes(is: bool) -> f64 {
    if is { 1.0 } else { 0.0 }
}

#[inline(always)]
fn least(a: f64, b: f64) -> f64 {
    if a < b { a } else { b }
}

#[inline(always)]
fn most(a: f64, b: f64) -> f64 {
    if a > b { a } else { b }
}

fn total(row: &Row) -> i64 {
    row.iter().sum::<f64>() as i64
}

impl Hearths {
    pub(super) fn load(&mut self, homes: &[Home]) {
        self.blocks.clear();
        (self.homes, self.heads) = (homes.len(), 0);
        self.short = homes.iter().filter(|h| h.short).count();
        for some in homes.chunks(ABREAST) {
            let mut block = Block {
                settled: [1.0; ABREAST],
                steady: [1.0; ABREAST],
                ..Block::default()
            };
            for (n, home) in some.iter().enumerate() {
                assert!(home.purse < MOST && home.pantry < MOST && home.income < MOST);
                self.heads += home.souls.len() as i64;
                block.need[n] = home.need as f64;
                block.pantry[n] = home.pantry as f64;
                block.purse[n] = home.purse as f64;
                block.income[n] = home.income as f64;
                block.short_days[n] = f64::from(home.short_days);
                block.idle_days[n] = f64::from(home.idle_days);
                block.works[n] = yes(home.works());
                block.short[n] = yes(home.short);
                block.workless[n] = yes(home.workless);
                block.settled[n] = yes(home.settled);
                block.set_hands(n, &home.hands);
                block.look_after(n);
            }
            self.blocks.push(block);
        }
    }

    pub(super) fn stow(&self, homes: &mut [Home]) {
        for (some, block) in homes.chunks_mut(ABREAST).zip(&self.blocks) {
            for (n, home) in some.iter_mut().enumerate() {
                home.pantry = block.pantry[n] as i64;
                home.purse = block.purse[n] as i64;
                home.income = block.income[n] as i64;
                home.short_days = block.short_days[n] as i32;
                home.idle_days = block.idle_days[n] as i32;
                home.short = block.short[n] != 0.0;
                home.workless = block.workless[n] != 0.0;
            }
        }
    }

    /// What is in the pantry burns, and the night does nobody good.
    pub(super) fn burn(&mut self, n: usize) -> i64 {
        let block = &mut self.blocks[n / ABREAST];
        (block.settled[n % ABREAST], block.steady[n % ABREAST]) = (0.0, 0.0);
        std::mem::take(&mut block.pantry[n % ABREAST]) as i64
    }
}

impl Counts {
    /// The common store pays every day for what was done for it, by the hour; what
    /// crafters make is sold beyond the map.
    pub(super) fn pay_wages(&mut self, gains: &Gains, hearths: &mut Hearths) {
        let hours = &self.hours;
        let worked = hours.iter().zip(self.hands);
        let total_hours: i64 = worked.map(|(hours, hands)| hands * hours[0]).sum();
        let pool = self.market.treasury / e::PAYOUT_DIVISOR;
        let pay = hours.map(|[common, own]| {
            let share = i128::from(pool) * i128::from(common) * i128::from(PENNY);
            let share = share.checked_div(i128::from(total_hours)).unwrap_or(0);
            let craft = own * e::CRAFT_PENCE_PER_100_MIN * gains.craft;
            [share as i64, craft * (PENNY / 1000) / 100_000].map(per_minute)
        });
        let wages_for = pay.map(|[wage, _]| wage);
        // Only crafters and woodcutters sell.
        let sales_for = [pay[4][1], pay[5][1]];
        let (mut wages, mut sales) = (Row::default(), Row::default());
        for block in &mut hearths.blocks {
            block.earn(&wages_for, &sales_for, &mut wages, &mut sales);
        }
        self.market.treasury -= total(&wages);
        self.money.earned += total(&sales);
    }

    pub(super) fn feed_homes(&mut self, ration: i64, hearths: &mut Hearths) {
        let relief = self.customs.relief();
        let ample = self.market.band == StoreBand::Ample;
        let relief = if ample {
            [e::RELIEF_KEPT, relief.ample]
        } else {
            [relief.workerless, relief.scarce]
        };
        let price = self.market.price as f64;
        let mut table = Table {
            store: self.market.store_g as f64,
            price,
            of_price: Part::of(price),
            ration: ration as f64,
            ample,
            relief: relief.map(|share| share.min(ration) as f64),
            now: self.months(),
        };
        let mut sums = Sums::default();
        // Nobody buys more than a full pantry or is given more than a day's food, so
        // mostly there is enough whoever comes first.
        let plenty = self.market.store_g >= (e::PANTRY_DAYS + 1) * self.need;
        let usual = plenty && ration >= 1000;
        let mut went_short = false;
        for (some, block) in self.homes.chunks_mut(ABREAST).zip(&mut hearths.blocks) {
            block.judge_work(price);
            let left = if usual {
                block.fill_up(price, &mut sums)
            } else {
                [1.0; ABREAST]
            };
            if left == Row::default() {
                continue;
            }
            for (n, home) in some.iter_mut().enumerate() {
                if left[n] == 0.0 {
                    continue;
                }
                let was_short = block.short[n] != 0.0;
                let ate = block.live(n, &mut table, &mut sums);
                if ate < block.need[n] || block.settled[n] == 0.0 {
                    let before = home.hands;
                    home.feel(ate as i64, table.now);
                    block.settled[n] = yes(home.settled);
                    if home.hands != before {
                        block.set_hands(n, &home.hands);
                        for (sum, (now, before)) in
                            self.hands.iter_mut().zip(home.hands.iter().zip(before))
                        {
                            *sum += i64::from(*now) - i64::from(before);
                        }
                    }
                }
                block.look_after(n);
                let short = block.short[n] != 0.0;
                hearths.short += usize::from(short);
                hearths.short -= usize::from(was_short);
                went_short |= short && !was_short;
            }
        }
        self.market.store_g -= total(&sums.taken);
        self.market.treasury += total(&sums.paid);
        self.food.eaten += total(&sums.eaten);
        self.money.spent += total(&sums.spent);
        if went_short {
            self.live_through(Lived::WentShort, self.market.band_event);
        }
    }
}

/// Four thousand pence a minute are more than any store can pay.
fn per_minute(pay: i64) -> f64 {
    f64::from(u32::try_from(pay).unwrap_or(u32::MAX))
}

impl Block {
    fn set_hands(&mut self, n: usize, hands: &[u32; 6]) {
        for (row, hands) in self.hands.iter_mut().zip(hands) {
            row[n] = f64::from(*hands);
        }
        self.gatherers[n] = f64::from(hands[..4].iter().sum::<u32>());
    }

    fn look_after(&mut self, n: usize) {
        let full = self.pantry[n] == (PANTRY_DAYS - 1.0) * self.need[n];
        let well = self.settled[n] != 0.0 && self.short[n] == 0.0 && self.short_days[n] == 0.0;
        self.steady[n] = yes(full && well);
    }

    fn earn(
        &mut self,
        wages_for: &[f64; 6],
        sales_for: &[f64; 2],
        wages: &mut Row,
        sales: &mut Row,
    ) {
        let (mut wage, mut sale) = (Row::default(), Row::default());
        let add = |sum: &mut Row, hands: &Row, pay: f64| {
            if pay > 0.0 {
                (0..ABREAST).for_each(|n| sum[n] += hands[n] * pay);
            }
        };
        // On most days all who fill the store worked as long.
        if wages_for[..4].iter().all(|pay| *pay == wages_for[0]) {
            add(&mut wage, &self.gatherers, wages_for[0]);
        } else {
            for (hands, pay) in self.hands[..4].iter().zip(wages_for) {
                add(&mut wage, hands, *pay);
            }
        }
        for n in 0..2 {
            add(&mut wage, &self.hands[4 + n], wages_for[4 + n]);
            add(&mut sale, &self.hands[4 + n], sales_for[n]);
        }
        for n in 0..ABREAST {
            let (wage, sale) = (PENNIES.down(wage[n]), PENNIES.down(sale[n]));
            wages[n] += wage;
            sales[n] += sale;
            let earned = wage + sale;
            self.purse[n] += earned;
            // Rounded away from zero so the average can reach its target.
            let gap = earned - self.income[n];
            let step = OF_INCOME.up(most(gap, -gap)) * (1.0 - 2.0 * yes(gap < 0.0));
            let first = yes(self.income[n] == 0.0);
            self.income[n] += first * gap + (1.0 - first) * step;
        }
    }

    /// The price of a day's food against the income.
    fn judge_work(&mut self, price: f64) {
        for n in 0..ABREAST {
            let (income, works) = (self.income[n], self.works[n]);
            let cost = THOUSANDTH.down(self.need[n] * price);
            let idle = yes(income < cost) * (self.idle_days[n] + 1.0);
            let scarce = yes(idle >= f64::from(e::WORK_SCARCE_AFTER_DAYS));
            let still = yes(income * 100.0 < cost * e::WORK_RETURNED_PERCENT as f64);
            // Where nobody looks for work the village keeps them.
            self.idle_days[n] = works * idle;
            self.workless[n] = works * most(scarce, still * self.workless[n]);
        }
    }

    /// The day of those who are steady and can pay. Returns who is left.
    fn fill_up(&mut self, price: f64, sums: &mut Sums) -> Row {
        let mut left = Row::default();
        for n in 0..ABREAST {
            let need = self.need[n];
            let worth = need * price;
            let pence = THOUSANDTH.up(worth);
            let rest = self.purse[n] - pence;
            let can = self.steady[n] * yes(rest >= 0.0);
            let goods = goods_for(rest, worth);
            self.purse[n] -= can * (pence + goods);
            sums.taken[n] += can * need;
            sums.eaten[n] += can * need;
            sums.paid[n] += can * pence;
            sums.spent[n] += can * goods;
            left[n] = 1.0 - can;
        }
        left
    }

    /// Shop, eat and be judged for a day. Returns what they ate.
    fn live(&mut self, n: usize, table: &mut Table, sums: &mut Sums) -> f64 {
        let (need, price) = (self.need[n], table.price);
        let (mut purse, mut pantry) = (self.purse[n], self.pantry[n]);
        let mut want = most(PANTRY_DAYS * need - pantry, 0.0);
        if table.ration < 1000.0 {
            want = least(want, THOUSANDTH.down(need * table.ration));
        }
        let poor = purse * 1000.0 < want * price;
        let means = if poor {
            table.of_price.down(purse * 1000.0)
        } else {
            want
        };
        let bought = least(means, table.store);
        let paid = least(THOUSANDTH.up(bought * price), purse);
        purse -= paid;
        pantry += bought;
        let mut taken = bought;
        if poor {
            let share = table.relief[usize::from(self.works[n] != 0.0)];
            let lacking = most(THOUSANDTH.down(need * share) - pantry, 0.0);
            let given = least(lacking, table.store - bought);
            pantry += given;
            taken += given;
        }
        table.store -= taken;
        let goods = goods_for(purse, need * price);
        self.purse[n] = purse - goods;
        self.judge_food(n, pantry, table.ample);

        let ate = least(pantry, need);
        self.pantry[n] = pantry - ate;
        sums.taken[n] += taken;
        sums.paid[n] += paid;
        sums.spent[n] += goods;
        sums.eaten[n] += ate;
        ate
    }

    fn judge_food(&mut self, n: usize, pantry: f64, ample: bool) {
        let need = self.need[n];
        let was_short = self.short[n] != 0.0;
        let fed = pantry * 1000.0 >= need * e::FED_FROM as f64;
        if pantry * 1000.0 < need * e::SHORT_BELOW as f64 {
            self.short_days[n] += 1.0;
        } else if !was_short || fed {
            self.short_days[n] = 0.0;
        }
        if !was_short {
            self.short[n] = yes(self.short_days[n] >= f64::from(e::SHORT_AFTER_DAYS));
        } else if fed && (ample || pantry >= e::STOCKED_DAYS as f64 * need) {
            self.short[n] = 0.0;
        }
    }
}

/// Goods from beyond the map, for what is not kept for bad times. `worth` is that of a
/// day's food, in thousandths of a penny.
#[inline(always)]
fn goods_for(purse: f64, worth: f64) -> f64 {
    let kept = THOUSANDTH.down(e::SAVINGS_DAYS as f64 * worth);
    HUNDREDTH.down(most(purse - kept, 0.0) * e::GOODS_PERCENT as f64)
}

// ---- hunger ----------------------------------------------------------------

/// A daily amount by the meal.
const fn thirds(daily: i64) -> [i32; 3] {
    let [one, two, all] = [daily / 3, daily * 2 / 3, daily];
    [one as i32, (two - one) as i32, (all - two) as i32]
}

pub(super) fn ceiling(age: i32) -> i32 {
    let lost = (age - p::AGEING_AGE).max(0) * p::CEILING_LOSS_PER_YEAR;
    (MAX - lost).max(p::CEILING_FLOOR)
}

impl Home {
    /// Live a day on `got` grams, as `systems::people` serves it: the same share
    /// for all up to what does no lasting harm, then the children first.
    fn feel(&mut self, got: i64, now: i32) {
        let children = self.souls.iter().map(|s| s.age(now)).filter(|a| *a < 14);
        let child_need: i64 = children.map(daily_need).sum();
        let need = self.need.max(1);
        let base = need * p::SUBSISTENCE_PERMILLE / 1000;
        let child_got = if got <= base {
            got * child_need / need
        } else {
            (child_need * p::SUBSISTENCE_PERMILLE / 1000 + got - base).min(child_need)
        };
        let of_children = Meals::of(child_need, child_got);
        let of_adults = Meals::of(need - child_need, got - child_got);
        let (mut settled, mut changed) = (true, false);
        for soul in &mut self.souls {
            let age = soul.age(now);
            let meals = if age < 14 { &of_children } else { &of_adults };
            let ceiling = ceiling(age);
            let (mut hunger, mut health) = (i32::from(soul.hunger), i32::from(soul.health));
            if hunger == 0 && meals.target == 0 {
                // Three meals of a day on which nothing is amiss.
                health = if health > ceiling {
                    health - 1
                } else {
                    (health + p::HEALTH_GAIN_PER_DAY as i32).min(ceiling)
                };
            } else {
                for meal in 0..3 {
                    hunger = meals.next_hunger(hunger, meal);
                    health = next_health(health, hunger, ceiling, meal);
                }
            }
            changed |= health != i32::from(soul.health);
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
        if changed {
            self.count_hands();
        }
    }
}

/// The meals of a day for those who get the same share of what they need.
struct Meals {
    /// Hunger that such meals lead to, and by how much each may raise it.
    target: i32,
    rise: [i32; 3],
}

impl Meals {
    fn of(need: i64, got: i64) -> Self {
        if got >= need {
            return Self {
                target: 0,
                rise: [0; 3],
            };
        }
        const RISE: [i32; 3] = thirds(p::HUNGER_PER_DAY);
        let missed = (((need - got) * 1000 + need - 1) / need) as i32;
        Self {
            target: (p::HUNGER_TARGET_SPAN as i32 * missed / 1000).min(MAX),
            rise: RISE.map(|rise| (rise * missed + 999) / 1000),
        }
    }

    fn next_hunger(&self, hunger: i32, meal: usize) -> i32 {
        if hunger < self.target {
            (hunger + self.rise[meal]).min(self.target)
        } else {
            hunger - ((hunger - self.target) * p::HUNGER_RELIEF_PERMILLE + 999) / 1000
        }
    }
}

fn next_health(health: i32, hunger: i32, ceiling: i32, meal: usize) -> i32 {
    const GAIN: [i32; 3] = thirds(p::HEALTH_GAIN_PER_DAY);
    let health = health - i32::from(health > ceiling && meal == 0);
    if hunger > p::HARMFUL_HUNGER {
        let span = MAX - p::HARMFUL_HUNGER;
        let loss = ((hunger - p::HARMFUL_HUNGER) * p::HEALTH_LOSS_PER_MEAL + span / 2) / span;
        (health - loss).max(0)
    } else if hunger < p::RECOVERY_HUNGER && health < ceiling {
        (health + GAIN[meal]).min(ceiling)
    } else {
        health
    }
}
