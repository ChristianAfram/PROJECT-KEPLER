//! Food economy: storage, sale, wages, a price.
//!
//! Owns `world.economy`, the granary, the treasury, every purse, and the
//! household fields from `farm_minutes` down. Runs daily, in this order.
//! 1. Wages. Treasury pays out 1/45 of itself per day, split by `farm_minutes`.
//!    Hinterland pays 0.45 pence per `craft_minutes`, on which a working couple
//!    feeds three children at the normal price. Both are zeroed. `income` is a
//!    30-day running average, started at the first payday.
//! 2. Granary loses 12 % a year to spoilage. Of the food beyond 600 days, 2 % a
//!    day is sold to the hinterland at half price into the treasury.
//! 3. Food is what the granary holds beyond `agriculture::seed_reserve`.
//!    `days_of_food` = food / `daily_need()`. The horizon is the days to the next
//!    harvest (mid month 9, or the end of month 10 while it is late), at least
//!    30. Price moves 5 % a day towards a target: `BASE_PRICE` when the store
//!    lasts 30 days beyond the horizon, up to 6x as it falls short, down to 0.6x
//!    when it lasts 240 to 480 days beyond it. `PriceRose` / `PriceFell` when 25 %
//!    off `price_logged`.
//! 4. Store bands with hysteresis: `GranaryLow` when it will not last the
//!    horizon, `GranaryEmpty` when even with the seed under one day is left,
//!    `GranaryRecovered` at horizon + 30. An empty store counts as restocked at
//!    30 days.
//! 5. Each household refills its pantry to 7 days of need, paying the price. When
//!    the store is not Ample and will not last, sales are rationed per head,
//!    never below the 60 % of need people can live on (less only if the granary
//!    holds less than that for everyone); at that level the seed gets eaten. Who
//!    cannot pay gets free relief grain up to 90 % of need, or 50 % when the store
//!    is Low or Empty, which wears people down within months. Households without
//!    anyone of a working occupation get the same share as those who pay.
//! 6. Purses above 60 days of food cost spend 1 % of the excess a day on goods,
//!    `Purse -> Hinterland`.
//! 7. `short_days` counts days with under 85 % of need in the pantry after
//!    shopping. `HouseholdShort` at 3, `HouseholdFed` at 88 % if the store is
//!    Ample or the pantry holds 3 days. `idle_days` counts days `income` is below
//!    the household's food cost; `WorkScarce` at 45, `WorkReturned` at 130 % of the
//!    cost. Households without a worker do not look for work.
//!
//! An empty valley is judged by the need of one adult.
//!
//! Causes: price from `store_event` (and, while Ample, what filled the store);
//! store from what filled it: a `gift` younger than 60 days, else the crop now
//! coming in (`last_sowing`, `season_causes`), else `last_harvest` (or founding);
//! a recovery also from the farmers who died or left, since fewer eat; short
//! from `store_event` if rationed, `price_event` and `workless` if too poor; work
//! from `price_event`, what filled the store (it sets the price and, through
//! sales, farm wages) and the open `weak` of the household's workers; an ending
//! cites its opening event plus what ended it.

use crate::clock::{DAY, Date, Tick};
use crate::events::EventKind;
use crate::ids::{EventId, HouseholdId};
use crate::ledger::{Food, Money};
use crate::people::daily_need;
use crate::systems::{System, agriculture};
use crate::world::{BASE_PRICE, FieldStage, StoreBand, World};

