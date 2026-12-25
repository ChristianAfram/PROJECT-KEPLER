//! Fire: what storms and the player set alight, and what it costs.
//!
//! Owns what a stroke of lightning does and the health of those whose house
//! burned. Enters houses in `world.works.burnt`; `systems::works` rebuilds them
//! and strikes them off.
//!
//! `approximate`:
//! - A fire is over in the moment it starts. There is no flame, smoke or wind,
//!   and nobody fights it.
//! - Only in a drought does it leap, to the nearest lived-in house within
//!   [`LEAP_M`], at most [`MOST_HOUSES`] houses a fire.
//! - "Sleeping at the neighbours'" is not simulated. Who lost a house loses some
//!   health at once, and a little each cold day for up to a year, but never so
//!   much that it alone makes them weak or likelier to die.
//! - Storms strike only on a day of heavy rain from April to September, in worlds
//!   whose people build (`Tradition::Living`): about one house in fifteen years.

use crate::clock::{DAY, Date, Tick, YEAR};
use crate::commands::Mark;
use crate::dice::Dice;
use crate::events::EventKind;
use crate::ids::{EventId, HouseholdId};
use crate::ledger::{Food, Water};
use crate::systems::System;
use crate::systems::demography::FRAIL_HEALTH;
use crate::systems::works::is_worn;
use crate::valley::Valley;
use crate::works::{Burnt, SOUND, Stage};
use crate::world::{Regime, SoilBand, World};

/// Work it takes to build a house again: two people for sixty days.
pub const REBUILD_MINUTES: i64 = 2 * 60 * 500;
/// How far a fire leaps in a drought, metres.
const LEAP_M: f32 = 40.0;
const MOST_HOUSES: usize = 3;
const LEAP_CHANCE: f64 = 0.5;

/// Chance that a struck house catches: in a drought, in a dry spell, when the
/// ground is sodden, and otherwise.
const IN_DROUGHT: f64 = 0.95;
const IN_DRY_SPELL: f64 = 0.8;
const WHEN_SODDEN: f64 = 0.25;
const USUALLY: f64 = 0.55;
/// Factor while rain falls, and again while snow lies.
const DAMPED: f64 = 0.25;
/// Snow on the ground from which roofs are wet, micrometres of water.
const SNOW_LIES_UM: i64 = 5_000;

/// Health lost on the night of the fire, and on each cold day after it.
const NIGHT_TOLL: i32 = 150;
const COLD_TOLL: i32 = 12;
/// Running mean of the temperature below which a lost house is felt, degrees C.
const COLD_C: f64 = 5.0;

/// Chance that a day of heavy rain in the warm months brings a stroke.
const STORM_CHANCE: f64 = 0.45;
const WARM_MONTHS: std::ops::RangeInclusive<u8> = 4..=9;
/// Shares of the strokes that hit a house and a work; the rest hit the store.
const ON_HOUSES: f64 = 0.7;
const ON_WORKS: f64 = 0.15;

/// What a work loses when struck: at least, and how much the draw adds.
const DAMAGE: (i32, usize) = (300, 401);
/// Percent of the common store that burns: at least, and how many counts.
const STORE_LOSS: (i64, usize) = (5, 21);
/// A loss of one part in this many of a year's food is still missed.
const MISSED_PART: i64 = 50;

pub struct Fire;

impl System for Fire {
    const NAME: &'static str = "fire";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        shiver(world);
        storm(world);
    }
}

/// Lightning on `at`, because of `cause`. Aimed at nothing it does nothing.
pub(crate) fn strike(world: &mut World, at: Mark, cause: EventId) {
    let there = match at {
        Mark::Home(plot) => plot < world.land.home_plots,
        Mark::Work(index) => (index as usize) < world.works.built.len(),
        Mark::Store => true,
    };
    if !there {
        return;
    }
    let kind = EventKind::LightningStruck { mark: at };
    let struck = holder(world, at);
    let stroke = world
        .events
        .push(world.tick, kind, &[cause], &[], struck, false);
    let mut dice = Dice::new(world.seed, &format!("fire {stroke}"), world.tick);
    match at {
        Mark::Home(plot) => house_fire(world, plot, stroke, &mut dice),
        Mark::Work(index) => damage(world, index as usize, stroke, &mut dice),
        Mark::Store => burn_store(world, stroke, &mut dice),
    }
}

