//! Agriculture: crop yield from soil moisture, season and labour.
//!
//! Owns `world.agriculture`. Runs daily; consumes `labour_minutes` (effective
//! minutes farmers worked since the last run) and zeroes it. A run first books
//! the day that just ended under the stage it was worked in, then moves the
//! stage on by the calendar.
//! - Fallow until month 3. Sowing in months 3-4: labour turns into `sown_ha`
//!   (9000 min/ha, so a farmer sows about 3.6 ha in a spring) up to
//!   `land.arable_ha`; each hectare takes 90 kg of seed `Granary -> Sown`, and
//!   without seed nothing is sown. The village sows the land it needs to feed
//!   itself, and more only with grain it can spare beyond the next harvest. At
//!   the start of month 5 `FieldsSown` is emitted, caused by `last_harvest` (or
//!   the founding), and by `labour_lost` if labour, or the store if seed, was what
//!   limited it. `season_causes` is reset when sowing starts; a seed shortage is
//!   noted there on the day it bites, so it also explains the harvest.
//! - `seed_reserve`: from harvest to sowing, the seed for the land the village
//!   needs and has the farmers to sow. The economy does not count it as food when
//!   it plans, but starving people do eat it.
//! - A fever among the farmers is noted in `labour_lost` too, by its command.
//! - Growing, months 5 to mid 8: `growth` gains a daily share that reaches 1.0
//!   in a perfect season, times a moisture factor from `soil_permille` (1.0 from
//!   450 to 850, 0.1 at 100, 0.7 when waterlogged) and a weeding factor (0.8..1.0
//!   by labour got against labour wanted). Whenever the soil band is not Good,
//!   the event that made it so is noted in `season_causes`; so is the latest
//!   `labour_lost` on a badly undermanned working day. On entering a river flood
//!   5 % of growth is lost and `river_event` noted. The days under each weather
//!   regime are counted in `season_weather`.
//! - Harvesting, mid 8 to end of 10: `standing_grams` starts as `sown_ha` x
//!   640 kg x growth. Labour brings it in at 100 g per minute, about a month's
//!   work for a full village,
//!   `Harvest -> Granary`. When nothing stands, or at the start of month 11 with
//!   the rest lost, `HarvestDone` is emitted. Causes: `season_causes` (if nothing
//!   went wrong, the one or two weather regimes the crop grew under longest, dry
//!   ones only if there was no other),
//!   `last_sowing`, and `labour_lost` if over 5 % was lost. Then `last_harvest*`
//!   is stored, `labour_lost` cleared, and the stage is Fallow.
//! - `labour_wanted`: minutes per day the stage could use right now; 4000 for
//!   upkeep in Fallow.
//! - The months of sowing, the yield, the seed's net return and what the crop
//!   drinks from are the homeland's; the figures above are the valley's. A crop
//!   watered from the river grows by the river's level instead of the soil's
//!   moisture and names a low river as its trouble. Where summers can be too cold
//!   growth also takes a factor from the temperature, and a cold regime that cost
//!   much of it is named.
//! - Works (`works::Gains`) add land, make an hour's work go further, save part of
//!   what drought or a chill would cost and raise what a grown field gives. The
//!   water that a channel leads is not taken from the river: `approximate`.
//!   A sowing beyond the founders' land cites the clearings that made room for it.
//! - Labour beyond what the fields wanted is left to the livings of farmers.

use crate::clock::{DAY, Date, MONTH, Tick, YEAR};
use crate::events::EventKind;
use crate::homeland::{Drinks, Warmth};
use crate::ids::EventId;
use crate::ledger::Food;
use crate::people::Occupation;
use crate::systems::System;
use crate::systems::economy::{SPARE_DAYS, expected_grams, horizon_days};
use crate::systems::livings;
use crate::systems::works::makers;
use crate::works::WorkKind;
use crate::world::{FieldStage, Regime, RiverBand, StoreBand, World, note_cause};

