//! Livings: food that is not sown. Game, fish, herds, nuts and dates, as far as
//! the homeland has them (`Profile::livings`; the valley has none).
//!
//! Owns `world.livings`. Runs daily after agriculture. Hunters, fishers and
//! herders bring their minutes; farmers those the fields did not want.
//! - What breeds (game, fish, herds) is a finite stock that lives off feed. Feed
//!   grows by warmth and water up to what can stand, and is eaten by the stock,
//!   more in frost. Well fed, the stock grows by its births less its deaths; the
//!   share it finds no feed for starves. So a long winter, a cold or a dry summer
//!   thins it months later. People leave it alone below a share of the full
//!   stock, and below an ever smaller one the less the store will last: that is
//!   how hunger overuses it. How much they leave, and
//!   whether they take mothers and young, is also a custom. What hides is harder
//!   to find the fewer there are.
//! - What ripens (nuts, dates) grows from nothing each year by warmth and water,
//!   is picked in its months, and is lost when they end.
//! - Works (`works::Gains`) let the land carry more of what lives off it, though not
//!   of the river, make an hour's work go further, and keep tame herds from
//!   starving in the winter.
//! - All of it goes `<source> -> Granary` through an account of its own.
//! - `FoodWon` closes a season: for what breeds every three months, for what
//!   ripens when its months end. Causes: what went wrong with it (a cold regime,
//!   parched soil, a low river, a late or early winter, the scarcity it is in),
//!   else the regimes it grew under. So every meal leads back to the weather.
//! - `StockTurned` when a stock falls to scarcity or recovers. Scarcity cites, by
//!   which did more, the troubles that starved it or what made people take so
//!   much: a store run low, else their last season. Recovery cites the weather
//!   since and the scarcity it ends.

use crate::clock::{DAY, Date, MONTH, Tick, YEAR};
use crate::commands::Recent;
use crate::customs::{CustomKind, Form};
use crate::events::{EventKind, FoodSource, StockBand};
use crate::homeland::{Breeds, Living, Way};
use crate::ids::EventId;
use crate::ledger::Food;
use crate::locale::Locale;
use crate::people::Occupation;
use crate::systems::agriculture::{
    count_day, growing_trouble, main_regimes, warmth_factor, water_factor, with_works,
};
use crate::systems::works::makers;
use crate::systems::{System, weather};
use crate::works::WorkKind;
use crate::world::{Land, LivingsState, StoreBand, World, note_cause};

/// Trades whose minutes are kept apart, in the order of `LivingsState::minutes`.
const FOOD_TRADES: [Occupation; 4] = [
    Occupation::Farmer,
    Occupation::Hunter,
    Occupation::Fisher,
    Occupation::Herder,
];
/// Months between two `FoodWon` of what breeds.
const SEASON_MONTHS: Tick = 3;
/// How long a season's food counts among what filled the store.
const HAUL_MEMORY: Tick = YEAR;
/// Days off the usual date from which a winter is named as a trouble.
const HARSH_WINTER_DAYS: i32 = 6;
/// How long the coming or going of a winter still says something about feed.
const WINTER_MEMORY: Tick = 8 * MONTH;
/// Share of the stock that found no feed today from which it is a trouble.
const UNFED_SHARE: f64 = 0.05;

const ALL_YEAR: (u8, u8) = (1, 12);

const FOUNDING: EventId = EventId(0);

pub struct Livings;

impl System for Livings {
    const NAME: &'static str = "livings";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let livings = world.homeland.profile().livings;
        let toil = world.works.gains().toil;
        let mut minutes = std::mem::take(&mut world.livings.minutes);
        for (slot, trade) in FOOD_TRADES.iter().enumerate() {
            // What the fields left over was reckoned with better tools already.
            if *trade != Occupation::Farmer {
                minutes[slot] = minutes[slot] * toil / 1000;
            }
        }
        let now = world.tick;
        world.livings.hauls.retain(|h| now - h.tick < HAUL_MEMORY);
        // The day that ended decides what may be taken in it.
        let month = Date::at(now - DAY).month;
        for (n, living) in livings.iter().enumerate() {
            let full = carried(world, living);
            let hands = &mut minutes[trade_slot(living.trade).unwrap_or(0)];
            match &living.way {
                Way::Breeds(breeds) => {
                    live(world, n, living, breeds, full);
                    take(world, n, living, breeds, full, month, hands);
                    judge(world, n, living, breeds, full);
                }
                Way::Ripens { from, until } => {
                    if (*from..=*until).contains(&month) {
                        ripen(world, n, living, until - from + 1);
                    }
                    pick(world, n, living, full, month, hands);
                }
            }
        }
        if now % MONTH == 0 {
            close_month(world, month);
        }
    }
}

