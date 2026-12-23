//! Hydrology: river level and soil moisture from rainfall.
//!
//! Owns `world.hydrology`. Runs daily. All water moves by
//! `world.water.transfer`, whole micrometres, between lumped buckets
//! (`approximate`: nothing here is spatial).
//! - Route everything in `Falling`: `land.runoff_permille` of it (more when the
//!   soil is nearly full) to `River`, the rest to `Soil`, and what exceeds
//!   `SOIL_CAPACITY_UM` to `River`.
//! - `Soil -> Evaporated` by temperature and by how wet the soil is; more forest
//!   evaporates slightly more. `Soil -> Groundwater` percolation when moist,
//!   `Groundwater -> River` baseflow, `River -> Outflow` a large daily share.
//! - `soil_permille` = Soil / `SOIL_CAPACITY_UM`. `river_level_mm` grows with the
//!   square root of the `River` stock, about 800 in an ordinary spring.
//! - Soil bands: Parched below 180, Dry below 330, Waterlogged above 930, else
//!   Good. River: Low below 500 mm, Flood above 1600 mm, else Normal. A band is
//!   entered at its threshold and left only once the value is a margin beyond
//!   it, so a change back must last a few days or be large. On change emit
//!   `SoilTurned` / `RiverTurned` and store the id.
//! - Causes: `weather.regime_event`; plus `rain_command` if younger than 30 days
//!   and the change is towards wetter; plus `heavy_rain` if younger than 3 days
//!   and towards wetter.

use crate::clock::{DAY, Tick};
use crate::events::EventKind;
use crate::ids::EventId;
use crate::ledger::Water;
use crate::systems::System;
use crate::world::{RiverBand, SOIL_CAPACITY_UM, SoilBand, World};

/// Soil moisture (permille) above which a growing share of rain runs off.
const SATURATING_PERMILLE: i64 = 800;
/// Runoff share of rain on completely full soil, permille.
const FULL_SOIL_RUNOFF_PERMILLE: i64 = 800;

/// Evaporation demand at or below 0 C, micrometres per day.
const EVAPORATION_BASE_UM: f64 = 250.0;
/// Extra evaporation demand per degree above 0 C, micrometres per day.
const EVAPORATION_PER_C_UM: f64 = 110.0;
/// Soil moisture (permille) from which evaporation meets the whole demand.
const EVAPORATION_FULL_PERMILLE: i64 = 700;
/// Extra evaporation of a fully forested catchment, permille of demand.
const FOREST_EVAPORATION_PERMILLE: i64 = 100;

/// Soil moisture (permille) above which water seeps down.
const PERCOLATION_FROM_PERMILLE: i64 = 600;
/// Share of the water above that mark which seeps down each day, permille.
const PERCOLATION_PERMILLE: i64 = 60;
/// Share of the groundwater that reaches the river each day, permille.
const BASEFLOW_PERMILLE: i64 = 10;
/// Share of the river's water that leaves the valley each day, permille.
const OUTFLOW_PERMILLE: i64 = 150;

/// `level_mm^2 / stock_um`: a stock of 2000 um stands at 800 mm.
const RATING_MM2_PER_UM: i64 = 95;

/// Soil thresholds, permille.
const PARCHED_BELOW: i32 = 180;
const DRY_BELOW: i32 = 330;
const WATERLOGGED_ABOVE: i32 = 930;
/// How far past a threshold the soil must get to leave a band, permille.
/// A few days of ordinary drying, or one good shower.
const SOIL_MARGIN: i32 = 40;

/// River thresholds, millimetres. The `_END` level is where the band is left.
const LOW_BELOW_MM: i32 = 500;
const LOW_END_MM: i32 = 650;
const FLOOD_ABOVE_MM: i32 = 1600;
const FLOOD_END_MM: i32 = 1200;

/// How long after a `rain` command it still counts as a cause.
const RAIN_COMMAND_MEMORY: Tick = 30 * DAY;
/// How long after a `HeavyRain` it still counts as a cause.
const HEAVY_RAIN_MEMORY: Tick = 3 * DAY;

pub struct Hydrology;

impl System for Hydrology {
    const NAME: &'static str = "hydrology";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        route_rain(world);
        evaporate(world);
        percolate(world);
        drain(world);
        update_soil(world);
        update_river(world);
    }
}

fn soil_permille(world: &World) -> i64 {
    world.water.balance(Water::Soil) * 1000 / SOIL_CAPACITY_UM
}

/// Share of today's rain that goes straight to the river, permille.
fn runoff_permille(world: &World) -> i64 {
    let base = i64::from(world.land.runoff_permille);
    let over = (soil_permille(world) - SATURATING_PERMILLE).max(0);
    let extra = (FULL_SOIL_RUNOFF_PERMILLE - base).max(0);
    base + extra * over / (1000 - SATURATING_PERMILLE)
}