/// Whose house a finger points at, for the log to keep: others may live there later.
pub(crate) fn holder(world: &World, at: Mark) -> Option<HouseholdId> {
    match at {
        Mark::Home(plot) => world.last_holder(plot),
        Mark::Work(_) | Mark::Store => None,
    }
}

/// Fires that took enough of the common store in the last year to be missed, for
/// the economy to name among the causes of a low store.
pub fn store_losses(world: &World) -> Vec<EventId> {
    if world.food.volume(Food::Burnt) == 0 {
        return Vec::new();
    }
    let year = world.daily_need() * YEAR / DAY;
    let recent = world.events.iter().rev();
    let recent = recent.take_while(|e| world.tick - e.tick < YEAR);
    recent
        .filter(
            |e| matches!(e.kind, EventKind::StoreBurned { grams } if grams * MISSED_PART >= year),
        )
        .map(|e| e.id)
        .collect()
}

/// Who lives in the house on this plot.
fn dwellers(world: &World, plot: u32) -> Option<HouseholdId> {
    let mut homes = world.resident_households();
    homes.find(|h| h.plot == Some(plot)).map(|h| h.id)
}

fn can_burn(world: &World, plot: u32) -> bool {
    !world.works.is_burnt(plot) && dwellers(world, plot).is_some()
}

/// How likely a struck house is to catch, and what made it dry, if anything.
fn tinder(world: &World) -> (f64, Option<EventId>) {
    let weather = &world.weather;
    let ground = &world.hydrology;
    let (mut chance, dried_by) = match (weather.regime, ground.soil_band) {
        (Regime::Drought, _) => (IN_DROUGHT, Some(weather.regime_event)),
        (_, SoilBand::Parched | SoilBand::Dry) => (
            IN_DRY_SPELL,
            Some(ground.soil_trouble.unwrap_or(ground.soil_event)),
        ),
        (Regime::Dry, _) => (IN_DRY_SPELL, Some(weather.regime_event)),
        (_, SoilBand::Waterlogged) => (WHEN_SODDEN, None),
        (_, SoilBand::Good) => (USUALLY, None),
    };
    if weather.rain_um_h > 0 {
        chance *= DAMPED;
    }
    if world.water.balance(Water::Snowpack) > SNOW_LIES_UM {
        chance *= DAMPED;
    }
    (chance, dried_by)
}

fn house_fire(world: &mut World, plot: u32, stroke: EventId, dice: &mut Dice) {
    let (chance, dried_by) = tinder(world);
    if !can_burn(world, plot) || !dice.chance(chance) {
        return;
    }
    let mut causes: Vec<EventId> = [stroke].into_iter().chain(dried_by).collect();
    let mut last = burn(world, plot, &causes);
    let weather = &world.weather;
    if weather.regime != Regime::Drought || weather.rain_um_h > 0 {
        return;
    }
    // The world keeps no map; the seed gives the same one again.
    let homes = Valley::generate_in(world.homeland, world.seed).homes;
    let mut from = plot;
    for _ in 1..MOST_HOUSES {
        let Some(next) = neighbour(world, &homes, from) else {
            return;
        };
        if !dice.chance(LEAP_CHANCE) {
            return;
        }
        causes[0] = last;
        last = burn(world, next, &causes);
        from = next;
    }
}

/// The nearest house within a leap of this one that can burn.
fn neighbour(world: &World, homes: &[[f32; 2]], from: u32) -> Option<u32> {
    let here = homes.get(from as usize)?;
    let apart = |plot: u32| {
        let there = homes.get(plot as usize)?;
        Some((there[0] - here[0]).hypot(there[1] - here[1]))
    };
    (0..world.land.home_plots)
        .filter(|p| *p != from && can_burn(world, *p))
        .filter_map(|p| Some((apart(p)?, p)))
        .filter(|(metres, _)| *metres <= LEAP_M)
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map(|(_, plot)| plot)
}

