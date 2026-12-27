//! Food economy: storage, sale, wages, a price.
//!
//! Owns `world.economy`, the granary, the treasury, every purse, and the
//! household fields from `farm_minutes` down. Runs daily, in this order.
//! 1. Wages. Treasury pays out 1/45 of itself per day, split by `farm_minutes`.
//!    Hinterland pays 0.45 pence per `craft_minutes`, on which a working couple
//!    feeds three children at the normal price. Both are zeroed. `income` is a
//!    30-day running average, started at the first payday.
//! 2. Granary loses 12 % a year to spoilage. Of the food beyond 600 days (or
//!    what custom says), 2 % a day is sold to the hinterland at half price into
//!    the treasury.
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
//!    anyone of a working occupation get the same share as those who pay. These
//!    shares are a custom, and other customs share otherwise. While the player keeps
//!    the stores open whoever cannot pay gets that same share, and counts as fed
//!    if it is enough; the rations stay as they are.
//! 6. Purses above 60 days of food cost spend 1 % of the excess a day on goods,
//!    `Purse -> Hinterland`.
//! 7. `short_days` counts days with under 85 % of need in the pantry after
//!    shopping. `HouseholdShort` at 3, `HouseholdFed` at 88 % if the store is
//!    Ample or the pantry holds 3 days. `idle_days` counts days `income` is below
//!    the household's food cost; `WorkScarce` at 45, `WorkReturned` at 130 % of the
//!    cost. Households without a worker do not look for work.
//!
//! Works (`works::Gains`) can lower what spoils, raise what craft sells for, and
//! have more than one caravan call on the same day. What is lacking is reckoned
//! again for each; what the next months may bring counts only one a month.
//!
//! An empty valley is judged by the need of one adult.
//!
//! Where the homeland has livings besides the fields, the food that is expected
//! of the year-round ones until the next haul counts as if it were in the store,
//! unless the store runs out before it comes, and so does what caravans can bring
//! for what the treasury holds. Caravans are
//! bought from after spoilage. When the haul comes is the homeland's. The latest
//! seasons of these livings stand next to the harvest among the causes, the
//! largest first, behind any stock that is scarce, and what they or caravans brought counts as relief.
//!
//! Causes point the way of their effect, most important first.
//! - What goes wrong (`GranaryLow`, `GranaryEmpty`, `PriceRose`, `HouseholdShort`,
//!   `WorkScarce`) cites `stocked_by`: the last harvest, and while a crop is coming
//!   in what went wrong with it. If the village grew by a twentieth in three
//!   years, store and price cite the largest arrivals too, and first if the
//!   harvest was a good one. An order that opened the stores is named too when it
//!   gave away a twentieth of a year's food. A gift or a price fall never appears
//!   here. A price rise also cites the open `GranaryLow` / `GranaryEmpty`. A household is
//!   short from the open store event (it rations, and halves relief) and, if too
//!   poor, from the rise that made grain dear (`dear_event`, kept while the price
//!   is above normal even if it has begun to fall) and its `workless`. Work stops
//!   paying because of `dear_event`, `weak` workers, workers lost or mouths added
//!   at home, and the harvest that set price and wages.
//! - What gets better (`GranaryRecovered`, `PriceFell`, `HouseholdFed`,
//!   `WorkReturned`) cites `relieved_by`: what came in since the trouble began,
//!   be it a harvest, gifts younger than 60 days or, if a twentieth of the
//!   village went in the last months, the largest departures; for a household also the
//!   order that opened the stores, silver it was given, the recovery of the store,
//!   a price fall, work returning, a worker regained or its own fewer mouths. Then the event that opened the trouble. If nothing identifiable
//!   changed (the next harvest drew nearer), that one stands alone.

use crate::clock::{DAY, Date, Tick, YEAR};
use crate::commands::{Command, OpenStores, Recent};
use crate::customs::CustomKind;
use crate::events::{Event, EventKind};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Food, Money};
use crate::people::daily_need;
use crate::systems::works::makers;
use crate::systems::{System, agriculture, caravans, livings};
use crate::ties::given_lately;
use crate::works::WorkKind;
use crate::world::{BASE_PRICE, FieldStage, Regime, StockState, StoreBand, World};