/// The treasury pays out one part in this many of itself per day.
const PAYOUT_DIVISOR: i64 = 45;
/// Hinterland pay, pence per 100 craft minutes.
const CRAFT_PENCE_PER_100_MIN: i64 = 45;
/// Days of the running income average.
const INCOME_DAYS: i64 = 30;
/// Daily spoilage is one part in this many (12 % a year).
const SPOIL_DIVISOR: i64 = 3_000;
/// Days of need the village keeps before it sells.
const EXPORT_ABOVE_DAYS: i64 = 600;
/// Share of the excess sold per day, percent.
const EXPORT_PERCENT: i64 = 2;
/// Day of year (0-based) the harvest is expected: month 9, day 16.
const HARVEST_DAY: i64 = 255;
/// First day of year a harvest may be coming in (mid month 8).
const HARVEST_OPENS: i64 = 225;
/// Day of year by which a late harvest is over (end of month 10).
const HARVEST_CLOSES: i64 = 300;
/// A harvest logged this recently is this season's, days.
const HARVEST_SEASON_DAYS: i64 = 120;
/// Shortest horizon the store is judged against, days.
const MIN_HORIZON_DAYS: i64 = 30;
/// Days beyond the horizon for a normal price and for recovery.
pub(super) const SPARE_DAYS: i64 = 30;
/// Days of stock at which an empty store counts as restocked.
const RESTOCKED_DAYS: i64 = 30;
/// Days beyond the horizon at which a glut starts to lower the price.
const GLUT_FROM_DAYS: i64 = 240;
/// Days beyond the horizon at which the price target bottoms out.
const GLUT_FULL_DAYS: i64 = 480;
const PRICE_MAX: i64 = 6 * BASE_PRICE;
const PRICE_MIN: i64 = BASE_PRICE * 6 / 10;
/// Daily price movement, percent of the price.
const PRICE_STEP_PERCENT: i64 = 5;
/// Price change worth an event, percent of the last logged price.
const PRICE_LOG_PERCENT: i64 = 25;
/// How long a gift counts as what restored the store, days.
const GIFT_MEMORY_DAYS: i64 = 60;
const PANTRY_DAYS: i64 = 7;
/// Shares of daily need, permille. People can live on the floor for long.
const RATION_FLOOR: i64 = 600;
/// The old and the orphaned share alike with those who can pay.
const RELIEF_WORKERLESS: i64 = 1000;
const RELIEF_AMPLE: i64 = 900;
const RELIEF_SCARCE: i64 = 500;
const SHORT_BELOW: i64 = 850;
const FED_FROM: i64 = 880;
const SHORT_AFTER_DAYS: i32 = 3;
/// Days of need in the pantry that end a shortage while the store is thin.
const STOCKED_DAYS: i64 = 3;
/// Purse kept before spending on goods, days of food cost.
const SAVINGS_DAYS: i64 = 60;
/// Share of the excess spent per day, percent.
const GOODS_PERCENT: i64 = 1;
const ADULT_AGE: i32 = 18;
const WORK_SCARCE_AFTER_DAYS: i32 = 45;
/// Income that ends `WorkScarce`, percent of food cost.
const WORK_RETURNED_PERCENT: i64 = 130;

pub struct Economy;

impl System for Economy {
    const NAME: &'static str = "economy";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let homes: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
        pay_wages(world, &homes);
        // An empty valley is judged by what a first settler would find there.
        let need = world.daily_need().max(daily_need(ADULT_AGE));
        spoil_and_export(world, need);
        let days = edible(world) / need;
        let horizon = horizon_days(world);
        world.economy.days_of_food = i32::try_from(days).unwrap_or(i32::MAX);
        move_price(world, days, horizon);
        update_band(world, need, days, horizon);
        let ration = ration_permille(world, need, days, horizon);
        for home in homes {
            let need = world.household_need(home);
            let shop = shop(world, home, need, ration);
            buy_goods(world, home, need);
            judge_food(world, home, shop);
            judge_work(world, home, need);
        }
    }
}

// ---- money and the store ---------------------------------------------------

fn pay_wages(world: &mut World, homes: &[HouseholdId]) {
    let farm_total: i64 = homes.iter().map(|h| world.household(*h).farm_minutes).sum();
    let pool = world.money.balance(Money::Treasury) / PAYOUT_DIVISOR;
    for &home in homes {
        let house = world.household(home);
        let (farm, craft) = (house.farm_minutes, house.craft_minutes);
        let mut pay = 0;
        if farm_total > 0 {
            pay += world.money.transfer(
                Money::Treasury,
                Money::Purse(home),
                pool * farm / farm_total,
            );
        }
        pay += world.money.transfer(
            Money::Hinterland,
            Money::Purse(home),
            craft * CRAFT_PENCE_PER_100_MIN / 100,
        );
        let house = &mut world.households[home.index()];
        house.income = if house.income == 0 {
            pay
        } else {
            // Rounded away from zero so the average can reach its target.
            let gap = pay - house.income;
            house.income + (gap + gap.signum() * (INCOME_DAYS - 1)) / INCOME_DAYS
        };
    }
    for house in &mut world.households {
        house.farm_minutes = 0;
        house.craft_minutes = 0;
    }
}

