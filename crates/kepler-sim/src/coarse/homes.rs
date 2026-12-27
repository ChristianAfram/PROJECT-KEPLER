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
use super::{Counts, Home, Lived, NO_TRADE, Soul, slot_of};
use crate::people::{MAX, daily_need};
use crate::systems::people::HUNGRY_AT;
use crate::works::{Gains, Work, Works};
use crate::world::StoreBand;

/// Pay is reckoned in this part of a penny.
const PENNY: i64 = 1_000_000;

/// Homes that are reckoned in one go.
const ABREAST: usize = 8;
type Row = [f64; ABREAST];

/// More than anybody asks for.
const NO_LIMIT: f64 = 1e9;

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
    /// What they got today for their work but silver, in pence.
    in_kind: Row,
    // What the others are asked:
    pantry: Row,
    short_days: Row,
    short: Row,
    settled: Row,
    /// What they ate today, and whether somebody goes hungry or has not got over it.
    ate: Row,
    uneasy: Row,
}

/// Room for the homes of one settlement while it lives a month. Whoever steps many
/// settlements uses the same room for all.
#[derive(Clone, Debug)]
pub struct Hearths {
    blocks: Vec<Block>,
    /// By home, who sits at its table, once somebody there goes hungry or has to get
    /// well. For all others nothing changes in a month.
    tables: Vec<Table>,
    seats: Vec<Seat>,
    pub(super) heads: i64,
    /// Homes that are short of food.
    pub(super) short: usize,
    /// What the works are worth, and of each how much use is left, which it follows from.
    pub(super) gains: Gains,
    left: Vec<i64>,
}

/// A night in which a house burns: health it takes from everybody who has more than is
/// spared.
pub(super) struct Night {
    pub toll: i16,
    pub spared: i16,
}

/// What a home finds on the market of the day.
struct Market {
    price: f64,
    of_price: Part,
    ration: f64,
    ample: f64,
    /// Share of their need the poor are given, without and with somebody who works.
    relief: [f64; 2],
}

/// What homes took and gave in a day.
#[derive(Default)]
struct Sums {
    taken: Row,
    paid: Row,
    spent: Row,
    eaten: Row,
    short: Row,
    fell_short: Row,
}

/// What homes get out of the store for their work.
#[derive(Default)]
struct Shares {
    /// By trade.
    a_minute: [f64; 6],
    price: f64,
    kept: Row,
    feasted: Row,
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

/// `is` is a yes or a no. Two amounts are chosen from without a step aside.
#[inline(always)]
fn pick(is: f64, yes: f64, no: f64) -> f64 {
    no + is * (yes - no)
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

impl Default for Hearths {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            tables: Vec::new(),
            seats: Vec::new(),
            heads: 0,
            short: 0,
            gains: Gains::NONE,
            left: Vec::new(),
        }
    }
}

impl Hearths {
    /// To be asked again whenever the works may have changed.
    pub(super) fn worth(&mut self, works: &Works) {
        let left = || works.built.iter().map(Work::use_left);
        if !left().eq(self.left.iter().copied()) {
            self.left.clear();
            self.left.extend(left());
            self.gains = works.gains();
        }
    }