/// Minutes of labour to plough and sow one hectare.
const SOW_MIN_PER_HA: f64 = 9_000.0;
/// Seed grain, grams per hectare.
const SEED_G_PER_HA: f64 = 90_000.0;
/// Day of the year (0-based) on which growth ends: mid month 8.
const GROWN_BY_DAY: f64 = 225.0;
/// Field work one hectare can absorb, minutes per day. This is what weeding
/// wants, and it caps what sowing and harvest ask for.
const FIELD_MIN_PER_HA_DAY: f64 = 200.0;
/// Growth factor of a crop nobody weeds, 0..=1.
const UNWEEDED_FACTOR: f64 = 0.8;
/// Share of wanted weeding below which a lost farmer is named as a cause.
const UNDERMANNED_SHARE: f64 = 0.75;
/// Moisture factor by soil permille, linear between the points.
const MOISTURE_CURVE: [(f64, f64); 5] = [
    (0.0, 0.0),
    (100.0, 0.1),
    (450.0, 1.0),
    (850.0, 1.0),
    (930.0, 0.7),
];
/// The same for what drinks from the river, by its level in millimetres.
const RIVER_CURVE: [(f64, f64); 3] = [(0.0, 0.0), (300.0, 0.1), (750.0, 1.0)];
/// Warmth factor below which a cold regime is named for a poor season.
const CHILLED_BELOW: f64 = 0.7;
/// Share of growth a river flood destroys.
const FLOOD_LOSS: f64 = 0.05;
/// Grain reaped, carried and threshed per minute of labour, grams.
const HARVEST_G_PER_MIN: i64 = 100;
/// Harvest losses above this share name the lost farmers, permille.
const LOSS_WORTH_EXPLAINING_PERMILLE: i64 = 50;
/// Upkeep wanted while fallow, minutes per day.
const FALLOW_MIN_PER_DAY: i64 = 4_000;
/// Most weather regimes named for a crop, and the least share of the growing
/// days each must have, percent.
const MAX_SEASON_REGIMES: usize = 2;
const SEASON_REGIME_PERCENT: i32 = 25;
/// First day of harvest in month 8.
const HARVEST_START_DAY: u8 = 16;

/// What one farmer gets done on an ordinary spring day, minutes.
const SOWING_MIN_PER_FARMER_DAY: f64 = 540.0;

const FOUNDING: EventId = EventId(0);

pub struct Agriculture;

impl System for Agriculture {
    const NAME: &'static str = "agriculture";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let worked = std::mem::take(&mut world.agriculture.labour_minutes);
        // With better tools the same hours get more done.
        let labour = worked * world.works.gains().toil / 1000;
        let spare = (labour - world.agriculture.labour_wanted).max(0);
        livings::note_work(&mut world.livings, Occupation::Farmer, spare);
        match world.agriculture.stage {
            FieldStage::Fallow => {}
            FieldStage::Sowing => sow(world, labour),
            FieldStage::Growing => grow(world, labour),
            FieldStage::Harvesting => reap(world, labour),
        }
        advance_stage(world);
        world.agriculture.labour_wanted = labour_wanted(world);
    }
}

fn advance_stage(world: &mut World) {
    let date = Date::at(world.tick);
    let (first, last) = world.homeland.profile().crop.sow_months;
    let sowing = (first..=last).contains(&date.month);
    match world.agriculture.stage {
        FieldStage::Fallow if sowing => start_sowing(world),
        FieldStage::Sowing if !sowing => finish_sowing(world),
        FieldStage::Growing if harvest_season(date) => start_harvest(world),
        _ => {}
    }
    // Checked after the transition so that an empty field is closed at once.
    if world.agriculture.stage == FieldStage::Harvesting
        && (world.agriculture.standing_grams == 0 || !harvest_season(date))
    {
        finish_harvest(world);
    }
}

/// Days of sowing and of growing.
fn season_days(world: &World) -> (f64, f64) {
    let (first, last) = world.homeland.profile().crop.sow_months;
    let sowing = f64::from(last - first + 1) * 30.0;
    (sowing, GROWN_BY_DAY - f64::from(last) * 30.0)
}

fn perfect_yield(world: &World) -> f64 {
    world.homeland.profile().crop.perfect_g_per_ha * world.fertility()
}