fn trade_slot(trade: Occupation) -> Option<usize> {
    FOOD_TRADES.iter().position(|t| *t == trade)
}

/// Work done by this trade since the system last ran.
pub(super) fn note_work(livings: &mut LivingsState, trade: Occupation, minutes: i64) {
    if let Some(slot) = trade_slot(trade) {
        livings.minutes[slot] += minutes;
    }
}

/// Grams a full stock or a perfect season stands for on this land.
pub(crate) fn full_stock(living: &Living, land: &Land, locale: Option<&Locale>) -> f64 {
    let habitat = if living.of_forest {
        f64::from(land.forest_permille) / 1000.0
    } else {
        1.0
    };
    living.full_g * habitat * locale.map_or(1.0, |l| l.holds(living))
}

/// The same with what the village cleared or fenced since the founding.
fn carried(world: &World, living: &Living) -> f64 {
    full_stock(living, &world.land, world.locale.as_ref()) * cleared(world, living)
}

fn cleared(world: &World, living: &Living) -> f64 {
    if living.of_the_land {
        world.works.gains().land as f64 / 1000.0
    } else {
        1.0
    }
}

/// How many people of its trade a living can use.
pub(super) fn room_for_hands(world: &World, living: &Living) -> f64 {
    living.hands * cleared(world, living)
}

fn note_weather(world: &mut World, n: usize) {
    let regime = world.weather.regime_event;
    count_day(&mut world.livings.stocks[n].weather, regime);
}

/// Whether people take what they would rather spare.
fn in_need(world: &World) -> bool {
    world.economy.store_band != StoreBand::Ample
}

// ---- what breeds -----------------------------------------------------------

/// A day of feeding, breeding and dying.
fn live(world: &mut World, n: usize, living: &Living, breeds: &Breeds, full: f64) {
    note_weather(world, n);
    let warm = warmth_factor(world, living.warmth);
    let mut grown = breeds.feed_growth * warm * water_factor(world, living.drinks);
    if !breeds.hides {
        // Hay is mown for what lives with people, not for game or fish.
        grown *= world.works.gains().hay as f64 / 1000.0;
    }
    let frost = (-world.weather.temperature_c).max(0.0);
    let stock = &world.livings.stocks[n];
    let appetite = stock.grams / full * (1.0 + breeds.frost_appetite * frost);
    let eaten = appetite.min(stock.feed + grown);
    let unfed = if appetite > 0.0 {
        1.0 - eaten / appetite
    } else {
        0.0
    };
    let mut troubles = Vec::new();
    if (living.warmth.0..).contains(&seasonal_warmth(world)) {
        troubles = growing_trouble(world, living.drinks, warm);
    }
    if unfed > UNFED_SHARE {
        troubles.extend(harsh_winter(world));
    }

    let days = (YEAR / DAY) as f64;
    let herd_loss = world.works.gains().herd_loss;
    let stock = &mut world.livings.stocks[n];
    stock.feed = (stock.feed + grown - eaten).min(breeds.feed_max);
    // Only what lives with people can be brought under a roof.
    let lost = if breeds.hides {
        1.0
    } else {
        herd_loss as f64 / 1000.0
    };
    let starved = stock.grams * unfed * breeds.starve * lost;
    let deaths = breeds.deaths * lost;
    stock.grams += stock.grams * (breeds.births * (1.0 - unfed) - deaths) / days - starved;
    stock.thinned.1 += starved;
    for trouble in troubles {
        note_cause(&mut stock.troubles, trouble);
    }
}

/// What the temperature would be in this season without a regime, roughly: the
/// feed cannot suffer from cold in a month in which it never grows.
fn seasonal_warmth(world: &World) -> f64 {
    let climate = &world.climate();
    let day = (world.tick.rem_euclid(YEAR) / DAY - 15) as f64;
    let wave = (std::f64::consts::TAU * day / (YEAR / DAY) as f64).cos();
    climate.mean_c - climate.year_swing_c * wave
}

/// The last winter, if it came early or stayed long.
fn harsh_winter(world: &World) -> Option<EventId> {
    let event = world.events.get(world.weather.winter_event?)?;
    let harsh = match event.kind {
        EventKind::WinterCame { days_late } => days_late <= -HARSH_WINTER_DAYS,
        EventKind::WinterEnded { days_late } => days_late >= HARSH_WINTER_DAYS,
        _ => false,
    };
    (harsh && world.tick - event.tick < WINTER_MEMORY).then_some(event.id)
}