    pub(super) fn load(&mut self, homes: &[Home]) {
        self.left.clear();
        self.gains = Gains::NONE;
        self.blocks.clear();
        self.seats.clear();
        self.tables.clear();
        let full = homes.len().next_multiple_of(ABREAST);
        self.tables.resize(full, Table::BARE);
        self.heads = 0;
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
                block.set_hands(n, home.hands.map(f64::from));
                block.look_after(n);
            }
            self.blocks.push(block);
        }
    }

    /// The last day of a month is the first of the next month of life.
    pub(super) fn grow_older(&mut self, homes: &[Home], now: i32) {
        for (table, home) in self.tables.iter_mut().zip(homes) {
            if table.laid {
                table.child_need = home.child_need(now) as f64;
                table.served = false;
                for (seat, soul) in self.seats[table.seats()].iter_mut().zip(&home.souls) {
                    seat.grow_older(soul, now);
                }
            }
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
                home.settled = block.settled[n] != 0.0;
                for (hands, row) in home.hands.iter_mut().zip(&block.hands) {
                    *hands = row[n] as u32;
                }
            }
        }
        for (home, table) in homes.iter_mut().zip(&self.tables) {
            let seats = &self.seats[table.seats()];
            for (soul, seat) in home.souls.iter_mut().zip(seats) {
                (soul.hunger, soul.health) = (seat.hunger, seat.health);
                (soul.hungry, soul.weak) = (seat.hungry, seat.weak);
            }
        }
    }

    /// What is in the pantry burns. Returns how much that was.
    pub(super) fn burn(&mut self, n: usize, home: &Home, now: i32, night: Night) -> i64 {
        if !self.tables[n].laid {
            self.tables[n] = Table::lay(&mut self.seats, home, now);
        }
        (self.tables[n].uncounted, self.tables[n].served) = (true, false);
        for seat in &mut self.seats[self.tables[n].seats()] {
            seat.health = (seat.health - night.toll).max(seat.health.min(night.spared));
        }
        let block = &mut self.blocks[n / ABREAST];
        (block.settled[n % ABREAST], block.steady[n % ABREAST]) = (0.0, 0.0);
        std::mem::take(&mut block.pantry[n % ABREAST]) as i64
    }
}

impl Counts {
    /// The common store pays every day for what was done for it, by the hour; what
    /// crafters make is sold beyond the map, or by the rule of goods at the fairs.
    ///
    /// By the rule of bonds they also share by the hour what the store does not need, as
    /// nobody beyond the map buys it: it fills the pantries, and the rest is feasted on.
    pub(super) fn pay_wages(&mut self, gains: &Gains, hearths: &mut Hearths) {
        let spare = if self.rules.bonds {
            self.excess(gains).max(0) * e::EXPORT_PERCENT / 100
        } else {
            0
        };
        let worked = self.hours.iter().zip(self.hands);
        let total_hours: i64 = worked.map(|(hours, hands)| hands * hours[0]).sum();
        let pool = self.market.treasury / e::PAYOUT_DIVISOR;
        let (mut wages_for, mut sales_for) = ([0.0; 6], [0.0; 6]);
        let mut shares = Shares {
            price: self.market.price as f64,
            ..Shares::default()
        };
        // Most worked as long as those before them.
        let mut last = (0, 0);
        for (slot, [common, own]) in self.hours.into_iter().enumerate() {
            if common != last.0 {
                let share = i128::from(pool) * i128::from(common) * i128::from(PENNY);
                let total_hours = i128::from(total_hours);
                last = (common, share.checked_div(total_hours).unwrap_or(0));
            }
            let share = last.1;
            let craft = own * e::CRAFT_PENCE_PER_100_MIN * gains.craft;
            wages_for[slot] = per_minute(share as i64);
            let share = i128::from(spare) * i128::from(common) * i128::from(PENNY);
            let share = share.checked_div(i128::from(total_hours)).unwrap_or(0);
            shares.a_minute[slot] = per_minute(share as i64);
            sales_for[slot] = per_minute(craft * (PENNY / 1000) / 100_000);
        }
        // Only crafters and woodcutters sell.
        let mut sales_for = [sales_for[4], sales_for[5]];
        if self.rules.goods {
            let own = [self.hours[4][1], self.hours[5][1]];
            let minutes = (self.hands[4] * own[0] + self.hands[5] * own[1]) / 1000;
            let pay = self.craft_pay(minutes);
            sales_for = own.map(|own| per_minute(pay * own / 1000));
        }
        let (mut wages, mut sales) = (Row::default(), Row::default());
        for block in &mut hearths.blocks {
            if self.rules.bonds {
                block.share(&mut shares);
            }
            block.earn(&wages_for, &sales_for, &mut wages, &mut sales);
        }
        self.market.store_g -= total(&shares.kept) + total(&shares.feasted);
        self.food.eaten += total(&shares.feasted);
        self.market.treasury -= total(&wages);
        if self.rules.goods {
            self.wares.till -= total(&sales);
        } else {
            self.money.earned += total(&sales);
        }
    }