/// Grain in the store that is spoken for: seed for the land still to be sown
/// before the next harvest, as far as the farmers there are can sow it. Grams.
pub(super) fn seed_reserve(world: &World) -> i64 {
    let fields = &world.agriculture;
    let arable = world.arable_ha();
    let (sowing_days, _) = season_days(world);
    let (left, days) = match fields.stage {
        FieldStage::Fallow => (arable, sowing_days),
        FieldStage::Sowing => {
            let first = Tick::from(world.homeland.profile().crop.sow_months.0);
            let gone = (world.tick.rem_euclid(YEAR) - (first - 1) * MONTH) / DAY;
            (arable - fields.sown_ha, sowing_days - gone as f64)
        }
        FieldStage::Growing | FieldStage::Harvesting => return 0,
    };
    let hands = world.workers(Occupation::Farmer) as f64;
    let sowable = hands * SOWING_MIN_PER_FARMER_DAY * days.max(0.0) / SOW_MIN_PER_HA;
    let enough = needed_ha(world) - (arable - left);
    (left.min(sowable).min(enough).max(0.0) * SEED_G_PER_HA).round() as i64
}

/// Land that feeds those who live here for a year, a middling harvest given.
fn needed_ha(world: &World) -> f64 {
    let year = (world.daily_need() * YEAR / DAY) as f64;
    year / (world.homeland.profile().crop.net_middling_g_per_ha * world.fertility())
}

/// Land the village still means to sow: what it needs, and beyond that only
/// with grain it can spare, because the seed is also food.
fn meant_ha(world: &World) -> f64 {
    let done = world.agriculture.sown_ha;
    let left = world.arable_ha() - done;
    let needed = (needed_ha(world) - done).max(0.0);
    let to_eat = (horizon_days(world) + SPARE_DAYS) * world.daily_need();
    let held = world.food.balance(Food::Granary) + expected_grams(world, horizon_days(world));
    let spare = held - seed_reserve(world) - to_eat;
    left.min(needed + spare.max(0) as f64 / SEED_G_PER_HA)
        .max(0.0)
}

/// What decided how much seed there was to spare.
fn store_cause(world: &World) -> EventId {
    match world.economy.store_band {
        StoreBand::Ample => world.agriculture.last_harvest.unwrap_or(FOUNDING),
        _ => world.economy.store_event,
    }
}

fn harvest_season(date: Date) -> bool {
    match date.month {
        8 => date.day >= HARVEST_START_DAY,
        9 | 10 => true,
        _ => false,
    }
}

fn start_sowing(world: &mut World) {
    let fields = &mut world.agriculture;
    fields.stage = FieldStage::Sowing;
    fields.sown_ha = 0.0;
    fields.growth = 0.0;
    fields.standing_grams = 0;
    fields.harvested_grams = 0;
    fields.season_causes.clear();
    fields.season_weather.clear();
}

fn sow(world: &mut World, labour: i64) {
    let left = world.arable_ha() - world.agriculture.sown_ha;
    let able = (labour as f64 / SOW_MIN_PER_HA).min(left).max(0.0);
    let mut ha = able.min(meant_ha(world));
    if ha < able {
        let cause = store_cause(world);
        note_cause(&mut world.agriculture.season_causes, cause);
    }
    let wanted = (ha * SEED_G_PER_HA).round() as i64;
    let got = world.food.transfer(Food::Granary, Food::Sown, wanted);
    if got < wanted {
        ha = got as f64 / SEED_G_PER_HA;
        let cause = store_cause(world);
        note_cause(&mut world.agriculture.season_causes, cause);
    }
    world.agriculture.sown_ha += ha;
}

fn finish_sowing(world: &mut World) {
    let arable = world.arable_ha();
    let fields = &world.agriculture;
    let mut causes = vec![fields.last_harvest.unwrap_or(FOUNDING)];
    let undersown = fields.sown_ha < arable - 0.5;
    if undersown {
        // While sowing, only a seed shortage writes to `season_causes`.
        if fields.season_causes.is_empty() {
            causes.extend(&fields.labour_lost);
        } else {
            causes.extend(&fields.season_causes);
        }
    }
    if fields.sown_ha > f64::from(world.land.arable_ha) + 0.5 {
        // More than there was to sow before the village cleared it.
        causes.extend(makers(world, &[WorkKind::Clearing]));
    }
    let ha = fields.sown_ha.round() as i32;
    // A clearing that decays while they sow gives back what was sown already.
    let of_ha = ha.max(arable.round() as i32);
    let event = world.emit(EventKind::FieldsSown { ha, of_ha }, &causes);
    let fields = &mut world.agriculture;
    if !undersown {
        fields.season_causes.clear();
    }
    fields.last_sowing = Some(event);
    fields.stage = FieldStage::Growing;
}