/// Hunting, fishing, slaughter.
fn take(
    world: &mut World,
    n: usize,
    living: &Living,
    breeds: &Breeds,
    full: f64,
    month: u8,
    minutes: &mut i64,
) {
    let need = in_need(world);
    let open = (living.months.0..=living.months.1).contains(&month);
    let stock = &world.livings.stocks[n];
    let free = stock.grams - spared(world, breeds) * full;
    if *minutes == 0 || free <= 0.0 || !(open || need) {
        return;
    }
    let mut rate = living.g_per_min * world.customs.easy_take();
    if breeds.hides {
        rate *= (stock.grams / full).min(1.0);
    }
    if weather::frozen(world) {
        rate *= breeds.in_frost;
    }
    let grams = (*minutes as f64 * rate).min(free) as i64;
    *minutes = 0;
    bring_in(world, n, living, grams);
    world.livings.stocks[n].thinned.0 += grams as f64;
    // What comes in all year is counted on; the haul of one season is not.
    if living.months == ALL_YEAR {
        world.livings.this_month += grams;
    }
}

/// `Breeds::spare` as custom has it. Who has nothing left to eat asks no custom.
fn left_alone(world: &World, breeds: &Breeds) -> [f64; 3] {
    let [ample, thin, last] = breeds.spare;
    [
        world.customs.spared(ample),
        world.customs.spared(thin),
        last,
    ]
}

/// Share of a full stock that people leave alone today.
fn spared(world: &World, breeds: &Breeds) -> f64 {
    let [ample, thin, last] = left_alone(world, breeds);
    if !in_need(world) {
        return ample;
    }
    last + (thin - last) * world.livings.covered as f64 / 1000.0
}

fn bring_in(world: &mut World, n: usize, living: &Living, grams: i64) {
    let account = living.source.account();
    let moved = world.food.transfer(account, Food::Granary, grams);
    let stock = &mut world.livings.stocks[n];
    stock.grams = (stock.grams - moved as f64).max(0.0);
    stock.taken += moved;
}

/// Note scarcity and recovery, and close the season.
fn judge(world: &mut World, n: usize, living: &Living, breeds: &Breeds, full: f64) {
    let grams = world.livings.stocks[n].grams;
    let permille = (grams / full * 1000.0).round() as i32;
    // Room that a clearing makes for more does not make what there is scarce.
    let share = grams / full_stock(living, &world.land, world.locale.as_ref());
    let source = living.source;
    match world.livings.stocks[n].scarce {
        None if share < breeds.scarce.0 => {
            let band = StockBand::Scarce;
            let causes = scarcity_causes(world, n);
            let kind = EventKind::StockTurned {
                source,
                band,
                permille,
            };
            world.livings.stocks[n].scarce = Some(world.emit(kind, &causes));
            world.livings.stocks[n].thinned = (0.0, 0.0);
        }
        Some(opened) if share > breeds.scarce.1 => {
            let band = StockBand::Plenty;
            let kind = EventKind::StockTurned {
                source,
                band,
                permille,
            };
            let mut causes = favourable(world, n);
            causes.push(opened);
            world.emit(kind, &causes);
            world.livings.stocks[n].scarce = None;
            world.livings.stocks[n].thinned = (0.0, 0.0);
        }
        _ => {}
    }
    if world.tick % (SEASON_MONTHS * MONTH) == 0 {
        close_season(world, n, source, permille);
    }
}

/// What thinned the stock out: hunger of its own, or that of the people.
fn scarcity_causes(world: &World, n: usize) -> Vec<EventId> {
    let stock = &world.livings.stocks[n];
    let mut causes = Vec::new();
    let hunted = if in_need(world) {
        world.economy.store_event
    } else {
        stock.last_won.unwrap_or(FOUNDING)
    };
    let (taken, starved) = stock.thinned;
    if starved > taken {
        causes.extend(stock.troubles.iter().rev());
    }
    if taken > 0.0 {
        causes.push(hunted);
        if world.customs.form(CustomKind::Sparing) == Form::TakesFreely {
            causes.extend(world.customs.departure(CustomKind::Sparing));
        }
    }
    if starved > 0.0 && starved <= taken {
        causes.extend(stock.troubles.iter().rev());
    }
    if causes.is_empty() {
        causes.push(world.weather.regime_event);
    }
    causes
}