    pub(super) fn feed_homes(&mut self, ration: i64, hearths: &mut Hearths) {
        let relief = self.customs.relief();
        let ample = self.market.band == StoreBand::Ample;
        let mut relief = if ample {
            [e::RELIEF_KEPT, relief.ample]
        } else {
            [relief.workerless, relief.scarce]
        };
        if self.belief.as_ref().is_some_and(|b| b.open_stores > 0) {
            relief = relief.map(|share| share.max(e::RELIEF_KEPT));
        }
        let price = self.market.price as f64;
        let market = Market {
            price,
            of_price: Part::of(price),
            ration: if ration < 1000 {
                ration as f64
            } else {
                NO_LIMIT
            },
            ample: yes(ample),
            relief: relief.map(|share| share.min(ration) as f64),
        };
        let mut store = self.market.store_g as f64;
        let mut sums = Sums::default();
        // Nobody buys more than a full pantry or is given more than a day's food, so
        // mostly there is enough whoever comes first.
        let plenty = self.market.store_g >= (e::PANTRY_DAYS + 1) * self.need;
        let now = self.months();
        let (seats, tables) = (&mut hearths.seats, hearths.tables.chunks_mut(ABREAST));
        let mut dine = |b: usize, n: usize, block: &mut Block, tables: &mut [Table]| {
            let table = &mut tables[n];
            if !table.laid {
                *table = Table::lay(seats, &self.homes[b * ABREAST + n], now);
            }
            let at_table = &mut seats[table.seats()];
            if let Some(hands) = block.eat(n, table, at_table) {
                for (slot, sum) in self.hands.iter_mut().enumerate() {
                    *sum += (hands[slot] - block.hands[slot][n]) as i64;
                }
                block.set_hands(n, hands);
            }
        };
        for (b, (block, tables)) in hearths.blocks.iter_mut().zip(tables).enumerate() {
            if plenty && ration < 1000 {
                block.judge_work(price);
                block.live_all(&market, store, &mut sums);
                for n in 0..ABREAST {
                    if block.uneasy[n] != 0.0 {
                        dine(b, n, block, tables);
                    }
                }
                continue;
            }
            let mut left = [1.0; ABREAST];
            if !plenty {
                block.judge_work(price);
            } else if block.fill_up(price, &mut sums, &mut left) == 0.0 {
                continue;
            }
            for (n, left) in left.iter().enumerate() {
                if *left != 0.0 {
                    store -= block.live(n, &market, store, &mut sums);
                    if block.uneasy[n] != 0.0 {
                        dine(b, n, block, tables);
                    }
                }
            }
        }
        self.market.store_g -= total(&sums.taken);
        self.market.treasury += total(&sums.paid);
        self.food.eaten += total(&sums.eaten);
        self.pay_out(total(&sums.spent));
        hearths.short = (hearths.short as i64 + total(&sums.short)) as usize;
        if total(&sums.fell_short) > 0 {
            self.live_through(Lived::WentShort, self.market.band_event);
        }
    }
}

/// Four thousand pence a minute are more than any store can pay.
fn per_minute(pay: i64) -> f64 {
    f64::from(u32::try_from(pay).unwrap_or(u32::MAX))
}

impl Block {
    fn set_hands(&mut self, n: usize, hands: [f64; 6]) {
        for (row, hands) in self.hands.iter_mut().zip(hands) {
            row[n] = hands;
        }
        self.gatherers[n] = hands[..4].iter().sum();
    }

    #[inline(always)]
    fn look_after(&mut self, n: usize) {
        let full = yes(self.pantry[n] == (PANTRY_DAYS - 1.0) * self.need[n]);
        let fed = (1.0 - self.short[n]) * yes(self.short_days[n] == 0.0);
        self.steady[n] = self.settled[n] * full * fed;
    }

    /// What the store does not need goes to those who worked for it.
    fn share(&mut self, shares: &mut Shares) {
        for n in 0..ABREAST {
            let hands = self.hands.iter().zip(&shares.a_minute);
            let grams = PENNIES.down(hands.map(|(h, a_minute)| h[n] * a_minute).sum());
            let room = most(PANTRY_DAYS * self.need[n] - self.pantry[n], 0.0);
            let kept = least(grams, room);
            let feasted = grams - kept;
            self.pantry[n] += kept;
            shares.kept[n] += kept;
            shares.feasted[n] += feasted;
            // A feast is worth as much as what was sold beyond the map fetched.
            self.in_kind[n] = THOUSANDTH.down((kept + feasted / 2.0).floor() * shares.price);
            self.look_after(n);
        }
    }