/// Linear between the points, level beyond the last.
fn on_curve(curve: &[(f64, f64)], x: f64) -> f64 {
    for pair in curve.windows(2) {
        let [(x0, y0), (x1, y1)] = [pair[0], pair[1]];
        if x <= x1 {
            return y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).max(0.0);
        }
    }
    curve[curve.len() - 1].1
}

/// How well today's water serves what drinks from there, 0..=1.
pub(super) fn water_factor(world: &World, drinks: Drinks) -> f64 {
    let water = &world.hydrology;
    match drinks {
        Drinks::Soil => on_curve(&MOISTURE_CURVE, f64::from(water.soil_permille)),
        Drinks::River => on_curve(&RIVER_CURVE, f64::from(water.river_level_mm)),
    }
}

/// `factor`, 0..=1, of a day's growth, once works have saved a part of what is
/// lost to dry soil, a low river or a chilled summer.
pub(super) fn with_works(world: &World, factor: f64) -> f64 {
    match world.works.gains().drought_loss {
        1000 => factor,
        loss => 1.0 - (1.0 - factor) * loss as f64 / 1000.0,
    }
}

/// How well today's warmth serves what needs it, 0..=1.
pub(super) fn warmth_factor(world: &World, (none, full): Warmth) -> f64 {
    ((world.weather.temperature_c - none) / (full - none)).clamp(0.0, 1.0)
}

/// What is wrong today with the water, or the warmth if its factor is `warm`.
pub(super) fn growing_trouble(world: &World, drinks: Drinks, warm: f64) -> Vec<EventId> {
    let water = &world.hydrology;
    let mut troubles = Vec::new();
    if warm < CHILLED_BELOW && world.weather.regime == Regime::Cold {
        troubles.push(world.weather.regime_event);
    }
    match drinks {
        Drinks::Soil => troubles.extend(water.soil_trouble),
        Drinks::River if water.river_band == RiverBand::Low => {
            troubles.push(water.river_event);
            // A later drought than the one that brought it down keeps it there.
            let regime = world.weather.regime_event;
            if world.weather.regime == Regime::Drought && regime > water.river_event {
                troubles.push(regime);
            }
        }
        Drinks::River => {}
    }
    troubles
}

fn grow(world: &mut World, labour: i64) {
    if world.agriculture.sown_ha <= 0.0 {
        return;
    }
    let wanted = world.agriculture.sown_ha * FIELD_MIN_PER_HA_DAY;
    let manned = (labour as f64 / wanted).min(1.0);
    let weeding = UNWEEDED_FACTOR + (1.0 - UNWEEDED_FACTOR) * manned;
    let crop = &world.homeland.profile().crop;
    let warm = crop.warmth.map_or(1.0, |w| warmth_factor(world, w));
    let (_, growing_days) = season_days(world);
    let water = water_factor(world, crop.drinks);
    // Reckoned apart, so that without works it is to the last bit what it was
    // before there were any.
    let spared = with_works(world, water * warm) - water * warm;
    let gain = water * weeding / growing_days * warm + spared * weeding / growing_days;
    let troubles = growing_trouble(world, crop.drinks, warm);
    let flooded = entered_flood(world);
    let regime = world.weather.regime_event;

    let fields = &mut world.agriculture;
    count_day(&mut fields.season_weather, regime);
    fields.growth = (fields.growth + gain).min(1.0);
    // No labour at all is the weekly rest day, not a shortage.
    if labour > 0
        && manned < UNDERMANNED_SHARE
        && let Some(&lost) = fields.labour_lost.last()
    {
        note_cause(&mut fields.season_causes, lost);
    }
    if flooded {
        fields.growth *= 1.0 - FLOOD_LOSS;
        note_cause(&mut fields.season_causes, world.hydrology.river_event);
    }
    // Noted last so that the weather is never the entry pushed off the list.
    for event in troubles {
        note_cause(&mut fields.season_causes, event);
    }
}