fn route_rain(world: &mut World) {
    let fallen = world.water.balance(Water::Falling);
    let soaking = fallen - fallen * runoff_permille(world).min(1000) / 1000;
    let room = (SOIL_CAPACITY_UM - world.water.balance(Water::Soil)).max(0);
    let soaked = soaking.min(room);
    world.water.transfer(Water::Falling, Water::Soil, soaked);
    world
        .water
        .transfer(Water::Falling, Water::River, fallen - soaked);
}

fn evaporate(world: &mut World) {
    let warmth = world.weather.temperature_c.max(0.0);
    let demand = (EVAPORATION_BASE_UM + EVAPORATION_PER_C_UM * warmth).round() as i64;
    let forest = i64::from(world.land.forest_permille) * FOREST_EVAPORATION_PERMILLE / 1000;
    let wetness = soil_permille(world).min(EVAPORATION_FULL_PERMILLE) as f64
        / EVAPORATION_FULL_PERMILLE as f64;
    // wetness^0.75: drying soil holds on, but not so much that droughts crawl.
    let supply = wetness.sqrt() * wetness.sqrt().sqrt();
    let um = ((demand * (1000 + forest) / 1000) as f64 * supply).round() as i64;
    world
        .water
        .transfer(Water::Soil, Water::Evaporated, um.max(0));
}

fn percolate(world: &mut World) {
    let held = SOIL_CAPACITY_UM * PERCOLATION_FROM_PERMILLE / 1000;
    let spare = (world.water.balance(Water::Soil) - held).max(0);
    world.water.transfer(
        Water::Soil,
        Water::Groundwater,
        spare * PERCOLATION_PERMILLE / 1000,
    );
}

fn drain(world: &mut World) {
    let base = world.water.balance(Water::Groundwater) * BASEFLOW_PERMILLE / 1000;
    world.water.transfer(Water::Groundwater, Water::River, base);
    let out = world.water.balance(Water::River) * OUTFLOW_PERMILLE / 1000;
    world.water.transfer(Water::River, Water::Outflow, out);
}

fn update_soil(world: &mut World) {
    let permille = soil_permille(world) as i32;
    world.hydrology.soil_permille = permille;
    let old = world.hydrology.soil_band;
    let band = soil_band(permille, old);
    if band == old {
        return;
    }
    let causes = causes(world, band as u8 > old as u8);
    world.hydrology.soil_band = band;
    world.hydrology.soil_event = world.emit(EventKind::SoilTurned { band, permille }, &causes);
}

fn update_river(world: &mut World) {
    let level_mm = (world.water.balance(Water::River) * RATING_MM2_PER_UM).isqrt() as i32;
    world.hydrology.river_level_mm = level_mm;
    let old = world.hydrology.river_band;
    let band = river_band(level_mm, old);
    if band == old {
        return;
    }
    let causes = causes(world, band as u8 > old as u8);
    world.hydrology.river_band = band;
    world.hydrology.river_event = world.emit(EventKind::RiverTurned { band, level_mm }, &causes);
}

fn soil_band(permille: i32, current: SoilBand) -> SoilBand {
    let margin = |inside: bool| if inside { SOIL_MARGIN } else { 0 };
    let parched = current == SoilBand::Parched;
    let dry = parched || current == SoilBand::Dry;
    let waterlogged = current == SoilBand::Waterlogged;
    if permille < PARCHED_BELOW + margin(parched) {
        SoilBand::Parched
    } else if permille < DRY_BELOW + margin(dry) {
        SoilBand::Dry
    } else if permille > WATERLOGGED_ABOVE - margin(waterlogged) {
        SoilBand::Waterlogged
    } else {
        SoilBand::Good
    }
}

fn river_band(level_mm: i32, current: RiverBand) -> RiverBand {
    let low = if current == RiverBand::Low {
        LOW_END_MM
    } else {
        LOW_BELOW_MM
    };
    let flood = if current == RiverBand::Flood {
        FLOOD_END_MM
    } else {
        FLOOD_ABOVE_MM
    };
    if level_mm < low {
        RiverBand::Low
    } else if level_mm > flood {
        RiverBand::Flood
    } else {
        RiverBand::Normal
    }
}