/// Grain in the store that is not set aside as seed.
fn edible(world: &World) -> i64 {
    (world.food.balance(Food::Granary) - agriculture::seed_reserve(world)).max(0)
}

fn spoil_and_export(world: &mut World, need: i64) {
    let spoiled = world.food.balance(Food::Granary) / SPOIL_DIVISOR;
    world.food.transfer(Food::Granary, Food::Spoiled, spoiled);
    let excess = edible(world) - EXPORT_ABOVE_DAYS * need;
    if excess > 0 {
        let sold =
            world
                .food
                .transfer(Food::Granary, Food::Exported, excess * EXPORT_PERCENT / 100);
        world.money.transfer(
            Money::Hinterland,
            Money::Treasury,
            sold * world.economy.price / 2 / 1000,
        );
    }
}

/// Days the store has to last: until the next harvest is in.
pub(super) fn horizon_days(world: &World) -> i64 {
    let today = i64::from(Date::at(world.tick).day_of_year());
    let in_already = world
        .agriculture
        .last_harvest
        .and_then(|e| world.events.get(e))
        .is_some_and(|e| world.tick - e.tick < HARVEST_SEASON_DAYS * DAY);
    let awaited = !in_already && (HARVEST_OPENS..HARVEST_CLOSES).contains(&today);
    let days = if awaited {
        HARVEST_CLOSES - today
    } else {
        let next = (HARVEST_DAY - today).rem_euclid(360);
        // An early harvest is in: the one after it is a year further off.
        if in_already && next < HARVEST_DAY - HARVEST_OPENS + 1 {
            next + 360
        } else {
            next
        }
    };
    days.max(MIN_HORIZON_DAYS)
}

fn price_target(days: i64, horizon: i64) -> i64 {
    let wanted = horizon + SPARE_DAYS;
    let surplus = days - horizon;
    if days < wanted {
        BASE_PRICE + (PRICE_MAX - BASE_PRICE) * (wanted - days) / wanted
    } else if surplus <= GLUT_FROM_DAYS {
        BASE_PRICE
    } else {
        let depth = surplus.min(GLUT_FULL_DAYS) - GLUT_FROM_DAYS;
        BASE_PRICE - (BASE_PRICE - PRICE_MIN) * depth / (GLUT_FULL_DAYS - GLUT_FROM_DAYS)
    }
}

fn move_price(world: &mut World, days: i64, horizon: i64) {
    let price = world.economy.price;
    let step = (price * PRICE_STEP_PERCENT / 100).max(1);
    let price = price + (price_target(days, horizon) - price).clamp(-step, step);
    world.economy.price = price;

    let from = world.economy.price_logged;
    if (price - from).abs() * 100 < from * PRICE_LOG_PERCENT {
        return;
    }
    let kind = if price > from {
        EventKind::PriceRose { from, to: price }
    } else {
        EventKind::PriceFell { from, to: price }
    };
    let mut causes = vec![world.economy.store_event];
    if world.economy.store_band == StoreBand::Ample {
        causes.extend(filled_by(world));
    }
    world.economy.price_event = world.emit(kind, &causes);
    world.economy.price_logged = price;
}

/// What last filled (or failed to fill) the store: a recent gift, else the crop
/// now being brought in, else the latest harvest, else the founding stock.
fn filled_by(world: &World) -> Vec<EventId> {
    let fields = &world.agriculture;
    if let Some((at, event)) = world.economy.gift
        && world.tick - at < GIFT_MEMORY_DAYS * DAY
    {
        return vec![event];
    }
    if fields.stage == FieldStage::Harvesting && fields.harvested_grams > 0 {
        // This harvest has no event of its own before it is over.
        let crop = fields.last_sowing.iter().chain(&fields.season_causes);
        return crop.copied().collect();
    }
    vec![fields.last_harvest.unwrap_or(EventId(0))]
}