/// One more day under this regime.
pub(super) fn count_day(season: &mut Vec<(EventId, i32)>, regime: EventId) {
    match season.last_mut() {
        Some((event, days)) if *event == regime => *days += 1,
        _ => season.push((regime, 1)),
    }
}

/// Whether the river turned to flood within the day being accounted.
fn entered_flood(world: &World) -> bool {
    world.hydrology.river_band == RiverBand::Flood
        && world
            .events
            .get(world.hydrology.river_event)
            .is_some_and(|e| e.tick > world.tick - DAY)
}

fn start_harvest(world: &mut World) {
    let weather = season_regimes(world);
    let perfect = perfect_yield(world) * world.works.gains().harvest as f64 / 1000.0;
    let fields = &mut world.agriculture;
    if fields.season_causes.is_empty() {
        // Nothing went wrong: the crop is owed to the weather that held.
        fields.season_causes = weather;
    }
    fields.standing_grams = (fields.sown_ha * perfect * fields.growth).round() as i64;
    fields.stage = FieldStage::Harvesting;
}

/// The weather regimes this crop grew under, longest first.
pub(super) fn season_regimes(world: &World) -> Vec<EventId> {
    main_regimes(world, &world.agriculture.season_weather)
}

/// The regimes that held longest. A dry or cold one did nothing for what grew,
/// so it counts only if there was no other.
pub(super) fn main_regimes(world: &World, season: &[(EventId, i32)]) -> Vec<EventId> {
    let total: i32 = season.iter().map(|r| r.1).sum();
    let longest = season.iter().map(|r| r.1).max().unwrap_or(0);
    let enough = |days: i32| days * 100 >= total * SEASON_REGIME_PERCENT || days == longest;
    let mut regimes = season.to_vec();
    regimes.retain(|r| enough(r.1));
    let poor = |event: EventId| {
        matches!(
            world.events.get(event).map(|e| &e.kind),
            Some(EventKind::WeatherTurned { regime }) if regime.hinders_growth()
        )
    };
    if regimes.iter().any(|r| !poor(r.0)) {
        regimes.retain(|r| !poor(r.0));
    }
    regimes.sort_by_key(|(event, days)| (std::cmp::Reverse(*days), *event));
    regimes.truncate(MAX_SEASON_REGIMES);
    regimes.into_iter().map(|(event, _)| event).collect()
}

fn reap(world: &mut World, labour: i64) {
    let reachable = labour.max(0).saturating_mul(HARVEST_G_PER_MIN);
    let grams = reachable.min(world.agriculture.standing_grams);
    let moved = world.food.transfer(Food::Harvest, Food::Granary, grams);
    world.agriculture.standing_grams -= moved;
    world.agriculture.harvested_grams += moved;
}

fn finish_harvest(world: &mut World) {
    let fields = &world.agriculture;
    let grams = fields.harvested_grams;
    let lost_grams = fields.standing_grams;
    // With the mill there is, so that it lifts what comes in and not the season.
    let milled = world.works.gains().harvest as f64 / 1000.0;
    let perfect = fields.sown_ha * perfect_yield(world) * milled;
    let per_ha_permille = if perfect > 0.0 {
        (grams as f64 / perfect * 1000.0).round() as i32
    } else {
        0
    };

    let mut causes = fields.season_causes.clone();
    // A missing farmer costs less than bad soil does.
    causes.sort_by_key(|c| {
        let kind = world.events.get(*c).map(|e| &e.kind);
        matches!(
            kind,
            Some(
                EventKind::Died { .. }
                    | EventKind::Left { .. }
                    | EventKind::Command(_)
                    | EventKind::RivalDeed(_)
            )
        )
    });
    causes.extend(fields.last_sowing);
    if causes.is_empty() {
        causes.push(FOUNDING);
    }
    if lost_grams * 1000 > (grams + lost_grams) * LOSS_WORTH_EXPLAINING_PERMILLE {
        causes.extend(&fields.labour_lost);
    }
    let troubled = |c: &EventId| {
        world.events.get(*c).is_some_and(|e| match e.kind {
            EventKind::SoilTurned { .. } | EventKind::RiverTurned { .. } => true,
            EventKind::WeatherTurned { regime } => regime.hinders_growth(),
            _ => false,
        })
    };
    let helped: &[WorkKind] = if causes.iter().any(troubled) {
        &[WorkKind::Mill, WorkKind::Smithy, WorkKind::Channel]
    } else {
        &[WorkKind::Mill, WorkKind::Smithy]
    };
    causes.extend(makers(world, helped));

    let kind = EventKind::HarvestDone {
        grams,
        lost_grams,
        per_ha_permille,
    };
    let event = world.emit(kind, &causes);
    let fields = &mut world.agriculture;
    fields.last_harvest = Some(event);
    fields.last_harvest_grams = grams;
    fields.standing_grams = 0;
    fields.labour_lost.clear();
    fields.stage = FieldStage::Fallow;
}