/// The regimes since the last season that were good for growth, if any was.
fn favourable(world: &World, n: usize) -> Vec<EventId> {
    let mut regimes = main_regimes(world, &world.livings.stocks[n].weather);
    regimes.retain(|r| {
        !matches!(
            world.events.get(*r).map(|e| &e.kind),
            Some(EventKind::WeatherTurned { regime }) if regime.hinders_growth()
        )
    });
    regimes
}

/// Log what the season brought. Without any work or yield there is nothing to say.
fn close_season(world: &mut World, n: usize, source: FoodSource, permille: i32) {
    let stock = &world.livings.stocks[n];
    let grams = stock.taken;
    let mut causes: Vec<EventId> = stock.scarce.into_iter().collect();
    causes.extend(stock.troubles.iter().rev());
    if causes.is_empty() {
        causes = main_regimes(world, &stock.weather);
    }
    if let Way::Breeds(breeds) = &world.homeland.profile().livings[n].way
        && !breeds.hides
    {
        causes.extend(makers(world, &[WorkKind::Barn]));
    }
    let won = (grams > 0).then(|| {
        let kind = EventKind::FoodWon {
            source,
            grams,
            permille,
        };
        world.emit(kind, &causes)
    });
    let tick = world.tick;
    if let Some(event) = won {
        world.livings.hauls.push(Recent {
            tick,
            amount: grams,
            event,
        });
        world.livings.stocks[n].last_won = Some(event);
    }
    let stock = &mut world.livings.stocks[n];
    stock.taken = 0;
    stock.troubles.clear();
    stock.weather.clear();
}

// ---- what ripens -----------------------------------------------------------

fn ripen(world: &mut World, n: usize, living: &Living, months: u8) {
    note_weather(world, n);
    let warm = warmth_factor(world, living.warmth);
    let season = with_works(world, warm * water_factor(world, living.drinks));
    let gain = season / (f64::from(months) * 30.0);
    let troubles = growing_trouble(world, living.drinks, warm);
    let stock = &mut world.livings.stocks[n];
    stock.growth = (stock.growth + gain).min(1.0);
    for trouble in troubles {
        note_cause(&mut stock.troubles, trouble);
    }
}

fn pick(world: &mut World, n: usize, living: &Living, full: f64, month: u8, minutes: &mut i64) {
    let stock = &mut world.livings.stocks[n];
    if !(living.months.0..=living.months.1).contains(&month) {
        return;
    }
    // Everything is ripe on the first day.
    stock.grams += std::mem::take(&mut stock.growth) * full;
    let grams = (*minutes as f64 * living.g_per_min).min(stock.grams) as i64;
    *minutes -= ((grams as f64 / living.g_per_min).ceil() as i64).min(*minutes);
    bring_in(world, n, living, grams);
    let over = Date::at(world.tick);
    if over.month != month && month == living.months.1 {
        let permille = (world.livings.stocks[n].taken as f64 / full * 1000.0).round() as i32;
        close_season(world, n, living.source, permille);
        // The rest falls and rots.
        world.livings.stocks[n].grams = 0.0;
    }
}

// ---- what the village counts on --------------------------------------------

fn close_month(world: &mut World, month: u8) {
    let grams = std::mem::take(&mut world.livings.this_month);
    let year_before = std::mem::replace(&mut world.livings.by_month[usize::from(month) - 1], grams);
    world.livings.pace = (grams * 1000)
        .checked_div(year_before)
        .map_or(1000, |pace| pace.min(1000));
}

/// What the stocks taken all year round should bring within `days`, going by
/// what the same months brought when they last came round and by the pace of the
/// last one, but no more than the stocks can still give.
pub(super) fn expected(world: &World, days: i64) -> i64 {
    let today = i64::from(Date::at(world.tick).day_of_year());
    let mut grams = 0;
    let (mut day, end) = (today, today + days);
    while day < end {
        let next = ((day / 30 + 1) * 30).min(end);
        let month = (day / 30).rem_euclid(12) as usize;
        grams += world.livings.by_month[month] * (next - day) / 30;
        day = next;
    }
    (grams * world.livings.pace / 1000).min(to_spare(world, days))
}