/// The treasury pays out one part in this many of itself per day.
const PAYOUT_DIVISOR: i64 = 45;
/// Hinterland pay, pence per 100 craft minutes.
const CRAFT_PENCE_PER_100_MIN: i64 = 45;
/// Days of the running income average.
const INCOME_DAYS: i64 = 30;
/// Daily spoilage is one part in this many (12 % a year).
const SPOIL_DIVISOR: i64 = 3_000;
/// Share of the excess sold per day, percent.
const EXPORT_PERCENT: i64 = 2;
/// A harvest logged this recently is this season's, days.
const HARVEST_SEASON_DAYS: i64 = 120;
/// Shortest horizon the store is judged against, days.
const MIN_HORIZON_DAYS: i64 = 30;
/// Step in which the way to the horizon is looked at, days.
const CHECK_DAYS: i64 = 10;
/// Least part of a comfortable store that a poor outlook for the year after
/// makes of it, percent.
const FORESIGHT_PERCENT: i64 = 90;
/// Days beyond the horizon for a normal price and for recovery.
pub(crate) const SPARE_DAYS: i64 = 30;
/// Days of stock at which an empty store counts as restocked.
const RESTOCKED_DAYS: i64 = 30;
/// Days beyond the horizon at which a glut starts to lower the price.
const GLUT_FROM_DAYS: i64 = 240;
/// Days beyond the horizon at which the price target bottoms out.
const GLUT_FULL_DAYS: i64 = 480;
const PRICE_MAX: i64 = 6 * BASE_PRICE;
pub(crate) const PRICE_MIN: i64 = BASE_PRICE * 6 / 10;
/// Daily price movement, percent of the price.
const PRICE_STEP_PERCENT: i64 = 5;
/// Price change worth an event, percent of the last logged price.
const PRICE_LOG_PERCENT: i64 = 25;
/// How long a gift counts among what filled the store, days.
const GIFT_MEMORY_DAYS: i64 = 60;
/// How long what open stores gave away may be missed, and the least of it that
/// is, percent of what the village eats in a year.
const GIVEN_MEMORY: Tick = YEAR;
const GIVEN_PERCENT: i64 = 5;
/// How long a gift larger than the harvests counts as what fills a store.
const GIFT_FEEDS: Tick = 3 * YEAR;
/// Over this time comings and goings say whether the village has grown, days.
const MOUTHS_MEMORY_DAYS: i64 = 3 * 360;
/// How long those who went count as what relieved the store, days.
const GONE_MEMORY_DAYS: i64 = 120;
/// Share of the village by which it must have grown or shrunk for the largest
/// comings or goings to be named, percent, and how many of them.
const MOUTHS_PERCENT: i64 = 5;
const MAX_MOUTHS_CAUSES: usize = 3;
/// Most sources of food named together.
const MAX_FOOD_CAUSES: usize = 3;
/// Yield, permille of a perfect season, from which a harvest was a good one.
const GOOD_YIELD_PERMILLE: i32 = 900;
/// How far back a household's own changes explain why work stopped paying.
const HOME_MEMORY: Tick = 2 * YEAR;
/// Most events of one kind in a household cited together.
const MAX_HOME_CAUSES: usize = 2;
const PANTRY_DAYS: i64 = 7;
/// Shares of daily need, permille. People can live on the floor for long.
const RATION_FLOOR: i64 = 600;
/// Relief to homes without a worker while the store is ample: they share alike
/// with those who can pay.
const RELIEF_KEPT: i64 = 1000;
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
        let now = world.tick;
        let young = |days: i64| move |r: &Recent| now - r.tick < days * DAY;
        world.economy.gifts.retain(young(GIFT_MEMORY_DAYS));
        world.economy.mouths_gone.retain(young(MOUTHS_MEMORY_DAYS));
        world.economy.mouths_come.retain(young(MOUTHS_MEMORY_DAYS));
        world.powers.silver.retain(young(GIFT_MEMORY_DAYS));
        let missed = |o: &OpenStores| now - o.until < GIVEN_MEMORY;
        world.powers.open_stores.retain(missed);
        let homes: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
        pay_wages(world, &homes);
        let need = mouths(world);
        spoil_and_export(world, need);
        let horizon = horizon_days(world);
        for nth in 0..world.works.gains().caravans {
            let lacking = lacking(world, need, horizon);
            // The first would come without a hall to trade in.
            caravans::visit(world, lacking, nth > 0);
        }
        let (days, covered) = lasting_days(world, edible(world), need, horizon);
        world.livings.covered = covered;
        world.economy.days_of_food = i32::try_from(days).unwrap_or(i32::MAX);
        move_price(world, days, horizon);
        update_band(world, need, days, horizon);
        let ration = ration_permille(world, need, days, horizon);
        for home in homes {
            let need = world.household_need(home);
            let shop = shop(world, home, need, ration);
            buy_goods(world, home, need);
            judge_food(world, home, need, shop);
            judge_work(world, home, need);
        }
    }
}

// ---- money and the store ---------------------------------------------------