fn labour_wanted(world: &World) -> i64 {
    let fields = &world.agriculture;
    let arable = world.arable_ha();
    let gang = |ha: f64| ha * FIELD_MIN_PER_HA_DAY;
    match fields.stage {
        FieldStage::Fallow => FALLOW_MIN_PER_DAY,
        FieldStage::Sowing => {
            let seeded = world.food.balance(Food::Granary) as f64 / SEED_G_PER_HA;
            let left = meant_ha(world).min(seeded);
            (left * SOW_MIN_PER_HA).min(gang(arable)).round() as i64
        }
        FieldStage::Growing => gang(fields.sown_ha).round() as i64,
        FieldStage::Harvesting => {
            let left = fields.standing_grams / HARVEST_G_PER_MIN;
            left.min(gang(arable).round() as i64)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customs::Tradition;
    use crate::sim::Sim;
    use crate::valley::Valley;
    use crate::world::{Regime, SoilBand};

    const FULL: i64 = 60 * 600;

    fn valley() -> World {
        let mut world = World::found(1, &Valley::generate(1), Tradition::Living);
        // The yields below are for this much land, whatever the seed gives.
        world.land.arable_ha = 170;
        world
    }

    fn set_soil(world: &mut World, band: SoilBand, permille: i32) -> EventId {
        let cause = [world.weather.regime_event];
        let event = world.emit(EventKind::SoilTurned { band, permille }, &cause);
        world.hydrology.soil_band = band;
        world.hydrology.soil_permille = permille;
        world.hydrology.soil_event = event;
        world.hydrology.soil_trouble = Some(event);
        event
    }

    fn days(world: &mut World, n: i64, labour: impl Fn(&World) -> i64) {
        for _ in 0..n {
            world.tick += DAY;
            world.agriculture.labour_minutes = labour(world);
            Agriculture::run(world);
            assert_eq!(world.food.error(), 0);
        }
    }

    /// One year; returns the harvest in grams and its event.
    fn year(world: &mut World, labour: i64) -> (i64, EventId) {
        let before = world.food.volume(Food::Harvest);
        days(world, YEAR / DAY, |_| labour);
        let event = world.agriculture.last_harvest.expect("a harvest");
        let entered = world.food.volume(Food::Harvest) - before;
        match world.events.get(event).map(|e| &e.kind) {
            Some(EventKind::HarvestDone { grams, .. }) => assert_eq!(*grams, entered),
            other => panic!("not a harvest: {other:?}"),
        }
        (entered, event)
    }

    fn causes(world: &World, event: EventId) -> Vec<EventId> {
        world.events.get(event).expect("event").causes.clone()
    }

    #[test]
    fn yield_follows_water_and_hands() {
        let (good, _) = year(&mut valley(), FULL);
        let (half, _) = year(&mut valley(), FULL / 2);
        let mut world = valley();
        let dry = set_soil(&mut world, SoilBand::Parched, 150);
        let (parched, harvest) = year(&mut world, FULL);
        println!("grams: good {good}, half {half}, parched {parched}");
        assert!((80_000_000..=110_000_000).contains(&good));
        assert!((60..=75).contains(&(half * 100 / good)));
        assert!(parched * 100 < good * 35);
        assert!(causes(&world, harvest).contains(&dry));
    }

    #[test]
    fn a_good_harvest_is_owed_to_the_weather_it_grew_under() {
        let mut world = valley();
        let turn = |world: &mut World, until: i64| {
            while world.tick < until * DAY {
                days(world, 1, |_| FULL);
            }
            let regime = Regime::Wet;
            let event = world.emit(EventKind::WeatherTurned { regime }, &[]);
            world.weather.regime_event = event;
            event
        };
        // Growing is days 120 to 225.
        let before = turn(&mut world, 100);
        let long = turn(&mut world, 130);
        let short = turn(&mut world, 185);
        let last = turn(&mut world, 224);
        let _ = turn(&mut world, 330);
        let harvest = causes(&world, world.agriculture.last_harvest.unwrap());
        let sowing = world.agriculture.last_sowing.unwrap();
        assert_eq!(harvest, [long, short, sowing]);
        assert!(!harvest.contains(&before) && !harvest.contains(&last));
    }

    #[test]
    fn a_village_that_loses_half_its_farmers_reaps_clearly_less() {
        for seed in 1..=5 {
            let mut sim = Sim::new(seed);
            sim.advance_years(3);
            let mut world = sim.world().clone();
            let farmers: Vec<_> = world
                .residents
                .iter()
                .copied()
                .filter(|p| world.person(*p).occupation == Occupation::Farmer)
                .collect();
            for p in farmers.iter().step_by(2) {
                world.people[p.index()].occupation = Occupation::Crafter;
            }
            let mut fewer = Sim::from_world(world);
            fewer.advance_years(1);
            sim.advance_years(1);
            let grams = |s: &Sim| s.world().agriculture.last_harvest_grams;
            let share = grams(&fewer) * 100 / grams(&sim);
            println!("seed {seed}: {} farmers, {share} %", farmers.len());
            assert!((55..=80).contains(&share), "{share}");
        }
    }

    #[test]
    fn lost_farmers_explain_grain_left_standing() {
        // Enough to sow and weed, then almost nobody for the harvest.
        let mut world = valley();
        let gone = world.emit(EventKind::Retired, &[FOUNDING]);
        world.agriculture.labour_lost.push(gone);
        days(&mut world, YEAR / DAY, |w| match w.agriculture.stage {
            FieldStage::Harvesting => 100,
            _ => FULL,
        });
        let harvest = world.agriculture.last_harvest.expect("a harvest");
        assert!(causes(&world, harvest).contains(&gone));
        assert!(world.agriculture.labour_lost.is_empty());
    }

    #[test]
    fn too_little_seed_limits_the_sowing_and_is_named() {
        let mut world = valley();
        let held = world.food.balance(Food::Granary);
        let keep = 10 * SEED_G_PER_HA as i64;
        world.food.transfer(Food::Granary, Food::Eaten, held - keep);
        let shortage = world.emit(EventKind::GranaryEmpty, &[FOUNDING]);
        world.economy.store_event = shortage;
        world.economy.store_band = StoreBand::Empty;
        days(&mut world, 130, |_| FULL);
        assert!((world.agriculture.sown_ha - 10.0).abs() < 1e-6);
        let sowing = world.agriculture.last_sowing.expect("sown");
        assert!(causes(&world, sowing).contains(&shortage));
    }

    #[test]
    fn stages_follow_the_calendar() {
        let mut world = valley();
        Agriculture::run(&mut world);
        for _ in 0..3 * YEAR / DAY {
            days(&mut world, 1, |w| match w.agriculture.stage {
                FieldStage::Harvesting => 0,
                _ => FULL,
            });
            let date = Date::at(world.tick);
            let expected = match (date.month, date.day) {
                (3 | 4, _) => FieldStage::Sowing,
                (5..=7, _) | (8, 1..=15) => FieldStage::Growing,
                (8..=10, _) => FieldStage::Harvesting,
                _ => FieldStage::Fallow,
            };
            assert_eq!(world.agriculture.stage, expected, "{date}");
        }
        let harvests = world
            .events
            .iter()
            .filter(|e| matches!(e.kind, EventKind::HarvestDone { .. }))
            .count();
        assert_eq!(harvests, 3);
    }
}