/// The house on a lived-in plot burns down.
fn burn(world: &mut World, plot: u32, causes: &[EventId]) -> EventId {
    let Some(home) = dwellers(world, plot) else {
        unreachable!("only lived-in houses burn");
    };
    let event = world.emit_household(EventKind::HouseBurned, causes, home);
    world
        .food
        .transfer(Food::Pantry(home), Food::Burnt, i64::MAX);
    hurt(world, home, NIGHT_TOLL);
    world.works.burnt.push(Burnt {
        plot,
        left: REBUILD_MINUTES,
        event,
    });
    event
}

/// Take health from a household, never below where frailty begins.
fn hurt(world: &mut World, home: HouseholdId, toll: i32) {
    for id in &world.households[home.index()].members {
        let person = &mut world.people[id.index()];
        let least = person.health.min(FRAIL_HEALTH);
        person.health = (person.health - toll).max(least);
    }
}

/// A cold day without a house of one's own.
fn shiver(world: &mut World) {
    if world.weather.mean_c >= COLD_C {
        return;
    }
    for i in 0..world.works.burnt.len() {
        let burnt = world.works.burnt[i];
        let fresh = world.events.get(burnt.event);
        if fresh.is_some_and(|e| world.tick - e.tick <= YEAR)
            && let Some(home) = dwellers(world, burnt.plot)
        {
            hurt(world, home, COLD_TOLL);
        }
    }
}

fn damage(world: &mut World, index: usize, stroke: EventId, dice: &mut Dice) {
    let lost = DAMAGE.0 + dice.below(DAMAGE.1) as i32;
    let tick = world.tick;
    let mut work = world.works.built[index];
    let (kind, nth) = (work.kind, work.nth);
    let told = match work.stage {
        Stage::Ruined => return,
        Stage::Building => {
            work.done -= work.done * i64::from(lost) / 1000;
            None
        }
        Stage::Standing => {
            let was_sound = work.condition >= SOUND;
            work.condition = (work.condition - lost).max(0);
            if work.condition == 0 {
                work.stage = Stage::Ruined;
                work.since = tick;
                Some(EventKind::WorkRuined { work: kind, nth })
            } else {
                let worn = was_sound && work.condition < SOUND;
                worn.then_some(EventKind::WorkWorn { work: kind, nth })
            }
        }
    };
    if let Some(kind) = told {
        let mut causes = vec![stroke];
        if is_worn(world, &work) {
            causes.push(work.event);
        }
        work.event = world.emit(kind, &causes);
    }
    world.works.built[index] = work;
}

fn burn_store(world: &mut World, stroke: EventId, dice: &mut Dice) {
    let percent = STORE_LOSS.0 + dice.below(STORE_LOSS.1) as i64;
    let grams = world.food.balance(Food::Granary) * percent / 100;
    if grams > 0 {
        world.food.transfer(Food::Granary, Food::Burnt, grams);
        world.emit(EventKind::StoreBurned { grams }, &[stroke]);
    }
}