    fn earn(
        &mut self,
        wages_for: &[f64; 6],
        sales_for: &[f64; 2],
        wages: &mut Row,
        sales: &mut Row,
    ) {
        // On most days all who fill the store worked as long.
        let mut gathered = Row::default();
        if wages_for[..4].iter().all(|pay| *pay == wages_for[0]) {
            (0..ABREAST).for_each(|n| gathered[n] = self.gatherers[n] * wages_for[0]);
        } else {
            for (hands, pay) in self.hands[..4].iter().zip(wages_for) {
                (0..ABREAST).for_each(|n| gathered[n] += hands[n] * pay);
            }
        }
        for n in 0..ABREAST {
            let makers = [self.hands[4][n], self.hands[5][n]];
            let paid = |pay: &[f64]| makers[0] * pay[0] + makers[1] * pay[1];
            let wage = PENNIES.down(gathered[n] + paid(&wages_for[4..]));
            let sale = PENNIES.down(paid(sales_for));
            wages[n] += wage;
            sales[n] += sale;
            let earned = wage + sale;
            self.purse[n] += earned;
            let earned = earned + self.in_kind[n];
            // Rounded away from zero so the average can reach its target.
            let gap = earned - self.income[n];
            let step = OF_INCOME.up(gap.abs()).copysign(gap);
            self.income[n] += pick(yes(self.income[n] == 0.0), gap, step);
        }
    }

    fn judge_work(&mut self, price: f64) {
        (0..ABREAST).for_each(|n| self.judge(n, self.need[n] * price));
    }

    /// What a day's food is worth against the income.
    #[inline(always)]
    fn judge(&mut self, n: usize, worth: f64) {
        let (income, works) = (self.income[n], self.works[n]);
        let cost = THOUSANDTH.down(worth);
        let idle = yes(income < cost) * (self.idle_days[n] + 1.0);
        let scarce = yes(idle >= f64::from(e::WORK_SCARCE_AFTER_DAYS));
        let still = yes(income * 100.0 < cost * e::WORK_RETURNED_PERCENT as f64);
        // Where nobody looks for work the village keeps them.
        self.idle_days[n] = works * idle;
        self.workless[n] = works * most(scarce, still * self.workless[n]);
    }