fn pay_wages(world: &mut World, homes: &[HouseholdId]) {
    let farm_total: i64 = homes.iter().map(|h| world.household(*h).farm_minutes).sum();
    let craft_gain = world.works.gains().craft;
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
            craft * CRAFT_PENCE_PER_100_MIN * craft_gain / 100_000,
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
pub(crate) fn edible(world: &World) -> i64 {
    (world.food.balance(Food::Granary) - agriculture::seed_reserve(world)).max(0)
}

/// Food that a village can sell to another land, grams: all beyond what custom
/// makes it buy for itself, enough until the next haul and some to spare. It
/// keeps more only from traders beyond the map, who pay half the price.
pub(crate) fn surplus(world: &World) -> i64 {
    let customs = &world.customs;
    let keeps = horizon_days(world) + customs.spare_days();
    edible(world) - keeps.min(customs.sell_above_days()) * mouths(world)
}

/// What everybody eats in a day. An empty valley is judged by what a first
/// settler would find there.
fn mouths(world: &World) -> i64 {
    world.daily_need().max(daily_need(ADULT_AGE))
}

fn spoil_and_export(world: &mut World, need: i64) {
    let spoiling = world.works.gains().spoiling;
    let spoiled = world.food.balance(Food::Granary) * spoiling / (1000 * SPOIL_DIVISOR);
    world.food.transfer(Food::Granary, Food::Spoiled, spoiled);
    let excess = edible(world) - world.customs.sell_above_days() * need;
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

/// Food that should still come in within `days` besides the haul, grams.
pub(super) fn expected_grams(world: &World, days: i64) -> i64 {
    livings::expected(world, days) + caravans::expected(world, days)
}

/// Days from now on which to look whether the store holds, up to `horizon`.
fn checkpoints(horizon: i64) -> impl Iterator<Item = i64> {
    (CHECK_DAYS..horizon)
        .step_by(CHECK_DAYS as usize)
        .chain([horizon])
}

/// How long the store lasts with what should still come in. If a gap opens on
/// the way, food that comes after it is no help: the store is then as good as one
/// that gives the same share to everyone until the horizon.
///
/// Where the haul comes from a herd that all can see, they also see whether it
/// will carry them through the year after. If it will not, food grows dearer,
/// though nobody starves today for the sake of next year. The second number is
/// the share of the need until then that is covered, permille: it says how deep
/// they must cut into what they would rather leave alive.
fn lasting_days(world: &World, held: i64, need: i64, horizon: i64) -> (i64, i64) {
    outlook(world, held, need, horizon).lasting_days(held)
}

fn outlook(world: &World, held: i64, need: i64, horizon: i64) -> Outlook {
    let next = horizon + YEAR / DAY;
    let haul = livings::herd_haul(world, horizon);
    Outlook {
        held,
        need,
        horizon,
        coming: checkpoints(horizon)
            .map(|day| (day, expected_grams(world, day)))
            .collect(),
        after: haul.map(|haul| (next, haul + expected_grams(world, next))),
        level: 1000,
    }
}

/// What a village can count on, from which follows what its store is worth. It holds
/// until something but the store changes.
#[derive(Clone, Debug)]
pub(crate) struct Outlook {
    /// Food in the store that may be eaten, grams.
    pub held: i64,
    /// What all eat in a day.
    pub need: i64,
    pub horizon: i64,
    /// Until such a day: what comes in.
    pub coming: Vec<(i64, i64)>,
    /// The same a year after the horizon, where the herds are the next haul.
    pub after: Option<(i64, i64)>,
    /// How dear all is there for the silver there is, 1000 being as ever.
    pub level: i64,
}

impl Outlook {
    fn lasting_days(&self, held: i64) -> (i64, i64) {
        let (need, horizon) = (self.need, self.horizon);
        let days = |(day, coming): (i64, i64)| {
            let food = held + coming;
            let over = food - day * need;
            if over < 0 {
                food * horizon / (day * need)
            } else {
                horizon + over / need
            }
        };
        let to_haul = self.coming.iter().map(|c| days(*c)).min().unwrap_or(0);
        let covered = |days: i64| (days * 1000 / horizon).clamp(0, 1000);
        let Some(after) = self.after.map(days) else {
            return (to_haul, covered(to_haul));
        };
        let foreseen = after.max((horizon + SPARE_DAYS) * FORESIGHT_PERCENT / 100);
        (to_haul.min(foreseen), covered(to_haul.min(after)))
    }

    /// What food would come to cost if there were so much more of it in the store, or
    /// less.
    pub fn worth(&self, more: i64) -> i64 {
        let held = (self.held + more).max(0);
        let worth = price_target(self.lasting_days(held).0, self.horizon);
        (worth * self.level / 1000).max(1)
    }
}

/// Grams that caravans would have to bring for the store to hold on every day up
/// to `horizon` with some to spare.
fn lacking(world: &World, need: i64, horizon: i64) -> i64 {
    let held = edible(world);
    let gap = |day: i64, haul: i64| {
        (day + world.customs.spare_days()) * need - held - haul - livings::expected(world, day)
    };
    let to_haul = checkpoints(horizon).map(|day| gap(day, 0)).max();
    let beyond = livings::herd_haul(world, horizon).map(|h| gap(horizon + YEAR / DAY, h));
    to_haul.max(beyond).unwrap_or(0)
}

/// The same as it stands now, for a caravan from another land.
pub(crate) fn wanted(world: &World) -> i64 {
    lacking(world, mouths(world), horizon_days(world))
}

pub(crate) fn outlook_of(world: &World) -> Outlook {
    outlook(world, edible(world), mouths(world), horizon_days(world))
}

/// Days the store has to last: until the next haul is in, by most the harvest.
pub(crate) fn horizon_days(world: &World) -> i64 {
    let today = i64::from(Date::at(world.tick).day_of_year());
    let haul = &world.homeland.profile().haul;
    let in_already = world
        .agriculture
        .last_harvest
        .filter(|_| haul.is_harvest)
        .and_then(|e| world.events.get(e))
        .is_some_and(|e| world.tick - e.tick < HARVEST_SEASON_DAYS * DAY);
    let awaited = !in_already && (haul.opens..haul.closes).contains(&today);
    let days = if awaited {
        haul.closes - today
    } else {
        let next = (haul.expected - today).rem_euclid(360);
        // An early harvest is in: the one after it is a year further off.
        if in_already && next < haul.expected - haul.opens + 1 {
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
    if price <= BASE_PRICE {
        world.economy.dear_event = None;
    }

    let from = world.economy.price_logged;
    if (price - from).abs() * 100 < from * PRICE_LOG_PERCENT {
        return;
    }
    let event = if price > from {
        let mut causes = strained_by(world);
        if world.economy.store_band != StoreBand::Ample {
            let store = world.economy.store_event;
            // One from before the harvest says less than the harvest does.
            let stale = harvesting(world) || world.agriculture.last_harvest > Some(store);
            causes.insert(if stale { causes.len() } else { 0 }, store);
        }
        let event = world.emit(EventKind::PriceRose { from, to: price }, &causes);
        if price > BASE_PRICE {
            world.economy.dear_event = Some(event);
        }
        event
    } else {
        // From a glut the price falls without having risen before.
        let since = world.economy.dear_event.unwrap_or(FOUNDING);
        let mut causes = store_relief(world, since);
        if causes.is_empty() {
            causes.push(main_haul(world));
        }
        world.emit(EventKind::PriceFell { from, to: price }, &causes)
    };
    world.economy.price_event = event;
    world.economy.price_logged = price;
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
    let mut causes = if band == StoreBand::Ample {
        let mut causes = relieved_by(world, world.economy.store_event);
        // Less spoiled on the way there.
        causes.extend(makers(world, &[WorkKind::Storehouse, WorkKind::Barn]));
        causes
    } else {
        strained_by(world)
    };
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
    // When not even that much is there for everyone, share what there is. More
    // than one day's need makes no difference, whatever was given.
    planned.min(world.food.balance(Food::Granary).min(need) * 1000 / need)
}

// ---- households ------------------------------------------------------------

#[derive(Clone, Copy)]
struct Shop {
    /// Share of daily need in the pantry, permille, at most 1000.
    obtained: i64,
    /// Fed today and not from hand to mouth: the store is ample or the pantry
    /// holds some days, or the stores stand open.
    secure: bool,
    rationed: bool,
    too_poor: bool,
    /// The command that opened the stores, if they got more because of it.
    eased_by: Option<EventId>,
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

    let mut eased_by = None;
    if affordable < want {
        let custom = world.customs.relief();
        let ample = world.economy.store_band == StoreBand::Ample;
        let relief = match (has_worker(world, home), ample) {
            (true, true) => custom.ample,
            (true, false) => custom.scarce,
            (false, true) => RELIEF_KEPT,
            (false, false) => custom.workerless,
        };
        let gap = |relief: i64| (need * relief.min(ration) / 1000 - held - bought).max(0);
        let open = world.powers.stores_opened_by(world.tick);
        let share = open.map_or(relief, |_| relief.max(RELIEF_KEPT));
        let given = world.food.transfer(Food::Granary, pantry, gap(share));
        let beyond = given - gap(relief);
        if beyond > 0 {
            eased_by = open;
            let stores = &mut world.powers.open_stores;
            if let Some(stores) = stores.iter_mut().find(|o| Some(o.event) == open) {
                stores.given += beyond;
            }
        }
    }

    let enough = need * SHORT_BELOW / 1000;
    let obtained = (world.food.balance(pantry) * 1000 / need).min(1000);
    Shop {
        obtained,
        secure: obtained >= FED_FROM
            && (world.economy.store_band == StoreBand::Ample
                || eased_by.is_some()
                || world.food.balance(pantry) >= STOCKED_DAYS * need),
        rationed: ration < SHORT_BELOW,
        too_poor: affordable < want.min(enough - held),
        eased_by,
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

fn judge_food(world: &mut World, home: HouseholdId, need: i64, shop: Shop) {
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
            // Only a store that is not Ample rations, or halves relief.
            let store = world.economy.store_event;
            let mut causes = Vec::new();
            if shop.too_poor {
                causes.extend(world.economy.dear_event);
                causes.extend(workless);
            }
            causes.insert(if shop.rationed { 0 } else { causes.len() }, store);
            causes.extend(burnt_pantry(world, home));
            let missing = need * (SHORT_BELOW - shop.obtained) / 1000;
            causes.extend(gifts_missed(world, home, missing));
            causes.extend(meagre_since(world, store));
            if world.customs.relief().workerless < SHORT_BELOW && !has_worker(world, home) {
                // The founders would have fed them like everybody else.
                causes.extend(world.customs.departure(CustomKind::Sharing));
            }
            let permille = shop.obtained as i32;
            let event = world.emit_household(EventKind::HouseholdShort { permille }, &causes, home);
            world.households[home.index()].short = Some(event);
        }
        Some(opened) if shop.secure => {
            let mut causes: Vec<EventId> = shop.eased_by.into_iter().collect();
            causes.extend(store_relief(world, opened));
            if blamed_poverty(world, opened) {
                causes.extend(silver_since(world, home, opened));
                causes.extend(price_fall(world, opened));
                causes.extend(home_events(world, home, opened, |e| {
                    e.kind == EventKind::WorkReturned
                }));
            }
            causes.extend(gone_from(world, home, opened));
            causes.extend(given_lately(world, home, opened));
            causes.push(opened);
            world.emit_household(EventKind::HouseholdFed, &causes, home);
            world.households[home.index()].short = None;
        }
        _ => {}
    }
}

/// The fire that took this household's pantry, if they had enough to eat until
/// the very day of it: without the fire they would not be short today.
fn burnt_pantry(world: &World, home: HouseholdId) -> Option<EventId> {
    let first_short = world.tick - Tick::from(SHORT_AFTER_DAYS - 1) * DAY;
    let day_before = first_short - DAY..first_short;
    let events = world.events.iter().rev();
    let mut events = events.take_while(|e| e.tick >= day_before.start);
    let fire = events.find(|e| {
        e.kind == EventKind::HouseBurned
            && e.household == Some(home)
            && day_before.contains(&e.tick)
    });
    fire.map(|e| e.id)
}

/// What this household gave to others while food was scarce, if today they would have
/// enough with it. As long as the store is ample a pantry fills up again, and on the
/// smallest ration a full one is gone after `LASTS`.
fn gifts_missed(world: &World, home: HouseholdId, missing: i64) -> Vec<EventId> {
    const LASTS: Tick = PANTRY_DAYS * 1000 / (1000 - RATION_FLOOR) * DAY;
    if world.ties.is_none() || world.economy.store_band == StoreBand::Ample {
        return Vec::new();
    }
    let since = world.economy.store_event;
    let mut gifts: Vec<EventId> = Vec::new();
    let mut given = 0;
    for giver in &world.household(home).members {
        let log = world.events.history(*giver).iter().rev();
        let log = log.filter_map(|e| world.events.get(*e));
        // What they gave before they moved here was from another pantry.
        let log = log.take_while(|e| !matches!(e.kind, EventKind::Married | EventKind::TakenIn));
        for event in log.take_while(|e| e.id > since && world.tick - e.tick <= LASTS) {
            if let EventKind::FoodShared { grams } = event.kind
                && event.people.first() == Some(giver)
                && event.household != Some(home)
            {
                gifts.push(event.id);
                given += grams;
            }
        }
    }
    if given < missing {
        return Vec::new();
    }
    gifts.sort_unstable();
    gifts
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
            let causes = work_relief(world, home, opened);
            world.emit_household(EventKind::WorkReturned, &causes, home);
        }
        _ => {}
    }
}

fn has_worker(world: &World, home: HouseholdId) -> bool {
    let members = &world.household(home).members;
    members.iter().any(|p| world.person(*p).occupation.works())
}

// ---- causes of trouble -----------------------------------------------------

const FOUNDING: EventId = EventId(0);

fn kind(world: &World, id: EventId) -> Option<&EventKind> {
    world.events.get(id).map(|e| &e.kind)
}

/// Whether a crop is coming in. It has no event of its own before it is over.
fn harvesting(world: &World) -> bool {
    let fields = &world.agriculture;
    fields.stage == FieldStage::Harvesting && fields.harvested_grams > 0
}

/// Why there is no more in the store: the last harvest (before the first, the
/// founding stock) and, while a crop is coming in, what went wrong with it.
fn stocked_by(world: &World) -> Vec<EventId> {
    let fields = &world.agriculture;
    let mut causes = Vec::new();
    if harvesting(world) {
        let troubles = fields.season_causes.iter();
        causes.extend(troubles.filter(|c| {
            !matches!(
                kind(world, **c),
                Some(EventKind::WeatherTurned {
                    regime: Regime::Normal | Regime::Wet
                })
            )
        }));
    }
    causes.extend(scarcities(world));
    causes.extend(last_hauls(world));
    causes.extend(given_away(world));
    causes.extend(crate::systems::fire::store_losses(world));
    causes
}

/// Orders that opened the stores and gave away enough of them to be missed.
fn given_away(world: &World) -> impl Iterator<Item = EventId> {
    let year = world.daily_need() * YEAR / DAY;
    let missed = move |o: &&OpenStores| o.given > 0 && o.given * 100 >= GIVEN_PERCENT * year;
    let stores = world.powers.open_stores.iter();
    stores.filter(missed).map(|o| o.event)
}

/// Stocks that are scarce now. What they did not give no haul can tell.
fn scarcities(world: &World) -> impl Iterator<Item = EventId> {
    world.livings.stocks.iter().filter_map(|s| s.scarce)
}

/// The last harvest and the last seasons of the other livings, by how much food
/// they brought; before the first of them the founding.
fn last_hauls(world: &World) -> Vec<EventId> {
    let hauls = weighed_hauls(world).into_iter();
    hauls.map(|(_, event)| event).collect()
}

fn weighed_hauls(world: &World) -> Vec<(i64, EventId)> {
    let fields = &world.agriculture;
    let harvest = fields.last_harvest.map(|h| (fields.last_harvest_grams, h));
    let won = world.livings.hauls.iter().filter(|h| {
        let latest = |s: &StockState| s.last_won == Some(h.event);
        world.livings.stocks.iter().any(latest)
    });
    let mut hauls: Vec<(i64, EventId)> = harvest.into_iter().collect();
    hauls.extend(won.map(|h| (h.amount, h.event)));
    hauls.sort_by_key(|(grams, event)| (std::cmp::Reverse(*grams), *event));
    hauls.truncate(MAX_FOOD_CAUSES);
    if hauls.is_empty() {
        return vec![(world.food.volume(Food::Founding), FOUNDING)];
    }
    hauls
}

/// What the village mostly lives on: the largest of its last hauls.
pub(crate) fn main_haul(world: &World) -> EventId {
    last_hauls(world)[0]
}

/// Where the food comes from that a village has to spare: the main haul, or a
/// gift of late that was larger.
pub(crate) fn main_supply(world: &World) -> EventId {
    let haul = weighed_hauls(world)[0];
    let lately = world.events.iter().rev();
    let lately = lately.take_while(|e| world.tick - e.tick < GIFT_FEEDS);
    let gifts = lately.filter_map(|e| match e.kind.deed() {
        Some((_, Command::GiftGrain { tons })) => Some((i64::from(tons) * 1_000_000, e.id)),
        _ => None,
    });
    let (_, event) = gifts.fold(haul, |a, b| if b.0 > a.0 { b } else { a });
    event
}

/// What came in since `opened` and left the store short all the same, for a
/// trouble that opens while an older one lasts. Where the fields are the only
/// source of food there is nothing to add: a harvest ends the shortage or opens
/// it anew.
pub(super) fn meagre_since(world: &World, opened: EventId) -> Vec<EventId> {
    if world.livings.stocks.is_empty() || world.economy.store_band == StoreBand::Ample {
        return Vec::new();
    }
    let mut hauls: Vec<EventId> = scarcities(world).collect();
    hauls.extend(last_hauls(world));
    hauls.retain(|h| *h > opened);
    hauls
}

/// `stocked_by` and, if many came lately, those who share it.
fn strained_by(world: &World) -> Vec<EventId> {
    let mut causes = stocked_by(world);
    let harvest = world.agriculture.last_harvest;
    let plenty = harvest.and_then(|h| kind(world, h)).is_some_and(|k| {
        matches!(k, EventKind::HarvestDone { per_ha_permille, .. }
            if *per_ha_permille >= GOOD_YIELD_PERMILLE)
    });
    let heads = |moves: &[Recent]| moves.iter().map(|m| m.amount).sum::<i64>();
    let (come, gone) = (&world.economy.mouths_come, &world.economy.mouths_gone);
    if !matters(world, heads(come) - heads(gone)) {
        return causes;
    }
    let come = largest(come.clone());
    let at = if plenty { 0 } else { causes.len() };
    causes.splice(at..at, come);
    causes
}

/// Whether so many people more or less are felt in the store.
fn matters(world: &World, heads: i64) -> bool {
    heads > 0 && heads * 100 >= MOUTHS_PERCENT * world.residents.len() as i64
}

fn largest(mut moves: Vec<Recent>) -> Vec<EventId> {
    moves.sort_by_key(|m| (std::cmp::Reverse(m.amount), std::cmp::Reverse(m.event)));
    moves.truncate(MAX_MOUTHS_CAUSES);
    moves.into_iter().map(|m| m.event).collect()
}

/// What sets income against the cost of food: a price risen above normal,
/// workers weak or lost, more mouths at home, and the harvest, which decides
/// the price and what the treasury takes in to pay farmers with.
pub(super) fn livelihood_causes(world: &World, home: HouseholdId) -> Vec<EventId> {
    let mut causes: Vec<EventId> = world.economy.dear_event.into_iter().collect();
    let members = &world.household(home).members;
    causes.extend(
        members
            .iter()
            .map(|p| world.person(*p))
            .filter(|p| p.occupation.works())
            .flat_map(|p| {
                let ill = world.powers.illness(p.id).map(|i| i.event);
                p.weak.into_iter().chain(ill)
            }),
    );
    causes.extend(home_events(world, home, FOUNDING, |e| {
        world.tick - e.tick < HOME_MEMORY && matches!(e.kind, EventKind::Born | EventKind::Retired)
    }));
    causes.extend(stocked_by(world));
    causes
}

/// Why somebody goes hungry whose household is not counted as short: adults who
/// feed the children first can miss a good part of a nearly full meal.
pub(super) fn why_hungry(world: &World, home: HouseholdId) -> Vec<EventId> {
    if world.economy.store_band != StoreBand::Ample {
        let store = world.economy.store_event;
        let mut causes = vec![store];
        causes.extend(meagre_since(world, store));
        return causes;
    }
    match world.household(home).workless {
        Some(workless) => vec![workless],
        None => livelihood_causes(world, home),
    }
}

// ---- causes of relief ------------------------------------------------------

/// What put more grain per mouth into the store since `opened`, largest first.
fn relieved_by(world: &World, opened: EventId) -> Vec<EventId> {
    let fields = &world.agriculture;
    let mut grain: Vec<(i64, Vec<EventId>)> = Vec::new();
    if harvesting(world) {
        let favourable = |c: &EventId| {
            matches!(
                kind(world, *c),
                Some(EventKind::WeatherTurned {
                    regime: Regime::Normal | Regime::Wet
                })
            )
        };
        let weather = agriculture::season_regimes(world)
            .into_iter()
            .filter(favourable);
        let crop = fields.last_sowing.into_iter().chain(weather).collect();
        grain.push((fields.harvested_grams, crop));
    } else if let Some(harvest) = fields.last_harvest.filter(|h| *h > opened)
        && fields.last_harvest_grams > 0
    {
        grain.push((fields.last_harvest_grams, vec![harvest]));
    }
    let gifts = world.economy.gifts.iter().filter(|g| g.event > opened);
    grain.extend(gifts.map(|g| (g.amount, vec![g.event])));
    let hauls = world.livings.hauls.iter().filter(|h| h.event > opened);
    let mut hauls: Vec<_> = hauls.map(|h| (h.amount, vec![h.event])).collect();
    hauls.sort_by_key(|(grams, _)| std::cmp::Reverse(*grams));
    hauls.truncate(MAX_FOOD_CAUSES);
    grain.extend(hauls);
    grain.sort_by_key(|(grams, _)| std::cmp::Reverse(*grams));
    let mut causes: Vec<EventId> = grain.into_iter().flat_map(|(_, events)| events).collect();
    let lately = world.tick - GONE_MEMORY_DAYS * DAY;
    let mut gone = world.economy.mouths_gone.clone();
    gone.retain(|g| g.event > opened && g.tick > lately);
    if matters(world, gone.iter().map(|g| g.amount).sum()) {
        causes.extend(largest(gone));
    }
    causes
}

/// `relieved_by`, headed by the recovery of the store if that came of it.
fn store_relief(world: &World, opened: EventId) -> Vec<EventId> {
    let store = world.economy.store_event;
    let mut causes = relieved_by(world, opened);
    let recovered = world
        .events
        .get(store)
        .filter(|e| e.id > opened && matches!(e.kind, EventKind::GranaryRecovered { .. }))
        // Before the latest harvest it says less than that does.
        .filter(|_| world.agriculture.last_harvest < Some(store));
    if let Some(recovered) = recovered {
        causes.retain(|c| !recovered.causes.contains(c));
        causes.insert(0, store);
    }
    causes
}

/// The last logged price move, if it was a fall since `opened`.
fn price_fall(world: &World, opened: EventId) -> Option<EventId> {
    let event = world.economy.price_event;
    let fell = matches!(kind(world, event), Some(EventKind::PriceFell { .. }));
    (fell && event > opened).then_some(event)
}

/// Gifts of silver since `opened` that bought this household a day's food or more.
fn silver_since(world: &World, home: HouseholdId, opened: EventId) -> Vec<EventId> {
    let day = world.household_need(home) * world.economy.price / 1000;
    let founded = world.household(home).founded;
    let gifts = world.powers.silver.iter();
    gifts
        .filter(|g| g.event > opened.max(founded) && g.amount >= day)
        .map(|g| g.event)
        .collect()
}

fn blamed_poverty(world: &World, short: EventId) -> bool {
    let causes = world.events.get(short).map(|e| e.causes.as_slice());
    causes.unwrap_or_default().iter().any(|c| {
        matches!(
            kind(world, *c),
            Some(EventKind::PriceRose { .. } | EventKind::WorkScarce)
        )
    })
}

/// What made work pay again, then `opened`.
fn work_relief(world: &World, home: HouseholdId, opened: EventId) -> Vec<EventId> {
    let mut causes: Vec<EventId> = price_fall(world, opened).into_iter().collect();
    causes.extend(home_events(world, home, opened, |e| {
        matches!(e.kind, EventKind::Regained)
            || matches!(e.kind, EventKind::CameOfAge { occupation } if occupation.works())
    }));
    causes.extend(gone_from(world, home, opened));
    causes.push(opened);
    causes
}

/// What happened to one person after `opened`, latest first.
pub(super) fn since(
    world: &World,
    person: PersonId,
    opened: EventId,
) -> impl Iterator<Item = &Event> {
    let history = world.events.history(person).iter().rev();
    history
        .take_while(move |id| **id > opened)
        .filter_map(|id| world.events.get(*id))
}

/// The latest events of this sort since `opened` among those living here.
fn home_events(
    world: &World,
    home: HouseholdId,
    opened: EventId,
    wanted: impl Fn(&Event) -> bool,
) -> Vec<EventId> {
    let mut found: Vec<EventId> = world
        .household(home)
        .members
        .iter()
        .flat_map(|p| since(world, *p, opened))
        .filter(|e| e.household == Some(home) && wanted(e))
        .map(|e| e.id)
        .collect();
    found.sort_unstable();
    found.dedup();
    found.reverse();
    found.truncate(MAX_HOME_CAUSES);
    found
}

/// How those who were here at `opened` and no longer are came to go.
fn gone_from(world: &World, home: HouseholdId, opened: EventId) -> Vec<EventId> {
    let before = world.events.get(opened).map(|e| e.people.as_slice());
    let mut gone: Vec<EventId> = before
        .unwrap_or_default()
        .iter()
        .filter(|p| !world.household(home).members.contains(p))
        .filter_map(|p| {
            let mut later = since(world, *p, opened);
            later.find(|e| {
                matches!(
                    e.kind,
                    EventKind::Died { .. }
                        | EventKind::Left { .. }
                        | EventKind::Married
                        | EventKind::TakenIn
                )
            })
        })
        .map(|e| e.id)
        .collect();
    gone.sort_unstable();
    gone.dedup();
    gone.reverse();
    gone.truncate(MAX_HOME_CAUSES);
    gone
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
    const HARVEST_DAY: i64 = 255;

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
        // Too poor to buy, and a thin store gives the poor less.
        assert_eq!(causes, &[workless, w.economy.store_event]);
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

    /// Two homes with a full pantry and an empty store: who lost theirs to a fire
    /// goes short because of it, and nobody else does.
    #[test]
    fn a_burnt_pantry_is_named_when_they_go_short() {
        let mut world = Sim::new(3).world().clone();
        let homes: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
        for &home in &homes {
            let full = PANTRY_DAYS * world.household_need(home);
            let held = world.food.balance(Food::Pantry(home));
            let missing = (full - held).max(0);
            world
                .food
                .transfer(Food::Granary, Food::Pantry(home), missing);
        }
        world.food.transfer(Food::Granary, Food::Spoiled, i64::MAX);
        world.tick += DAY;
        Economy::run(&mut world);

        let mark = |home: HouseholdId, w: &World| {
            commands::Mark::Home(w.household(home).plot.expect("lives somewhere"))
        };
        for &home in &homes {
            let at = mark(home, &world);
            crate::systems::fire::strike(&mut world, at, FOUNDING);
            if !world.works.burnt.is_empty() {
                break;
            }
        }
        let fire = world.works.burnt[0].event;
        let burnt_out = world.events.get(fire).and_then(|e| e.household);
        for _ in 0..SHORT_AFTER_DAYS {
            world.tick += DAY;
            Economy::run(&mut world);
        }
        let mut short: Vec<_> = world
            .events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::HouseholdShort { .. }))
            .collect();
        short.retain(|e| e.household == burnt_out || e.causes.contains(&fire));
        assert_eq!(short.len(), 1, "only they are short because of it");
        assert_eq!(short[0].household, burnt_out);
        assert!(short[0].causes.contains(&fire));

        // A fire longer ago than that explains nothing.
        let home = burnt_out.expect("somebody's house");
        world.tick += DAY;
        assert_eq!(burnt_pantry(&world, home), None);
    }
    /// The store is empty and every pantry full. One home gives half a week of it away
    /// and goes short sooner; another gives a mouthful, which changes nothing.
    #[test]
    fn who_goes_short_because_they_gave_says_so() {
        let mut world = Sim::new(3).world().clone();
        world.bind(crate::Bonds::On);
        let homes: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
        for &home in &homes {
            let full = PANTRY_DAYS * world.household_need(home);
            let missing = (full - world.food.balance(Food::Pantry(home))).max(0);
            let pantry = Food::Pantry(home);
            world.food.transfer(Food::Granary, pantry, missing);
        }
        world.food.transfer(Food::Granary, Food::Spoiled, i64::MAX);
        world.tick += DAY;
        Economy::run(&mut world);
        let [much, little, to] = [homes[0], homes[1], homes[2]];
        let gave = [(much, 7 * world.household_need(much) / 2), (little, 1)];
        let gave = gave.map(|(home, grams)| {
            let people = [home, to].map(|h| world.household(h).members[0]);
            let (from, pantry) = (Food::Pantry(home), Food::Pantry(to));
            world.food.transfer(from, pantry, grams);
            let kind = EventKind::FoodShared { grams };
            let tick = world.tick;
            world
                .events
                .push(tick, kind, &[FOUNDING], &people, Some(to), false)
        });
        for _ in 0..12 {
            world.tick += DAY;
            Economy::run(&mut world);
            eat(&mut world);
        }
        let short = |home: HouseholdId| {
            let event = world.household(home).short.expect("short");
            world.events.get(event).expect("logged")
        };
        assert!(short(much).tick < short(little).tick);
        assert!(short(much).causes.contains(&gave[0]));
        for home in [little, to] {
            let causes = &short(home).causes;
            assert!(!gave.iter().any(|g| causes.contains(g)), "{causes:?}");
        }
    }
}