/// Lightning out of a storm.
fn storm(world: &mut World) {
    if !world.builds() {
        return;
    }
    let Some((at, rain)) = world.weather.heavy_rain else {
        return;
    };
    if world.tick - at >= DAY || !WARM_MONTHS.contains(&Date::at(at).month) {
        return;
    }
    // Lands of one world share its seed, but not their thunder.
    let mut dice = world.dice(&format!("storm {}", world.homeland));
    if !dice.chance(STORM_CHANCE) {
        return;
    }
    let roll = dice.unit();
    let standing: Vec<u32> = (0..)
        .zip(&world.works.built)
        .filter(|(_, w)| w.stage != Stage::Ruined)
        .map(|(i, _)| i)
        .collect();
    let plots: Vec<u32> = world.resident_households().filter_map(|h| h.plot).collect();
    let mark = if roll >= ON_HOUSES + ON_WORKS {
        Mark::Store
    } else if roll >= ON_HOUSES && !standing.is_empty() {
        Mark::Work(*dice.pick(&standing))
    } else if !plots.is_empty() {
        Mark::Home(*dice.pick(&plots))
    } else {
        Mark::Store
    };
    strike(world, mark, rain);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customs::Tradition;
    use crate::works::{WHOLE, Work, WorkKind};

    fn village() -> World {
        World::found(3, &Valley::generate(3), Tradition::Living)
    }

    fn with_work(stage: Stage, condition: i32) -> World {
        let mut world = village();
        let founding = EventId(0);
        for (kind, stage, condition) in [
            (WorkKind::Mill, stage, condition),
            (WorkKind::Hall, Stage::Standing, WHOLE),
        ] {
            world.works.built.push(Work {
                kind,
                nth: 0,
                stage,
                since: 0,
                condition,
                done: 1000,
                wanted: 2000,
                champion: None,
                begun: founding,
                event: founding,
            });
        }
        world
    }

    fn struck(world: &mut World) -> (EventId, Vec<EventKind>) {
        let before = world.events.len();
        strike(world, Mark::Work(0), EventId(0));
        let new = world.events.iter().skip(before);
        (
            EventId(before as u32),
            new.map(|e| e.kind.clone()).collect(),
        )
    }

    #[test]
    fn a_stroke_keeps_the_name_of_whom_it_hit() {
        let mut world = World::found(3, &Valley::generate(3), Tradition::Living);
        let home = world.resident_households().next().expect("lives there").id;
        let plot = world.household(home).plot.expect("a house");
        let at = Mark::Home(plot);
        let command = crate::commands::apply(&mut world, crate::Command::Strike { at });
        let stroke = EventId(command.0 + 1);
        let tell = |w: &World| {
            [command, stroke].map(|e| crate::narrate::describe(w, w.events.get(e).unwrap()))
        };
        let then = tell(&world);
        let name = format!("the {} household", world.household(home).surname);
        assert!(then.iter().all(|s| s.contains(&name)), "{then:?}");
        // Somebody else moves in.
        let other = world.resident_households().nth(1).expect("another").id;
        world.holders.insert(plot, other);
        assert_eq!(tell(&world), then);
    }

    #[test]
    fn lands_of_one_seed_have_storms_of_their_own() {
        let strokes = |land: crate::Homeland| -> Vec<bool> {
            let mut world = crate::Sim::found(land, 3).into_world();
            let rain = world.emit(EventKind::HeavyRain { um: 9_000 }, &[EventId(0)]);
            let mut struck = |day: i64| {
                world.tick = crate::clock::YEAR + (150 + day) * DAY;
                world.weather.heavy_rain = Some((world.tick - 1, rain));
                let before = world.events.len();
                storm(&mut world);
                world.events.len() > before
            };
            (0..40).map(&mut struck).collect()
        };
        assert_ne!(
            strokes(crate::Homeland::Woods),
            strokes(crate::Homeland::Snow)
        );
    }

    #[test]
    fn a_struck_work_loses_condition_and_no_other_does() {
        let mut world = with_work(Stage::Standing, WHOLE);
        let hall = world.works.built[1];
        let (stroke, told) = struck(&mut world);
        let mill = world.works.built[0];
        assert!((300..=700).contains(&(WHOLE - mill.condition)), "{mill:?}");
        assert_eq!(mill.stage, Stage::Standing);
        assert_eq!(world.works.built[1], hall);
        assert!(matches!(told[0], EventKind::LightningStruck { .. }));
        if mill.condition < SOUND {
            assert!(matches!(told[1], EventKind::WorkWorn { .. }));
            assert_eq!(world.events.get(mill.event).unwrap().causes, [stroke]);
        }
    }

    #[test]
    fn a_work_struck_to_nothing_falls_to_ruin_for_that_reason() {
        let mut world = with_work(Stage::Standing, 200);
        world.tick = DAY;
        let (stroke, told) = struck(&mut world);
        let mill = world.works.built[0];
        assert_eq!((mill.stage, mill.condition), (Stage::Ruined, 0));
        assert_eq!(mill.since, DAY);
        assert!(matches!(
            told[..],
            [
                EventKind::LightningStruck { .. },
                EventKind::WorkRuined { .. }
            ]
        ));
        assert_eq!(world.events.get(mill.event).unwrap().causes, [stroke]);
        // A ruin has nothing more to lose.
        let ruin = world.works.built[0];
        assert_eq!(struck(&mut world).1.len(), 1);
        assert_eq!(world.works.built[0], ruin);
    }

    #[test]
    fn a_work_being_built_loses_part_of_what_was_done() {
        let mut world = with_work(Stage::Building, 0);
        struck(&mut world);
        let mill = world.works.built[0];
        assert!((300..=700).contains(&mill.done), "{}", mill.done);
        assert_eq!(mill.stage, Stage::Building);
    }

    #[test]
    fn a_drought_fire_leaps_to_three_houses_at_most_each_from_the_one_before() {
        let mut longest = 0;
        for seed in 1..=3 {
            let valley = Valley::generate(seed);
            let mut world = World::found(seed, &valley, Tradition::Living);
            world.weather.regime = Regime::Drought;
            world.weather.rain_um_h = 0;
            let homes = valley.homes;
            for plot in 0..world.land.home_plots {
                let mut w = world.clone();
                let before = w.events.len();
                strike(&mut w, Mark::Home(plot), EventId(0));
                let burnt = w.works.burnt.clone();
                assert!(burnt.len() <= MOST_HOUSES);
                longest = longest.max(burnt.len());
                for pair in burnt.windows(2) {
                    let event = w.events.get(pair[1].event).unwrap();
                    assert_eq!(event.causes[0], pair[0].event);
                    let (a, b) = (homes[pair[0].plot as usize], homes[pair[1].plot as usize]);
                    assert!((a[0] - b[0]).hypot(a[1] - b[1]) <= LEAP_M);
                }
                if let Some(first) = burnt.first() {
                    assert_eq!(first.plot, plot);
                    let event = w.events.get(first.event).unwrap();
                    assert_eq!(event.causes[0], EventId(before as u32));
                    assert_eq!(event.causes.len(), 2, "the drought is named");
                }
                assert_eq!(w.audit(), Vec::<String>::new());
            }
        }
        assert_eq!(longest, MOST_HOUSES, "no fire ever spread");
    }

    #[test]
    fn rain_and_snow_keep_roofs_from_catching() {
        let mut world = village();
        world.weather.rain_um_h = 0;
        let (dry, _) = tinder(&world);
        world.weather.rain_um_h = 1;
        assert!(tinder(&world).0 < dry / 2.0);
        world.weather.rain_um_h = 0;
        world
            .water
            .transfer(Water::Founding, Water::Snowpack, SNOW_LIES_UM + 1);
        assert!(tinder(&world).0 < dry / 2.0);
    }

    #[test]
    fn a_burnt_house_is_felt_in_the_cold_for_a_year_and_no_longer() {
        let mut world = village();
        let plot = world.households[0].plot.unwrap();
        burn(&mut world, plot, &[EventId(0)]);
        let health = |w: &World| {
            let members = &w.households[0].members;
            members.iter().map(|p| w.person(*p).health).sum::<i32>()
        };
        for id in world.households[0].members.clone() {
            world.people[id.index()].health = 900;
        }
        let whole = health(&world);
        world.weather.mean_c = COLD_C + 1.0;
        shiver(&mut world);
        assert_eq!(health(&world), whole, "warm");
        world.weather.mean_c = COLD_C - 1.0;
        shiver(&mut world);
        assert!(health(&world) < whole, "cold");
        for _ in 0..200 {
            shiver(&mut world);
        }
        let worst = world.households[0].members.len() as i32 * FRAIL_HEALTH;
        assert_eq!(health(&world), worst, "never frail from this alone");
        for id in world.households[0].members.clone() {
            world.people[id.index()].health = 900;
        }
        world.tick = YEAR + DAY;
        shiver(&mut world);
        assert_eq!(health(&world), whole, "after a year");
    }

    #[test]
    fn a_loss_from_the_store_is_offered_as_a_cause_for_a_year() {
        let mut world = village();
        assert!(store_losses(&world).is_empty());
        strike(&mut world, Mark::Store, EventId(0));
        let last = EventId(world.events.len() as u32 - 1);
        assert_eq!(store_losses(&world), [last]);
        world.tick = YEAR;
        assert!(store_losses(&world).is_empty());
    }
}