fn update_band(world: &mut World, need: i64, days: i64, horizon: i64) {
    let grain = world.food.balance(Food::Granary);
    let old = world.economy.store_band;
    let enough = days >= horizon + SPARE_DAYS;
    let band = match old {
        _ if grain < need => StoreBand::Empty,
        StoreBand::Empty if days < RESTOCKED_DAYS => StoreBand::Empty,
        _ if enough => StoreBand::Ample,
        StoreBand::Ample if days >= horizon => StoreBand::Ample,
        _ => StoreBand::Low,
    };
    if band == old {
        return;
    }
    let days = world.economy.days_of_food;
    let kind = match band {
        StoreBand::Empty => EventKind::GranaryEmpty,
        StoreBand::Low => EventKind::GranaryLow { days },
        StoreBand::Ample => EventKind::GranaryRecovered { days },
    };
    let mut causes = filled_by(world);
    if band == StoreBand::Ample {
        // Farmers who died or left since the harvest: fewer mouths, less seed.
        causes.extend(&world.agriculture.labour_lost);
    }
    if old != StoreBand::Ample {
        causes.push(world.economy.store_event);
    }
    world.economy.store_band = band;
    world.economy.store_event = world.emit(kind, &causes);
}

/// Share of daily need anyone may buy today, permille. 1000 is no limit.
fn ration_permille(world: &World, need: i64, days: i64, horizon: i64) -> i64 {
    let planned = if world.economy.store_band == StoreBand::Ample {
        1000
    } else {
        (days * 1000 / horizon).clamp(RATION_FLOOR, 1000)
    };
    // When not even that much is there for everyone, share what there is.
    planned.min(world.food.balance(Food::Granary) * 1000 / need)
}

// ---- households ------------------------------------------------------------

#[derive(Clone, Copy)]
struct Shop {
    /// Share of daily need in the pantry, permille, at most 1000.
    obtained: i64,
    /// Fed today and not from hand to mouth: the store is ample or the pantry
    /// holds some days.
    secure: bool,
    rationed: bool,
    too_poor: bool,
}

fn shop(world: &mut World, home: HouseholdId, need: i64, ration: i64) -> Shop {
    let pantry = Food::Pantry(home);
    let purse = Money::Purse(home);
    let price = world.economy.price;
    let held = world.food.balance(pantry);
    let mut want = (PANTRY_DAYS * need - held).max(0);
    if ration < 1000 {
        want = want.min(need * ration / 1000);
    }
    let affordable = world.money.balance(purse) * 1000 / price;
    let bought = world
        .food
        .transfer(Food::Granary, pantry, want.min(affordable));
    world
        .money
        .transfer(purse, Money::Treasury, (bought * price + 999) / 1000);

    if affordable < want {
        let relief = if !has_worker(world, home) {
            RELIEF_WORKERLESS
        } else if world.economy.store_band == StoreBand::Ample {
            RELIEF_AMPLE
        } else {
            RELIEF_SCARCE
        };
        let gap = need * relief.min(ration) / 1000 - held - bought;
        world.food.transfer(Food::Granary, pantry, gap.max(0));
    }

    let enough = need * SHORT_BELOW / 1000;
    let obtained = (world.food.balance(pantry) * 1000 / need).min(1000);
    Shop {
        obtained,
        secure: obtained >= FED_FROM
            && (world.economy.store_band == StoreBand::Ample
                || world.food.balance(pantry) >= STOCKED_DAYS * need),
        rationed: ration < SHORT_BELOW,
        too_poor: affordable < want.min(enough - held),
    }
}

fn buy_goods(world: &mut World, home: HouseholdId, need: i64) {
    let keep = SAVINGS_DAYS * need * world.economy.price / 1000;
    let excess = world.money.balance(Money::Purse(home)) - keep;
    if excess > 0 {
        world.money.transfer(
            Money::Purse(home),
            Money::Hinterland,
            excess * GOODS_PERCENT / 100,
        );
    }
}

fn judge_food(world: &mut World, home: HouseholdId, shop: Shop) {
    let house = &mut world.households[home.index()];
    let open = house.short;
    if shop.obtained < SHORT_BELOW {
        house.short_days += 1;
    } else if open.is_none() || shop.obtained >= FED_FROM {
        house.short_days = 0;
    }
    let days = house.short_days;
    let workless = house.workless;
    match open {
        None if days >= SHORT_AFTER_DAYS => {
            let mut causes = Vec::new();
            if shop.rationed || !shop.too_poor {
                causes.push(world.economy.store_event);
            }
            if shop.too_poor {
                causes.push(world.economy.price_event);
                causes.extend(workless);
            }
            let permille = shop.obtained as i32;
            let event = world.emit_household(EventKind::HouseholdShort { permille }, &causes, home);
            world.households[home.index()].short = Some(event);
        }
        Some(opened) if shop.secure => {
            let ended_by = if blamed_the_store(world, opened) {
                world.economy.store_event
            } else {
                world.economy.price_event
            };
            world.emit_household(EventKind::HouseholdFed, &[opened, ended_by], home);
            world.households[home.index()].short = None;
        }
        _ => {}
    }
}

