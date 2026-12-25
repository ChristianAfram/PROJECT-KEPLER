//! People: hunger, health, an hourly routine. Age, occupation and household
//! changes belong to demography.
//!
//! Owns `hunger`, `health`, `place`, `activity`, `hungry`, `weak` of residents,
//! and adds to `labour_minutes`, `farm_minutes`, `craft_minutes`. This is the
//! hot loop, 200 people x 864,000 hours per century: no allocation per person,
//! no event-log scans.
//! - Each run accounts for the hour that just ended; `place` and `activity` say
//!   what was done in it.
//! - Routine by local hour, a household running 0 or 1 h late by its id so the
//!   village does not move in lockstep while a family still eats together: sleep
//!   about 21-5; meals 6, 12, 18 at home; work 7-12 and 13-18 (from November to
//!   February 8-12 and 13-16); otherwise on the square or at home; every seventh
//!   day no work except farmers while Sowing or Harvesting. Farmers go to
//!   Fields, Woodcutters to Forest, Crafters to Workshop; Children play on the
//!   square or at home; Elders rest at home or on the square. Heavy rain (over
//!   4 mm/h) keeps people at home, except farmers in Harvesting and crafters,
//!   whose workshop is indoors. `weak` people and those with a fever stay home.
//! - Custom can change that (`customs::Form`): in the hot months nobody works from
//!   13 to 15 and all go on until 20; in the frost work ends at 15 and people sit
//!   together at home; or for three days after the time in which the year's food
//!   comes in nobody works and all are on the square.
//! - Hunters go to the Forest, fishers to the Shore, herders to the Pasture, like
//!   woodcutters: not in heavy rain.
//! - While the village builds or has a work to keep up, some of those whose own
//!   work can spare them go to the Site instead (`works::Crew`), in the same hours
//!   but not in heavy rain. Their minutes go to `works.labour` and are paid from
//!   the treasury like all work for the village, not as craft.
//! - On the day of a prayer, of thanks or of an offering, whoever takes part spends
//!   the last hour before sleep at the shrine of that god, or on the square while
//!   it has none; in heavy rain at home.
//! - An hour of work is 60 minutes x health/1000. Those who fill the common store
//!   add it to `household.farm_minutes` and to what their work goes into,
//!   `agriculture.labour_minutes` or `livings.minutes`; the others to
//!   `craft_minutes`.
//! - Three meals a day, a third of `daily_need(age)` each (age as of midnight),
//!   `Pantry -> Eaten`. A household whose pantry cannot cover the rest of the
//!   day's meals stretches it evenly over them, so that hunger follows the
//!   day's intake and not which meal ran out. Of a short meal everyone first
//!   gets the same share of their need, up to 60 %, which does no lasting harm:
//!   a family whose workers starve loses its children too. What is left feeds
//!   the children under 14 up to their full need, and then the rest.
//! - A meal short by a share `m` moves hunger up towards `1200 x m` (at most
//!   1000), by 40 a day x `m`: 25 days of nothing take 0 to 1000 and half
//!   rations settle near 600. Above that level it falls by 13 % of the gap a
//!   meal, so full meals clear it in about a week. Above 500 health falls (at
//!   1000, about 0 after 30 more days); below 300 it recovers, +8 a day,
//!   towards a ceiling that sinks slowly after age 50. Both change at meals.
//! - Events with hysteresis: `WentHungry` at hunger 350, `HungerEnded` under 100,
//!   `Weakened` at health 450, `Regained` over 600; the open one is stored in
//!   `hungry` / `weak`. Causes: hungry from `household.short`, else what
//!   `economy::why_hungry` says; weak from a fever and `hungry` (if neither,
//!   `origin`: age);
//!   both also from what came in since those and still left the store short.
//!   `HungerEnded` cites the `HouseholdFed`, or the move to another household,
//!   that came since; `Regained` the `HungerEnded` (or else the `HouseholdFed`);
//!   both then their opening. After a fever `Regained` cites the `Recovered` too.

use std::collections::BTreeMap;

use crate::clock::{DAY, Date, HOUR, Tick};
use crate::customs::{CustomKind, Form};
use crate::events::EventKind;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::Food;
use crate::people::{Activity, MAX, Occupation, Person, Place, daily_need};
use crate::systems::works::{self, Crew};
use crate::systems::{System, economy, faith, livings};
use crate::world::{FieldStage, World};