/// What drove a band change. Rain only explains a change towards wetter.
fn causes(world: &World, wetter: bool) -> Vec<EventId> {
    let weather = &world.weather;
    let mut causes = vec![weather.regime_event];
    if wetter {
        let recent = |latest: Option<(Tick, EventId)>, memory: Tick| {
            latest
                .filter(|(at, _)| world.tick - at < memory)
                .map(|(_, event)| event)
        };
        causes.extend(recent(weather.rain_command, RAIN_COMMAND_MEMORY));
        causes.extend(recent(weather.heavy_rain, HEAVY_RAIN_MEMORY));
    }
    causes
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;
    use crate::clock::{Date, MONTH, Season, YEAR};
    use crate::commands::{self, Command};
    use crate::dice::Dice;
    use crate::sim::Sim;
    use crate::valley::Valley;
    use crate::world::Regime;

    fn founded(seed: u64) -> World {
        let world = Sim::new(seed).world().clone();
        assert_eq!(world.land, Valley::generate(seed).land());
        world
    }

    fn turn(world: &mut World, regime: Regime) {
        world.weather.regime = regime;
        world.weather.regime_event = world.emit(EventKind::WeatherTurned { regime }, &[]);
    }

    /// Stand-in for the weather system: one day of irregular rain (about
    /// 800 mm a year when Normal, more in autumn) and seasonal temperature,
    /// then hydrology.
    fn day(world: &mut World) {
        let date = Date::at(world.tick);
        let year = f64::from(date.day_of_year()) / 360.0;
        let mut dice = Dice::new(world.seed, "test-weather", world.tick);
        world.tick += DAY;
        let scale = match world.weather.regime {
            Regime::Drought => 0.25,
            Regime::Dry => 0.65,
            Regime::Normal => 1.0,
            Regime::Wet => 1.45,
        };
        let season = 1.0 + 0.2 * (TAU * (year - 0.83)).cos();
        // 35 % wet days, exponential amounts: mean 800 mm / 360 days overall.
        let wet = dice.chance(0.35);
        let amount = -(1.0 - dice.unit()).ln() * 800_000.0 / 360.0 / 0.35;
        let um = if wet {
            (amount * season * scale) as i64
        } else {
            0
        };
        world.water.transfer(Water::Sky, Water::Falling, um);
        world.weather.rain_today_um = um;
        // Peaks in mid July, coldest in mid January.
        world.weather.temperature_c =
            9.0 - 9.0 * (TAU * (year - 15.0 / 360.0)).cos() + dice.bell() * 2.0;
        if um > 40_000 {
            let cause = world.weather.regime_event;
            let event = world.emit(EventKind::HeavyRain { um }, &[cause]);
            world.weather.heavy_rain = Some((world.tick, event));
        }
        Hydrology::run(world);
        assert_eq!(world.water.error(), 0);
    }

    fn days(world: &mut World, n: i64) {
        for _ in 0..n {
            day(world);
        }
    }

    fn band_changes(world: &World) -> (usize, usize) {
        let count = |f: fn(&EventKind) -> bool| world.events.iter().filter(|e| f(&e.kind)).count();
        (
            count(|k| matches!(k, EventKind::SoilTurned { .. })),
            count(|k| matches!(k, EventKind::RiverTurned { .. })),
        )
    }

    /// Mean soil permille per season (spring first) and mean river level in
    /// spring, over many seeds with the regime held for two years.
    fn climate(regime: Regime) -> ([i64; 4], i64) {
        let (mut soil, mut n) = ([0i64; 4], [0i64; 4]);
        let (mut river, mut springs) = (0, 0);
        for seed in 0..20 {
            let mut world = founded(seed);
            turn(&mut world, regime);
            days(&mut world, YEAR / DAY);
            for _ in 0..YEAR / DAY {
                day(&mut world);
                let season = match Date::at(world.tick - DAY).season() {
                    Season::Spring => 0,
                    Season::Summer => 1,
                    Season::Autumn => 2,
                    Season::Winter => 3,
                };
                soil[season] += i64::from(world.hydrology.soil_permille);
                n[season] += 1;
                if season == 0 {
                    river += i64::from(world.hydrology.river_level_mm);
                    springs += 1;
                }
            }
        }
        (std::array::from_fn(|i| soil[i] / n[i]), river / springs)
    }

    #[test]
    fn soil_follows_the_season_and_the_regime() {
        let results = [Regime::Drought, Regime::Dry, Regime::Normal, Regime::Wet].map(|r| {
            let (soil, river) = climate(r);
            println!("{r:?}: soil spring/summer/autumn/winter {soil:?}, spring river {river} mm");
            (soil, river)
        });
        let [(drought, _), (dry, _), (normal, spring_river), (wet, _)] = results;
        assert!((450..=650).contains(&normal[1]), "normal summer {normal:?}");
        assert!(normal[3] >= 700, "normal winter {normal:?}");
        assert!((250..=370).contains(&dry[1]), "dry summer {dry:?}");
        assert!(drought[1] < 180, "drought summer {drought:?}");
        assert!(wet[1] > normal[1]);
        assert!((650..=950).contains(&spring_river), "{spring_river} mm");
    }

    #[test]
    fn three_summer_months_of_drought_parch_the_soil_and_one_wet_month_repairs_it() {
        let mut parched = Vec::new();
        let mut repaired = Vec::new();
        for seed in 0..20 {
            let mut world = founded(seed);
            days(&mut world, (YEAR + 4 * MONTH) / DAY); // to early May
            turn(&mut world, Regime::Drought);
            days(&mut world, 3 * MONTH / DAY);
            parched.push(world.hydrology.soil_permille);
            turn(&mut world, Regime::Wet);
            days(&mut world, MONTH / DAY);
            repaired.push(world.hydrology.soil_permille);
        }
        let mean = |v: &[i32]| v.iter().sum::<i32>() / v.len() as i32;
        println!("after 3 drought months {parched:?}");
        println!("after 1 wet month {repaired:?}");
        // A few seeds get a lucky storm; the typical valley is parched.
        assert!(mean(&parched) < PARCHED_BELOW);
        assert!(parched.iter().filter(|p| **p < PARCHED_BELOW).count() >= 15);
        assert!(mean(&repaired) >= DRY_BELOW + SOIL_MARGIN);
    }

    #[test]
    fn bands_do_not_flicker_in_ordinary_years() {
        let (mut soil, mut river) = (0, 0);
        let (seeds, years) = (20, 5);
        for seed in 0..seeds {
            let mut world = founded(seed);
            days(&mut world, years * YEAR / DAY);
            let (s, r) = band_changes(&world);
            soil += s;
            river += r;
        }
        let per_year = |n: usize| n as f64 / (seeds as f64 * years as f64);
        println!(
            "SoilTurned {:.2}/year, RiverTurned {:.2}/year",
            per_year(soil),
            per_year(river)
        );
        assert!(per_year(soil) <= 4.0);
        assert!(per_year(river) <= 6.0);
    }

    #[test]
    fn hysteresis_holds_a_band_near_its_threshold() {
        use SoilBand::{Dry, Good, Parched, Waterlogged};
        assert_eq!(soil_band(329, Good), Dry);
        assert_eq!(soil_band(345, Dry), Dry);
        assert_eq!(soil_band(345, Good), Good);
        assert_eq!(soil_band(370, Dry), Good);
        assert_eq!(soil_band(200, Parched), Parched);
        assert_eq!(soil_band(200, Dry), Dry);
        assert_eq!(soil_band(900, Waterlogged), Waterlogged);
        assert_eq!(soil_band(900, Good), Good);
        assert_eq!(soil_band(950, Parched), Waterlogged);
        assert_eq!(river_band(550, RiverBand::Low), RiverBand::Low);
        assert_eq!(river_band(550, RiverBand::Normal), RiverBand::Normal);
        assert_eq!(river_band(1300, RiverBand::Flood), RiverBand::Flood);
        assert_eq!(river_band(1300, RiverBand::Normal), RiverBand::Normal);
    }

    #[test]
    fn a_flooding_rain_command_is_named_and_later_drying_is_not_blamed_on_it() {
        let mut world = founded(1);
        let command = commands::apply(&mut world, Command::Rain { mm: 200 });
        world.tick += DAY;
        Hydrology::run(&mut world);
        assert_eq!(world.water.error(), 0);
        assert_eq!(world.water.balance(Water::Falling), 0);
        assert!(world.water.balance(Water::Soil) <= SOIL_CAPACITY_UM);
        assert_eq!(world.hydrology.river_band, RiverBand::Flood);
        let regime = world.weather.regime_event;
        let causes_of = |w: &World, id| w.events.get(id).map(|e| e.causes.clone());
        for id in [world.hydrology.soil_event, world.hydrology.river_event] {
            assert_eq!(causes_of(&world, id), Some(vec![regime, command]));
        }
        // The flood passes while the command is still recent.
        let flood = world.hydrology.river_event;
        while world.hydrology.river_event == flood {
            world.tick += DAY;
            Hydrology::run(&mut world);
        }
        let after = causes_of(&world, world.hydrology.river_event);
        assert_eq!(after, Some(vec![regime]));
    }

    #[test]
    fn heavy_rain_and_old_commands_are_cited_only_while_recent() {
        let mut world = founded(2);
        let command = commands::apply(&mut world, Command::Rain { mm: 1 });
        let regime = world.weather.regime_event;
        world.tick = 29 * DAY;
        let storm = world.emit(EventKind::HeavyRain { um: 50_000 }, &[regime]);
        world.weather.heavy_rain = Some((world.tick, storm));
        assert_eq!(causes(&world, true), [regime, command, storm]);
        assert_eq!(causes(&world, false), [regime]);
        world.tick += 3 * DAY;
        assert_eq!(causes(&world, true), [regime]);
    }
}