fn blamed_the_store(world: &World, short: EventId) -> bool {
    let causes = world.events.get(short).map(|e| e.causes.as_slice());
    causes.unwrap_or_default().iter().any(|c| {
        world.events.get(*c).is_some_and(|e| {
            matches!(
                e.kind,
                EventKind::GranaryLow { .. }
                    | EventKind::GranaryEmpty
                    | EventKind::GranaryRecovered { .. }
            )
        })
    })
}

fn judge_work(world: &mut World, home: HouseholdId, need: i64) {
    let cost = need * world.economy.price / 1000;
    let working = has_worker(world, home);
    let house = &mut world.households[home.index()];
    if !working {
        // Nobody here looks for work; the village keeps them.
        house.idle_days = 0;
        house.workless = None;
        return;
    }
    if house.income < cost {
        house.idle_days += 1;
    } else {
        house.idle_days = 0;
    }
    match house.workless {
        None if house.idle_days >= WORK_SCARCE_AFTER_DAYS => {
            let causes = livelihood_causes(world, home);
            let event = world.emit_household(EventKind::WorkScarce, &causes, home);
            world.households[home.index()].workless = Some(event);
        }
        Some(opened) if house.income * 100 >= cost * WORK_RETURNED_PERCENT => {
            house.workless = None;
            let mut causes = vec![opened];
            causes.extend(livelihood_causes(world, home));
            world.emit_household(EventKind::WorkReturned, &causes, home);
        }
        _ => {}
    }
}

fn has_worker(world: &World, home: HouseholdId) -> bool {
    let members = &world.household(home).members;
    members.iter().any(|p| world.person(*p).occupation.works())
}