/// Local hours at which the three meals are eaten.
const MEAL_HOURS: [i64; 3] = [6, 12, 18];
/// Local hour at which sleep starts.
const BEDTIME_HOUR: i64 = 21;
/// Local hour at which sleep ends.
const WAKE_HOUR: i64 = 5;
/// Every this many days, the last one is a day of rest.
const DAYS_PER_WEEK: i64 = 7;
/// Local hour, after all work, that people spend with a god on its days.
const PRAYER_HOUR: i64 = 20;
/// By custom: hours of rest in the heat, the hour at which work ends in the frost,
/// and the days of the feast.
const MIDDAY_HOURS: std::ops::Range<i64> = 13..15;
const HEARTH_HOUR: i64 = 15;
const FEAST_DAYS: i64 = 3;
/// Running mean of the temperature from which people rest at midday, degrees C.
const HOT_C: f64 = 24.0;
/// Rain above this (micrometres per hour) keeps people at home.
const HEAVY_RAIN_UM_H: i64 = 4_000;
/// Minutes of work in an hour at full health.
const MINUTES_PER_HOUR: i64 = 60;
/// Youngest age that is not fed first.
const ADULT_AGE: i32 = 14;

/// Share of their need everyone gets before children are preferred. Keeps
/// hunger just under `HARMFUL_HUNGER`.
const SUBSISTENCE_PERMILLE: i64 = 600;

/// Hunger points per day of eating nothing.
const HUNGER_PER_DAY: i64 = 40;
/// Hunger level a permanent shortfall of everything would lead to.
const HUNGER_TARGET_SPAN: i64 = 1_200;
/// Share of the gap to the target that a meal closes on the way down, per mille.
const HUNGER_RELIEF_PERMILLE: i32 = 130;
/// Health falls above this hunger.
const HARMFUL_HUNGER: i32 = 500;
/// Health points lost per meal at hunger 1000.
const HEALTH_LOSS_PER_MEAL: i32 = 9;
/// Health recovers below this hunger.
const RECOVERY_HUNGER: i32 = 300;
/// Health points regained per day.
const HEALTH_GAIN_PER_DAY: i64 = 8;
/// Age from which the health ceiling sinks.
const AGEING_AGE: i32 = 50;
/// Health points the ceiling loses per year of age past `AGEING_AGE`.
const CEILING_LOSS_PER_YEAR: i32 = 6;
/// The ceiling never sinks below this. Must exceed `REGAINED_AT`.
const CEILING_FLOOR: i32 = 650;

pub(crate) const HUNGRY_AT: i32 = 350;
const FED_BELOW: i32 = 100;
const WEAK_AT: i32 = 450;
const REGAINED_AT: i32 = 600;

pub struct People;

impl System for People {
    const NAME: &'static str = "people";
    const PERIOD: Tick = HOUR;

    fn run(world: &mut World) {
        let hour = Hour::ending_at(world);
        for index in 0..world.households.len() {
            let household = &world.households[index];
            if !household.is_resident() {
                continue;
            }
            let id = household.id;
            let local = (hour.clock + 24 - i64::from(id.0 % 2)) % 24;
            if let Some(meal) = MEAL_HOURS.iter().position(|h| *h == local) {
                serve_meal(world, id, meal as i64, hour.midnight);
            }
            spend_hour(world, id, local, &hour);
        }
    }
}