/// What herds that are slaughtered in their season should give in `days` from
/// now, if there are any.
pub(super) fn herd_haul(world: &World, days: i64) -> Option<i64> {
    let years = (days * DAY) as f64 / YEAR as f64;
    let livings = world.homeland.profile().livings.iter();
    let grams = livings
        .zip(&world.livings.stocks)
        .filter_map(|(living, stock)| match &living.way {
            Way::Breeds(breeds) if living.months != ALL_YEAR => {
                let spared = left_alone(world, breeds)[0] * carried(world, living);
                let grown = stock.grams * (breeds.births - breeds.deaths) * years;
                Some((stock.grams + grown - spared).max(0.0) as i64)
            }
            _ => None,
        });
    grams.reduce(|a, b| a + b)
}

/// What the stocks taken all year round can give within `days` before people
/// would rather leave them alone, growth in good times included.
fn to_spare(world: &World, days: i64) -> i64 {
    let years = (days * DAY) as f64 / YEAR as f64;
    let livings = world.homeland.profile().livings.iter();
    let mut grams = 0.0;
    for (living, stock) in livings.zip(&world.livings.stocks) {
        if let Way::Breeds(breeds) = &living.way
            && living.months == ALL_YEAR
        {
            let spared = left_alone(world, breeds)[1] * carried(world, living);
            let grown = stock.grams * (breeds.births - breeds.deaths) * years;
            grams += (stock.grams + grown - spared).max(0.0);
        }
    }
    grams as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Homeland, Sim};

    fn slot(world: &World, source: FoodSource) -> usize {
        let livings = world.homeland.profile().livings.iter();
        livings.clone().position(|l| l.source == source).unwrap()
    }

    #[test]
    fn a_stock_nobody_takes_from_grows_back_and_stays_finite() {
        let mut world = Sim::found(Homeland::Woods, 3).world().clone();
        let game = slot(&world, FoodSource::Game);
        let living = &world.homeland.profile().livings[game];
        let Way::Breeds(breeds) = &living.way else {
            panic!("game breeds");
        };
        let full = full_stock(living, &world.land, world.locale.as_ref());
        world.livings.stocks[game].grams = 0.2 * full;
        world.weather.temperature_c = living.warmth.1;
        let mut before = 0.0;
        for _ in 0..40 * YEAR / DAY {
            before = world.livings.stocks[game].grams;
            live(&mut world, game, living, breeds, full);
        }
        let grams = world.livings.stocks[game].grams;
        assert!(grams > 0.9 * full, "{grams} of {full}");
        // A summer without end feeds more than a year does, but not without end.
        assert!(grams < 2.0 * breeds.feed_growth * full, "{grams} of {full}");
        assert!(grams - before < full / 1000.0);
    }

    #[test]
    fn hunger_makes_people_take_what_they_would_spare() {
        let mut world = Sim::found(Homeland::Snow, 3).world().clone();
        let herd = slot(&world, FoodSource::Herd);
        let living = &world.homeland.profile().livings[herd];
        let Way::Breeds(breeds) = &living.way else {
            panic!("herds breed");
        };
        let [ample, thin, last] = breeds.spare;
        world.economy.store_band = StoreBand::Ample;
        world.livings.covered = 0;
        assert_eq!(spared(&world, breeds), ample);
        world.economy.store_band = StoreBand::Low;
        assert_eq!(spared(&world, breeds), last);
        world.livings.covered = 1000;
        assert!((spared(&world, breeds) - thin).abs() < 1e-9);

        // Below that, no amount of work brings anything in.
        let full = full_stock(living, &world.land, world.locale.as_ref());
        world.livings.stocks[herd].grams = 0.99 * thin * full;
        let mut minutes = 100_000;
        take(&mut world, herd, living, breeds, full, 10, &mut minutes);
        assert_eq!(world.livings.stocks[herd].taken, 0);
        assert_eq!(minutes, 100_000);
    }

    #[test]
    fn cold_years_thin_the_herds_and_the_ledger_knows_what_was_eaten() {
        let left = |cold: bool| {
            let mut sim = Sim::found(Homeland::Snow, 3);
            if cold {
                sim.apply(Command::Cold { years: 3 });
            }
            sim.advance_years(3);
            let world = sim.world();
            let herd = slot(world, FoodSource::Herd);
            let events = world.events.iter().filter_map(|e| match e.kind {
                EventKind::FoodWon {
                    source: FoodSource::Herd,
                    grams,
                    ..
                } => Some(grams),
                _ => None,
            });
            let told: i64 = events.sum();
            assert_eq!(told, world.food.volume(Food::Slaughtered));
            world.livings.stocks[herd].grams
        };
        assert!(left(true) < 0.8 * left(false));
    }
}