/// What sets income against the cost of food: the price, the grain that
/// decides both the price and what the treasury has to pay farmers with, and
/// the weakness of those who should be earning.
pub(super) fn livelihood_causes(world: &World, home: HouseholdId) -> Vec<EventId> {
    let mut causes = vec![world.economy.price_event];
    causes.extend(filled_by(world));
    let members = world.household(home).members.iter();
    causes.extend(
        members
            .map(|p| world.person(*p))
            .filter(|p| p.occupation.works())
            .filter_map(|p| p.weak),
    );
    causes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::YEAR;
    use crate::commands::{self, Command};
    use crate::people::Occupation;
    use crate::sim::Sim;

    const WORK_MINUTES: i64 = 550;
    const HARVEST_GRAMS: i64 = 95_000_000;

    #[derive(Debug)]
    struct Seen {
        price: (i64, i64),
        purses: (i64, i64),
        treasury: (i64, i64),
        most_short: usize,
        /// Longest run of short days of any household.
        longest_short: i32,
        /// Household-days spent short.
        short_days: i64,
    }

    impl Seen {
        fn new() -> Self {
            Self {
                price: (i64::MAX, 0),
                purses: (i64::MAX, 0),
                treasury: (i64::MAX, 0),
                most_short: 0,
                longest_short: 0,
                short_days: 0,
            }
        }

        fn note(&mut self, w: &World) {
            let widen = |range: &mut (i64, i64), v: i64| *range = (range.0.min(v), range.1.max(v));
            widen(&mut self.price, w.economy.price);
            widen(&mut self.treasury, w.money.balance(Money::Treasury));
            let purses = w
                .resident_households()
                .map(|h| w.money.balance(Money::Purse(h.id)))
                .sum();
            widen(&mut self.purses, purses);
            let short: Vec<_> = w
                .resident_households()
                .filter(|h| h.short.is_some())
                .collect();
            let count = short.len();
            self.most_short = self.most_short.max(count);
            self.short_days += count as i64;
            let longest = short.iter().map(|h| h.short_days).max().unwrap_or(0);
            self.longest_short = self.longest_short.max(longest);
        }
    }

    fn work(w: &mut World) {
        let rest_day = (w.tick / DAY) % 7 == 0;
        for id in w.residents.clone() {
            let p = w.person(id);
            let home = p.household.index();
            match p.occupation {
                Occupation::Farmer => w.households[home].farm_minutes += WORK_MINUTES,
                Occupation::Woodcutter | Occupation::Crafter if !rest_day => {
                    w.households[home].craft_minutes += WORK_MINUTES;
                }
                _ => {}
            }
        }
    }

    fn eat(w: &mut World) {
        let homes: Vec<_> = w.resident_households().map(|h| h.id).collect();
        for home in homes {
            let need: i64 = w
                .household(home)
                .members
                .iter()
                .map(|p| daily_need(w.person(*p).age(w.tick)))
                .sum();
            w.food.transfer(Food::Pantry(home), Food::Eaten, need);
        }
    }

    /// Live `years`, with `yield_percent` of a normal harvest each month 9.
    fn live(w: &mut World, years: i64, yield_percent: i64) -> Seen {
        let mut seen = Seen::new();
        for _ in 0..years * YEAR / DAY {
            w.tick += DAY;
            if i64::from(Date::at(w.tick).day_of_year()) == HARVEST_DAY - 5 {
                let grams = HARVEST_GRAMS * yield_percent / 100;
                w.food.transfer(Food::Harvest, Food::Granary, grams);
                let kind = EventKind::HarvestDone {
                    grams,
                    lost_grams: 0,
                    per_ha_permille: 10 * yield_percent as i32,
                };
                w.agriculture.last_harvest = Some(w.emit(kind, &[EventId(0)]));
            }
            work(w);
            Economy::run(w);
            seen.note(w);
            eat(w);
        }
        assert_eq!(w.food.error(), 0);
        assert_eq!(w.money.error(), 0);
        seen
    }

    fn village(seed: u64) -> World {
        let mut w = Sim::new(seed).world().clone();
        // Nothing is sown in these tests, so no seed is set aside either.
        w.agriculture.stage = FieldStage::Growing;
        w
    }

    fn economy_events(w: &World, from: usize) -> usize {
        w.events
            .iter()
            .skip(from)
            .filter(|e| !matches!(e.kind, EventKind::HarvestDone { .. }))
            .count()
    }

    fn causes_of<'a>(w: &'a World, e: &crate::events::Event) -> Vec<&'a EventKind> {
        e.causes
            .iter()
            .filter_map(|c| w.events.get(*c))
            .map(|c| &c.kind)
            .collect()
    }

    #[test]
    fn good_harvests_keep_the_village_fed_and_quiet() {
        for seed in [1, 2, 3] {
            let mut w = village(seed);
            live(&mut w, 1, 100);
            let before = w.events.len();
            let seen = live(&mut w, 4, 100);
            let per_year = economy_events(&w, before) / 4;
            let still_short = w
                .resident_households()
                .filter(|h| h.short.is_some())
                .count();
            println!("seed {seed} good: {seen:?}, {per_year} events/year, short now {still_short}");
            assert!(seen.price.0 >= PRICE_MIN && seen.price.1 <= 2 * BASE_PRICE);
            assert_eq!(still_short, 0, "households still short");
            assert!(seen.treasury.0 > 100_000 && seen.treasury.1 < 10_000_000);
            assert!(seen.purses.0 > 100_000 && seen.purses.1 < 10_000_000);
            assert!(per_year < 15, "{per_year} economy events a year");
        }
    }

    #[test]
    fn failed_harvests_make_grain_dear_and_households_short() {
        for seed in [1, 2, 3] {
            let mut w = village(seed);
            live(&mut w, 1, 100);
            let before = w.events.len();
            let seen = live(&mut w, 2, 15);
            let third = live(&mut w, 1, 15);
            println!("seed {seed} third lean year: {third:?}");
            let events = economy_events(&w, before);
            println!("seed {seed} lean: {seen:?}, {events} events in 3 years");
            assert!(seen.price.1 > 2 * BASE_PRICE);
            assert!(seen.most_short > 25);
            let new: Vec<_> = w.events.iter().skip(before).collect();
            assert!(
                new.iter()
                    .any(|e| matches!(e.kind, EventKind::GranaryLow { .. }))
            );
            assert!(new.iter().any(|e| e.kind == EventKind::GranaryEmpty));
            assert!(
                new.iter()
                    .any(|e| matches!(e.kind, EventKind::PriceRose { .. }))
            );
            let rationed = new.iter().any(|e| {
                matches!(e.kind, EventKind::HouseholdShort { .. })
                    && causes_of(&w, e).iter().any(|k| {
                        matches!(k, EventKind::GranaryLow { .. } | EventKind::GranaryEmpty)
                    })
            });
            assert!(rationed, "no shortage blames the store");
        }
    }

    #[test]
    fn gift_grain_recovers_the_store_and_says_so() {
        let mut w = village(1);
        live(&mut w, 1, 100);
        live(&mut w, 1, 15);
        assert_ne!(w.economy.store_band, StoreBand::Ample);
        let gift = commands::apply(&mut w, Command::GiftGrain { tons: 100 });
        let before = w.events.len();
        live_days(&mut w, 30);
        assert_eq!(w.economy.store_band, StoreBand::Ample);
        let recovered = w
            .events
            .iter()
            .skip(before)
            .find(|e| matches!(e.kind, EventKind::GranaryRecovered { .. }))
            .expect("recovered");
        assert!(recovered.causes.contains(&gift));
        assert!(w.resident_households().all(|h| h.short.is_none()));
        assert!(
            w.events
                .iter()
                .skip(before)
                .any(|e| e.kind == EventKind::HouseholdFed)
        );
    }

    fn live_days(w: &mut World, days: i64) {
        live_days_without_work_for(w, days, None);
    }

    fn live_days_without_work_for(w: &mut World, days: i64, idle: Option<HouseholdId>) {
        for _ in 0..days {
            w.tick += DAY;
            work(w);
            if let Some(home) = idle {
                w.households[home.index()].farm_minutes = 0;
                w.households[home.index()].craft_minutes = 0;
            }
            Economy::run(w);
            eat(w);
        }
        assert_eq!(w.food.error(), 0);
        assert_eq!(w.money.error(), 0);
    }

    #[test]
    fn the_poor_are_fed_from_a_full_store_and_short_from_a_thin_one() {
        let mut w = village(1);
        let home = HouseholdId(0);
        w.money
            .transfer(Money::Purse(home), Money::Hinterland, i64::MAX);

        live_days_without_work_for(&mut w, 60, Some(home));
        let workless = w.household(home).workless.expect("no income");
        assert_eq!(w.household(home).short, None);

        // Not quite enough to reach the harvest: little rationing, less relief.
        let keep = horizon_days(&w) * 95 / 100 * w.daily_need();
        let surplus = w.food.balance(Food::Granary) - keep;
        w.food.transfer(Food::Granary, Food::Spoiled, surplus);
        live_days_without_work_for(&mut w, 15, Some(home));
        let short = w.household(home).short.expect("short");
        let causes = &w.events.get(short).expect("logged").causes;
        assert!(causes.contains(&workless));
        assert!(!blamed_the_store(&w, short));
    }

    #[test]
    fn the_old_are_kept_and_never_called_workless() {
        let mut w = village(1);
        let home = HouseholdId(0);
        for p in w.household(home).members.clone() {
            w.people[p.index()].occupation = Occupation::Elder;
        }
        w.money
            .transfer(Money::Purse(home), Money::Hinterland, i64::MAX);
        let keep = horizon_days(&w) * 95 / 100 * w.daily_need();
        let surplus = w.food.balance(Food::Granary) - keep;
        w.food.transfer(Food::Granary, Food::Spoiled, surplus);
        live_days(&mut w, 100);
        assert_eq!(w.household(home).workless, None);
        assert_eq!(w.household(home).short, None);
    }

    #[test]
    fn seed_is_not_counted_as_food() {
        let mut w = village(1);
        w.tick = DAY;
        Economy::run(&mut w);
        let days = w.economy.days_of_food;
        w.agriculture.stage = FieldStage::Fallow;
        Economy::run(&mut w);
        let seed_days = agriculture::seed_reserve(&w) / w.daily_need();
        assert!(seed_days > 30, "{seed_days}");
        assert!((i64::from(days - w.economy.days_of_food) - seed_days).abs() <= 10);
    }
}