/// What is the same for everybody during the hour being accounted for.
struct Hour {
    /// 0..=23, village time.
    clock: i64,
    day: i64,
    midnight: Tick,
    winter: bool,
    rest_day: bool,
    downpour: bool,
    stage: FieldStage,
    /// Who can be spared to build.
    crew: Crew,
    /// What custom makes of this hour besides.
    rest: Rest,
    /// Who goes to a god in this hour, and where.
    goers: BTreeMap<PersonId, Place>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rest {
    Usual,
    /// No work in the worst of the heat, some in the evening.
    Midday,
    /// Work ends early; then everybody sits at home together.
    Fireside,
    /// No work; everybody is on the square.
    Feast,
}

/// How people rest at present, if their custom has anything to say today.
fn rest(world: &World, day_of_year: i64) -> Rest {
    let in_store = world.homeland.profile().haul.closes;
    let mean_c = world.weather.mean_c;
    match world.customs.form(CustomKind::Rest) {
        Form::MiddayRest if mean_c >= HOT_C => Rest::Midday,
        Form::Fireside if mean_c < 0.0 => Rest::Fireside,
        Form::Feast if (in_store..in_store + FEAST_DAYS).contains(&day_of_year) => Rest::Feast,
        _ => Rest::Usual,
    }
}

impl Hour {
    fn ending_at(world: &World) -> Self {
        let start = world.tick - HOUR;
        let date = Date::at(start);
        let day = start.div_euclid(DAY);
        let clock = i64::from(date.hour);
        // A household may run an hour late.
        let goers = if (PRAYER_HOUR..=PRAYER_HOUR + 1).contains(&clock) {
            faith::goers(world, day * DAY)
        } else {
            BTreeMap::new()
        };
        Self {
            clock,
            goers,
            day,
            midnight: day * DAY,
            winter: matches!(date.month, 11 | 12 | 1 | 2),
            rest_day: day.rem_euclid(DAYS_PER_WEEK) == DAYS_PER_WEEK - 1,
            downpour: world.weather.rain_um_h > HEAVY_RAIN_UM_H,
            stage: world.agriculture.stage,
            crew: works::crew(world, date.month),
            rest: rest(world, i64::from(date.day_of_year())),
        }
    }
}

/// The `part`th (0..3) third of a daily amount; the three add up exactly.
fn third(daily: i64, part: i64) -> i64 {
    daily * (part + 1) / 3 - daily * part / 3
}

/// The share of `need` not covered by `got`, per mille, rounded up.
fn shortfall(need: i64, got: i64) -> i64 {
    if need == 0 {
        0
    } else {
        ((need - got) * 1000 + need - 1) / need
    }
}

/// What the children get of a meal of `got` grams.
fn children_get(got: i64, child_need: i64, need: i64) -> i64 {
    let base = need * SUBSISTENCE_PERMILLE / 1000;
    if got <= base {
        return got * child_need / need.max(1);
    }
    (child_need * SUBSISTENCE_PERMILLE / 1000 + got - base).min(child_need)
}

fn serve_meal(world: &mut World, home: HouseholdId, meal: i64, midnight: Tick) {
    let members = world.households[home.index()].members.len();
    // `rest` is what this and the day's later meals would take.
    let (mut child_need, mut adult_need, mut rest) = (0, 0, 0);
    for slot in 0..members {
        let person = world.person(world.households[home.index()].members[slot]);
        let age = person.age(midnight);
        let daily = daily_need(age);
        let need = third(daily, meal);
        rest += daily - daily * meal / 3;
        if age < ADULT_AGE {
            child_need += need;
        } else {
            adult_need += need;
        }
    }
    let need = child_need + adult_need;
    let pantry = world.food.balance(Food::Pantry(home));
    let served = if pantry < rest {
        pantry * need / rest
    } else {
        need
    };
    let got = world.food.transfer(Food::Pantry(home), Food::Eaten, served);
    let child_got = children_get(got, child_need, need);
    let child_missed = shortfall(child_need, child_got);
    let adult_missed = shortfall(adult_need, got - child_got);

    for slot in 0..members {
        let id = world.households[home.index()].members[slot];
        let person = &mut world.people[id.index()];
        let age = person.age(midnight);
        let missed = if age < ADULT_AGE {
            child_missed
        } else {
            adult_missed
        };
        person.hunger = next_hunger(person.hunger, missed, meal);
        person.health = next_health(person.health, person.hunger, age, meal);
        note_changes(world, id);
    }
}

/// A day of people on the road, its three meals taken from `pack` grams that have
/// to last `days_left` days, as at home: the same share for all up to what does no
/// lasting harm, then children first. Returns what they ate.
pub(crate) fn travel_day(
    people: &mut [&mut Person],
    pack: i64,
    days_left: i64,
    midnight: Tick,
) -> i64 {
    let daily = |p: &Person| daily_need(p.age(midnight));
    let need: i64 = people.iter().map(|p| daily(p)).sum();
    let ration = need.min(pack / days_left.max(1));
    let mut eaten = 0;
    for meal in 0..MEAL_HOURS.len() as i64 {
        let (mut child_need, mut adult_need) = (0, 0);
        for p in people.iter() {
            if p.age(midnight) < ADULT_AGE {
                child_need += third(daily(p), meal);
            } else {
                adult_need += third(daily(p), meal);
            }
        }
        let need = child_need + adult_need;
        let got = third(ration, meal).min(need);
        let child_got = children_get(got, child_need, need);
        let child_missed = shortfall(child_need, child_got);
        let adult_missed = shortfall(adult_need, got - child_got);
        for p in people.iter_mut() {
            let age = p.age(midnight);
            let missed = if age < ADULT_AGE {
                child_missed
            } else {
                adult_missed
            };
            p.hunger = next_hunger(p.hunger, missed, meal);
            p.health = next_health(p.health, p.hunger, age, meal);
        }
        eaten += got;
    }
    eaten
}

fn next_hunger(hunger: i32, missed_permille: i64, meal: i64) -> i32 {
    let target = (HUNGER_TARGET_SPAN * missed_permille / 1000).min(i64::from(MAX)) as i32;
    if hunger < target {
        let rise = (third(HUNGER_PER_DAY, meal) * missed_permille + 999) / 1000;
        (hunger + rise as i32).min(target)
    } else {
        let gap = hunger - target;
        hunger - (gap * HUNGER_RELIEF_PERMILLE + 999) / 1000
    }
}

fn health_ceiling(age: i32) -> i32 {
    let lost = (age - AGEING_AGE).max(0) * CEILING_LOSS_PER_YEAR;
    (MAX - lost).max(CEILING_FLOOR)
}

fn next_health(health: i32, hunger: i32, age: i32, meal: i64) -> i32 {
    let ceiling = health_ceiling(age);
    // Age wears down one point a day whatever is eaten.
    let health = if health > ceiling && meal == 0 {
        health - 1
    } else {
        health
    };
    if hunger > HARMFUL_HUNGER {
        let span = MAX - HARMFUL_HUNGER;
        let loss = ((hunger - HARMFUL_HUNGER) * HEALTH_LOSS_PER_MEAL + span / 2) / span;
        (health - loss).max(0)
    } else if hunger < RECOVERY_HUNGER && health < ceiling {
        (health + third(HEALTH_GAIN_PER_DAY, meal) as i32).min(ceiling)
    } else {
        health
    }
}

/// Open or close this person's `WentHungry` and `Weakened`. Hunger comes first
/// so that a weakness in the same hour can cite it.
fn note_changes(world: &mut World, id: PersonId) {
    let person = world.person(id);
    let (hunger, health) = (person.hunger, person.health);

    match person.hungry {
        None if hunger >= HUNGRY_AT => {
            let causes = match world.household(person.household).short {
                Some(short) => {
                    let mut causes = vec![short];
                    causes.extend(economy::meagre_since(world, short));
                    causes
                }
                None => economy::why_hungry(world, person.household),
            };
            let event = world.emit_person(EventKind::WentHungry, &causes, id);
            world.people[id.index()].hungry = Some(event);
        }
        Some(opened) if hunger < FED_BELOW => {
            let mut causes = ended_by(world, id, opened, |k| {
                matches!(
                    k,
                    EventKind::HouseholdFed | EventKind::TakenIn | EventKind::Married
                )
            });
            causes.push(opened);
            world.emit_person(EventKind::HungerEnded, &causes, id);
            world.people[id.index()].hungry = None;
        }
        _ => {}
    }

    let person = world.person(id);
    match person.weak {
        None if health <= WEAK_AT => {
            let ill = world.powers.illness(id).map(|i| i.event);
            let home = world.household(person.household);
            let mut burnt = world.works.burnt.iter();
            let burnt = burnt.find(|b| Some(b.plot) == home.plot).map(|b| b.event);
            let mut causes: Vec<EventId> = ill.into_iter().chain(burnt).collect();
            if causes.is_empty() || person.hungry.is_some() {
                let cause = person.hungry.unwrap_or(person.origin);
                causes.push(cause);
                causes.extend(economy::meagre_since(world, cause));
            }
            let event = world.emit_person(EventKind::Weakened, &causes, id);
            world.people[id.index()].weak = Some(event);
        }
        Some(opened) if health > REGAINED_AT => {
            let mut causes = ended_by(world, id, opened, |k| *k == EventKind::HungerEnded);
            if causes.is_empty() {
                causes = ended_by(world, id, opened, |k| *k == EventKind::HouseholdFed);
            }
            causes.extend(ended_by(world, id, opened, |k| *k == EventKind::Recovered));
            causes.push(opened);
            world.emit_person(EventKind::Regained, &causes, id);
            world.people[id.index()].weak = None;
        }
        _ => {}
    }
}

/// The latest event of this kind in someone's life since `opened`, if any.
fn ended_by(
    world: &World,
    id: PersonId,
    opened: EventId,
    kind: fn(&EventKind) -> bool,
) -> Vec<EventId> {
    economy::since(world, id, opened)
        .find(|e| kind(&e.kind))
        .map(|e| e.id)
        .into_iter()
        .collect()
}

fn spend_hour(world: &mut World, home: HouseholdId, local: i64, hour: &Hour) {
    // `away` is for the common store too, but not on the fields.
    let (mut farm, mut away, mut craft, mut built) = (0, 0, 0, 0);
    let household = &mut world.households[home.index()];
    for id in &household.members {
        let person = &mut world.people[id.index()];
        let (place, activity) = routine(
            person.occupation,
            hour.crew.takes(*id, person.occupation, hour.day),
            person.weak.is_some() || world.powers.illness(*id).is_some(),
            local,
            // Half the village goes out while the other half stays in.
            (i64::from(id.0) + hour.day) % 2 == 0,
            hour,
        );
        person.place = place;
        person.activity = activity;
        let idle = local == PRAYER_HOUR && activity != Activity::Working;
        if idle
            && person.weak.is_none()
            && world.powers.illness(*id).is_none()
            && let Some(there) = hour.goers.get(id)
        {
            person.activity = Activity::Praying;
            person.place = if hour.downpour { Place::Home } else { *there };
        }
        if activity == Activity::Working {
            let minutes = MINUTES_PER_HOUR * i64::from(person.health) / i64::from(MAX);
            match person.occupation {
                _ if place == Place::Site => built += minutes,
                Occupation::Farmer => farm += minutes,
                Occupation::Hunter | Occupation::Fisher | Occupation::Herder => {
                    livings::note_work(&mut world.livings, person.occupation, minutes);
                    away += minutes;
                }
                _ => craft += minutes,
            }
        }
    }
    // Who builds for the village is paid by the village.
    household.farm_minutes += farm + away + built;
    household.craft_minutes += craft;
    world.agriculture.labour_minutes += farm;
    world.works.labour += built;
}

fn routine(
    occupation: Occupation,
    builds: bool,
    weak: bool,
    local: i64,
    goes_out: bool,
    hour: &Hour,
) -> (Place, Activity) {
    if !(WAKE_HOUR..BEDTIME_HOUR).contains(&local) {
        return (Place::Home, Activity::Sleeping);
    }
    if MEAL_HOURS.contains(&local) {
        return (Place::Home, Activity::Eating);
    }
    if weak || local == WAKE_HOUR {
        return (Place::Home, Activity::Resting);
    }
    if let Some(workplace) = workplace(occupation, local, hour) {
        let workplace = if builds { Place::Site } else { workplace };
        let exposed = match occupation {
            _ if builds => true,
            Occupation::Farmer => hour.stage != FieldStage::Harvesting,
            Occupation::Woodcutter
            | Occupation::Hunter
            | Occupation::Fisher
            | Occupation::Herder => true,
            _ => false,
        };
        return if hour.downpour && exposed {
            (Place::Home, Activity::Resting)
        } else {
            (workplace, Activity::Working)
        };
    }
    let out = !hour.downpour && (goes_out || hour.rest == Rest::Feast);
    let by_the_fire = hour.rest == Rest::Fireside && local >= HEARTH_HOUR;
    let midday = hour.rest == Rest::Midday && MIDDAY_HOURS.contains(&local);
    match (occupation, out) {
        (Occupation::Child, _) if by_the_fire => (Place::Home, Activity::Playing),
        _ if by_the_fire => (Place::Home, Activity::Socialising),
        _ if midday => (Place::Home, Activity::Resting),
        (Occupation::Child, true) => (Place::Square, Activity::Playing),
        (Occupation::Child, false) => (Place::Home, Activity::Playing),
        (_, true) => (Place::Square, Activity::Socialising),
        (_, false) => (Place::Home, Activity::Resting),
    }
}

/// Where this occupation is due to work in this hour, if anywhere.
fn workplace(occupation: Occupation, local: i64, hour: &Hour) -> Option<Place> {
    let (start, end) = if hour.winter { (8, 16) } else { (7, 18) };
    let at_work = match hour.rest {
        Rest::Usual => (start..end).contains(&local),
        Rest::Midday => (start..end + 2).contains(&local) && !MIDDAY_HOURS.contains(&local),
        Rest::Fireside => (start..end.min(HEARTH_HOUR)).contains(&local),
        Rest::Feast => false,
    };
    if !at_work {
        return None;
    }
    let busy_fields = matches!(hour.stage, FieldStage::Sowing | FieldStage::Harvesting);
    if hour.rest_day && !(occupation == Occupation::Farmer && busy_fields) {
        return None;
    }
    match occupation {
        Occupation::Farmer => Some(Place::Fields),
        Occupation::Woodcutter | Occupation::Hunter => Some(Place::Forest),
        Occupation::Fisher => Some(Place::Shore),
        Occupation::Herder => Some(Place::Pasture),
        Occupation::Crafter => Some(Place::Workshop),
        Occupation::Child | Occupation::Elder => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{MONTH, YEAR};
    use crate::customs::Tradition;
    use crate::valley::Valley;

    fn village() -> World {
        World::found(5, &Valley::generate(5), Tradition::Living)
    }

    fn set_pantry(world: &mut World, home: HouseholdId, grams: i64) {
        let pantry = Food::Pantry(home);
        world.food.transfer(pantry, Food::Exported, i64::MAX);
        world.food.transfer(Food::Founding, pantry, grams);
    }

    /// Live one day, each pantry holding `permille` of the household's need.
    fn live_day(world: &mut World, permille: i64) {
        for i in 0..world.households.len() {
            let home = world.households[i].id;
            let grams = world.household_need(home) * permille / 1000;
            set_pantry(world, home, grams);
        }
        for _ in 0..24 {
            world.tick += HOUR;
            People::run(world);
        }
    }

    fn everyone_is_thirty(world: &mut World) {
        for person in &mut world.people {
            person.born = -30 * YEAR;
            person.occupation = Occupation::Crafter;
        }
    }

    fn count(world: &World, kind: &EventKind) -> usize {
        world.events.iter().filter(|e| e.kind == *kind).count()
    }

    #[test]
    fn a_day_on_the_road_is_like_a_day_at_home_with_the_same_food() {
        for permille in [0, 400, 700, 1000] {
            let mut world = village();
            world.tick = DAY;
            let home = world.households[0].id;
            let members = world.household(home).members.clone();
            let mut away: Vec<Person> = members.iter().map(|p| world.person(*p).clone()).collect();
            let need = world.household_need(home);
            let pack = need * permille / 1000 * 4;
            let mut people: Vec<&mut Person> = away.iter_mut().collect();
            let eaten = travel_day(&mut people, pack, 4, world.tick);
            assert!((eaten - pack / 4).abs() <= 3, "{eaten} g of {pack}");
            live_day(&mut world, permille);
            for (p, id) in away.iter().zip(members) {
                let at_home = world.person(id);
                assert!((p.hunger - at_home.hunger).abs() <= 3, "{permille}");
                assert!((p.health - at_home.health).abs() <= 3, "{permille}");
            }
        }
    }

    #[test]
    fn a_fed_year_keeps_everyone_well_and_eats_exactly_the_need() {
        let mut world = village();
        let mut needed = 0;
        for _ in 0..YEAR / DAY {
            needed += world.daily_need();
            live_day(&mut world, 1000);
        }
        assert_eq!(world.food.volume(Food::Eaten), needed);
        assert_eq!(world.food.error(), 0);
        for p in &world.people {
            assert_eq!(p.hunger, 0, "{}", p.id);
            let ceiling = health_ceiling(p.age(world.tick));
            assert!(p.health >= ceiling - 10, "{} health {}", p.id, p.health);
        }
        assert_eq!(count(&world, &EventKind::WentHungry), 0);
    }

    #[test]
    fn starvation_runs_its_course_and_recovery_closes_what_it_opened() {
        let mut world = village();
        everyone_is_thirty(&mut world);
        let (mut starving_on, mut spent_on) = (None, None);
        for day in 1..=80 {
            live_day(&mut world, 0);
            let p = &world.people[0];
            if p.hunger == MAX {
                starving_on.get_or_insert(day);
            }
            if p.health == 0 {
                spent_on.get_or_insert(day);
            }
        }
        let (starving_on, spent_on) = (starving_on.unwrap(), spent_on.unwrap());
        assert!((24..=26).contains(&starving_on), "day {starving_on}");
        let later = spent_on - starving_on;
        assert!((27..=33).contains(&later), "{later} days later");

        let people = world.residents.len();
        assert_eq!(count(&world, &EventKind::WentHungry), people);
        assert_eq!(count(&world, &EventKind::Weakened), people);
        for p in &world.people {
            let hungry = world.events.get(p.hungry.unwrap()).unwrap();
            assert_eq!(hungry.causes, [world.economy.store_event]);
            let weak = world.events.get(p.weak.unwrap()).unwrap();
            assert_eq!(weak.causes, [p.hungry.unwrap()]);
        }
        let opened = (world.people[0].hungry.unwrap(), world.people[0].weak);

        for _ in 0..5 * MONTH / DAY {
            live_day(&mut world, 1000);
        }
        assert_eq!(count(&world, &EventKind::HungerEnded), people);
        assert_eq!(count(&world, &EventKind::Regained), people);
        for e in world.events.iter() {
            if e.kind == EventKind::HungerEnded && e.people == [PersonId(0)] {
                assert_eq!(e.causes, [opened.0]);
            }
            if e.kind == EventKind::Regained && e.people == [PersonId(0)] {
                let ended = world.events.get(e.causes[0]).unwrap();
                assert_eq!(ended.kind, EventKind::HungerEnded);
                assert_eq!(e.causes[1..], [opened.1.unwrap()]);
            }
        }
        assert!(world.people.iter().all(|p| p.hungry.is_none()));
        assert_eq!(world.food.error(), 0);
    }

    #[test]
    fn half_rations_settle_near_six_hundred() {
        let mut world = village();
        everyone_is_thirty(&mut world);
        for _ in 0..90 {
            live_day(&mut world, 500);
        }
        for p in &world.people {
            assert!((570..=630).contains(&p.hunger), "{}", p.hunger);
        }
    }

    #[test]
    fn children_are_fed_first() {
        let mut world = village();
        // Beyond the 600 that everyone gets.
        for _ in 0..30 {
            live_day(&mut world, 800);
        }
        let mixed = world.households.iter().find(|h| {
            let ages = h.members.iter().map(|m| world.person(*m).age(0));
            ages.clone().any(|a| a < 13) && ages.clone().any(|a| a >= ADULT_AGE)
        });
        for m in &mixed.unwrap().members {
            let p = world.person(*m);
            if p.age(world.tick) < ADULT_AGE {
                assert!(p.hunger < FED_BELOW, "child at {}", p.hunger);
            } else {
                assert!(p.hunger > HUNGRY_AT, "adult at {}", p.hunger);
            }
        }
    }

    #[test]
    fn a_summer_working_day_is_about_ten_hours() {
        let mut world = village();
        world.tick = 6 * MONTH;
        world.agriculture.labour_minutes = 0;
        let farmers = world.workers(Occupation::Farmer) as i64;
        world.people.iter_mut().for_each(|p| p.health = MAX);
        // Day 180 is not a rest day.
        live_day(&mut world, 1000);
        let each = world.agriculture.labour_minutes / farmers;
        assert!((550..=600).contains(&each), "{each} minutes");
        let by_house: i64 = world.households.iter().map(|h| h.farm_minutes).sum();
        assert_eq!(by_house, world.agriculture.labour_minutes);
    }
}