    /// `judge_work`, and the day of those who are steady and can pay. Returns how many
    /// are `left`.
    fn fill_up(&mut self, price: f64, sums: &mut Sums, left: &mut Row) -> f64 {
        for n in 0..ABREAST {
            let need = self.need[n];
            let worth = need * price;
            self.judge(n, worth);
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
        left.iter().sum()
    }

    /// A day of all of them, when there is enough for everybody.
    fn live_all(&mut self, market: &Market, store: f64, sums: &mut Sums) {
        for n in 0..ABREAST {
            self.live(n, market, store, sums);
        }
    }

    /// Shop, eat and be judged for a day, with so much in the store. Returns what was
    /// taken from it.
    #[inline(always)]
    fn live(&mut self, n: usize, market: &Market, store: f64, sums: &mut Sums) -> f64 {
        let (need, price) = (self.need[n], market.price);
        let (mut purse, mut pantry) = (self.purse[n], self.pantry[n]);
        let want = most(PANTRY_DAYS * need - pantry, 0.0);
        let want = least(want, THOUSANDTH.down(need * market.ration));
        let poor = yes(purse * 1000.0 < want * price);
        let means = pick(poor, market.of_price.down(purse * 1000.0), want);
        let bought = least(means, store);
        let paid = least(THOUSANDTH.up(bought * price), purse);
        purse -= paid;
        pantry += bought;
        let share = pick(self.works[n], market.relief[1], market.relief[0]);
        let lacking = most(THOUSANDTH.down(need * share) - pantry, 0.0);
        let given = poor * least(lacking, store - bought);
        pantry += given;
        let goods = goods_for(purse, need * price);
        self.purse[n] = purse - goods;

        let was_short = self.short[n];
        let lacks = yes(pantry * 1000.0 < need * e::SHORT_BELOW as f64);
        let fed = yes(pantry * 1000.0 >= need * e::FED_FROM as f64);
        let days = pick(lacks, self.short_days[n] + 1.0, {
            was_short * (1.0 - fed) * self.short_days[n]
        });
        let falls_short = yes(days >= f64::from(e::SHORT_AFTER_DAYS));
        let stocked = most(market.ample, yes(pantry >= e::STOCKED_DAYS as f64 * need));
        let short = pick(was_short, 1.0 - fed * stocked, falls_short);
        (self.short_days[n], self.short[n]) = (days, short);

        let ate = least(pantry, need);
        self.pantry[n] = pantry - ate;
        self.ate[n] = ate;
        self.uneasy[n] = most(yes(ate < need), 1.0 - self.settled[n]);
        self.look_after(n);
        let taken = bought + given;
        sums.taken[n] += taken;
        sums.paid[n] += paid;
        sums.spent[n] += goods;
        sums.eaten[n] += ate;
        sums.short[n] += short - was_short;
        sums.fell_short[n] += (1.0 - was_short) * short;
        taken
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

/// The table of one home.
#[derive(Clone, Copy, Debug)]
struct Table {
    laid: bool,
    /// Whether their health may have changed since their hands were counted.
    uncounted: bool,
    heads: u32,
    first: u32,
    /// What those under 14 need.
    child_need: f64,
    /// Whether they were served since their ages were asked: with what, and the meals
    /// that children and adults got of it.
    served: bool,
    got: f64,
    meals: [Meals; 2],
    courses: [Course; 2],
    /// Whether those meals left everybody as they were, so that the same again would.
    unmoved: bool,
}

/// What a day needs to know of somebody.
#[derive(Clone, Copy, Debug)]
struct Seat {
    hunger: i16,
    health: i16,
    /// Health that can be hoped for at this age.
    ceiling: i16,
    /// The place of their trade in `TRADES`, or `NO_TRADE`.
    slot: u8,
    child: bool,
    hungry: bool,
    weak: bool,
}

/// The meals of a day for those who get the same share of what they need.
#[derive(Clone, Copy, Debug)]
struct Meals {
    /// Hunger that such meals lead to, and by how much each may raise it.
    target: i32,
    rise: [i32; 3],
}

/// What the meals of a day do to all who come to them with the same hunger.
#[derive(Clone, Copy, Debug)]
struct Course {
    from: i16,
    after: i16,
    hungry: bool,
    /// Whether who was hungry still is.
    unfed: bool,
    /// Whether any of the meals leaves them so hungry that it harms.
    harms: bool,
    /// Health they lose and may regain, by the meal.
    loss: [i32; 3],
    gain: [i32; 3],
}

/// Hunger that is left of what is above the target, after a day.
static RELIEVED: [i16; MAX as usize + 1] = {
    let mut left = [0; MAX as usize + 1];
    let mut above = 0;
    while above <= MAX {
        let mut meal = 0;
        let mut hunger = above;
        while meal < 3 {
            hunger = relieved(hunger);
            meal += 1;
        }
        left[above as usize] = hunger as i16;
        above += 1;
    }
    left
};

/// The same after one meal.
const fn relieved(above: i32) -> i32 {
    above - (above * p::HUNGER_RELIEF_PERMILLE + 999) / 1000
}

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
    fn child_need(&self, now: i32) -> i64 {
        let children = self.souls.iter().map(|s| s.age(now)).filter(|a| *a < 14);
        children.map(daily_need).sum()
    }
}

impl Table {
    const BARE: Self = Self {
        laid: false,
        uncounted: false,
        heads: 0,
        first: 0,
        child_need: 0.0,
        served: false,
        got: 0.0,
        meals: [Meals {
            target: 0,
            rise: [0; 3],
        }; 2],
        courses: [Course::NONE; 2],
        unmoved: false,
    };

    fn lay(seats: &mut Vec<Seat>, home: &Home, now: i32) -> Self {
        let first = seats.len() as u32;
        seats.extend(home.souls.iter().map(|soul| {
            let mut seat = Seat {
                hunger: soul.hunger,
                health: soul.health,
                ceiling: 0,
                slot: slot_of(soul.trade) as u8,
                child: false,
                hungry: soul.hungry,
                weak: soul.weak,
            };
            seat.grow_older(soul, now);
            seat
        }));
        Self {
            laid: true,
            uncounted: true,
            heads: home.souls.len() as u32,
            first,
            child_need: home.child_need(now) as f64,
            ..Self::BARE
        }
    }

    fn seats(&self) -> std::ops::Range<usize> {
        let first = self.first as usize;
        first..first + self.heads as usize
    }
}

impl Block {
    /// What children and adults get of the food of a day, as `systems::people` serves
    /// it: the same share for all up to what does no lasting harm, then the children
    /// first.
    fn serve(need: f64, child_need: f64, got: f64) -> [Meals; 2] {
        let base = THOUSANDTH.down(need * p::SUBSISTENCE_PERMILLE as f64);
        let child_got = if got <= base {
            Part::of(need).down(got * child_need)
        } else {
            let safe = THOUSANDTH.down(child_need * p::SUBSISTENCE_PERMILLE as f64);
            least(safe + got - base, child_need)
        };
        [
            Meals::of(child_need, child_got),
            Meals::of(need - child_need, got - child_got),
        ]
    }

    /// The home lives a day on what it `ate`. Returns the hands it has now, if that
    /// changed.
    fn eat(&mut self, n: usize, table: &mut Table, seats: &mut [Seat]) -> Option<[f64; 6]> {
        let got = self.ate[n];
        if got != table.got || !table.served {
            (table.got, table.served) = (got, true);
            table.meals = Self::serve(self.need[n], table.child_need, got);
            table.courses = [Course::NONE; 2];
        } else if table.unmoved {
            return None;
        }
        let mut changed = std::mem::take(&mut table.uncounted);
        let (mut settled, mut moved) = (true, changed);
        for seat in &mut *seats {
            let class = usize::from(!seat.child);
            if table.courses[class].from != seat.hunger {
                table.courses[class] = table.meals[class].course(seat.hunger);
            }
            let [hunger, health] = seat.eat(&table.courses[class]);
            moved |= hunger | health;
            changed |= health;
            settled &= seat.hunger == 0 && seat.health >= seat.ceiling;
        }
        table.unmoved = !moved;
        self.settled[n] = yes(settled);
        self.look_after(n);
        changed.then(|| {
            let mut hands = [0; NO_TRADE + 1];
            for seat in seats.iter().filter(|s| !s.weak) {
                let minutes = p::MINUTES_PER_HOUR as i32 * i32::from(seat.health) / MAX;
                hands[usize::from(seat.slot)] += minutes;
            }
            [0, 1, 2, 3, 4, 5].map(|slot| f64::from(hands[slot]))
        })
    }
}

impl Course {
    /// Nobody comes with this hunger.
    const NONE: Self = Self {
        from: -1,
        after: 0,
        hungry: false,
        unfed: false,
        harms: false,
        loss: [0; 3],
        gain: [0; 3],
    };
}

impl Meals {
    fn of(need: f64, got: f64) -> Self {
        if got >= need {
            return Self {
                target: 0,
                rise: [0; 3],
            };
        }
        const RISE: [i32; 3] = thirds(p::HUNGER_PER_DAY);
        let missed = Part::of(need).up((need - got) * 1000.0) as i32;
        let rise = |meal: usize| (RISE[meal] * missed + 999) / 1000;
        Self {
            target: (p::HUNGER_TARGET_SPAN as i32 * missed / 1000).min(MAX),
            rise: [rise(0), rise(1), rise(2)],
        }
    }

    fn next_hunger(&self, hunger: i32, meal: usize) -> i32 {
        if hunger < self.target {
            (hunger + self.rise[meal]).min(self.target)
        } else {
            self.target + relieved(hunger - self.target)
        }
    }

    fn course(&self, from: i16) -> Course {
        const GAIN: [i32; 3] = thirds(p::HEALTH_GAIN_PER_DAY);
        let after = self.hunger_after(i32::from(from));
        let mut course = Course {
            from,
            after: after as i16,
            hungry: after >= HUNGRY_AT,
            unfed: after >= p::FED_BELOW,
            ..Course::NONE
        };
        let mut hunger = i32::from(from);
        for (meal, gain) in GAIN.into_iter().enumerate() {
            hunger = self.next_hunger(hunger, meal);
            if hunger > p::HARMFUL_HUNGER {
                let span = MAX - p::HARMFUL_HUNGER;
                let above = hunger - p::HARMFUL_HUNGER;
                course.loss[meal] = (above * p::HEALTH_LOSS_PER_MEAL + span / 2) / span;
                course.harms = true;
            } else if hunger < p::RECOVERY_HUNGER {
                course.gain[meal] = gain;
            }
        }
        course
    }

    /// `next_hunger` for all three.
    fn hunger_after(&self, hunger: i32) -> i32 {
        if hunger < self.target {
            let [one, two, three] = self.rise;
            (hunger + one + two + three).min(self.target)
        } else {
            self.target + i32::from(RELIEVED[(hunger - self.target) as usize])
        }
    }
}

impl Seat {
    fn grow_older(&mut self, soul: &Soul, now: i32) {
        let age = soul.age(now);
        self.child = age < 14;
        self.ceiling = ceiling(age) as i16;
    }

    /// Returns whether it changed anything about their hunger, and about how much they
    /// can work.
    fn eat(&mut self, course: &Course) -> [bool; 2] {
        let was = *self;
        let ceiling = i32::from(self.ceiling);
        let mut health = i32::from(self.health);
        if health > ceiling {
            health -= 1;
        }
        if course.harms {
            for (loss, gain) in course.loss.into_iter().zip(course.gain) {
                health = (health - loss).max(0);
                health = health.max((health + gain).min(ceiling));
            }
        } else {
            let gain: i32 = course.gain.iter().sum();
            health = health.max((health + gain).min(ceiling));
        }
        (self.hunger, self.health) = (course.after, health as i16);
        self.hungry = course.hungry | (self.hungry & course.unfed);
        self.weak = (health <= p::WEAK_AT) | (self.weak & (health <= p::REGAINED_AT));
        [
            (was.hunger, was.hungry) != (self.hunger, self.hungry),
            (was.health, was.weak) != (self.health, self.weak),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Homeland, Sim};

    /// Whatever a night of fire took from their health, the hands of a home are those of
    /// the people in it, also when the next meals neither heal nor harm.
    #[test]
    fn hands_are_counted_again_after_a_fire() {
        let founded = Counts::of(Sim::found(Homeland::Valley, 1).world());
        let night = || Night {
            toll: 150,
            spared: 300,
        };
        let mut unmoved = 0;
        for permille in (500..=1000).step_by(20) {
            let mut counts = founded.clone();
            for soul in counts.homes.iter_mut().flat_map(|h| &mut h.souls) {
                (soul.hunger, soul.health) = (400, 700);
            }
            counts.homes.iter_mut().for_each(Home::count_hands);
            let mut hearths = Hearths::default();
            hearths.load(&counts.homes);
            for n in 0..counts.homes.len() {
                hearths.burn(n, &counts.homes[n], counts.months(), night());
                let table = &mut hearths.tables[n];
                let seats = &mut hearths.seats[table.seats()];
                let block = &mut hearths.blocks[n / ABREAST];
                block.ate[n % ABREAST] = block.need[n % ABREAST] * f64::from(permille) / 1000.0;
                if let Some(hands) = block.eat(n % ABREAST, table, seats) {
                    block.set_hands(n % ABREAST, hands);
                }
                unmoved += i32::from(seats.iter().all(|s| s.health == 550));
            }
            hearths.stow(&mut counts.homes);
            for home in &mut counts.homes {
                let hands = home.hands;
                home.count_hands();
                assert_eq!(hands, home.hands, "{permille} permille");
            }
        }
        assert!(unmoved > 0, "no meal left everybody's health alone");
    }
}
