//! Migration: leave or arrive based on food and work stress.
//!
//! Calls `world.depart`, `come_back`, `newcomers`. Runs monthly, households in
//! id order. An adult is 18 or older; a child is under 14.
//! - Leaving. A household with `short` open and `short_days` >= 20 leaves with a
//!   probability rising with `short_days`, hungry members and how low the granary
//!   is (4 % a month at first, 35 % at worst): `LeaveReason::Hunger`, causes
//!   `household.short` and up to two members' `hungry`.
//!   With `workless` open and `idle_days` >= 90: a single adult of 18-30 (no
//!   partner, no child at home) who lives with others goes alone (5 % a month),
//!   or else the whole household goes (2 %): `LeaveReason::NoWork`, cause
//!   `workless`. `weak` people cannot travel and stay behind, so travellers
//!   always include an adult who is not weak, and children are never left
//!   without an adult.
//! - Arriving. Only if nobody was `short` when the run began and the store band
//!   is Ample. Attraction from plenty: `days_of_food` beyond the next harvest
//!   (mid month 9) and price at or below base. From work: fewer than 1 farmer
//!   per 3.4 ha of `arable_ha`. Each pull is worth 1 household every 8 months, so
//!   1 every 4 months when both pull and none when neither does.
//! - A household that is `Away` (at most 15 years, with an adult, longest away
//!   first) makes up 60 % of arrivals while any are left. Otherwise `newcomers`,
//!   75 % couples with 0-3 children, the rest single adults.
//! - Causes of arriving: `Plenty` cites `economy.store_event` and
//!   `agriculture.last_harvest`; `Work` cites `agriculture.labour_lost` (if
//!   empty, `last_harvest`, and before the first harvest the founding, which
//!   fixed the arable land). A return also cites the household's own `Left`
//!   event.

use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::dice::Dice;
use crate::events::{ArriveReason, EventKind, LeaveReason};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::people::{HouseholdStatus, Occupation};
use crate::systems::System;
use crate::world::{BASE_PRICE, StoreBand, World};

/// Years of age.
const ADULT_AGE: i32 = 18;
const CHILD_UNDER_AGE: i32 = 14;
const LONE_LEAVER_MAX_AGE: i32 = 30;

/// Days short before a household thinks of leaving.
const HUNGER_AFTER_DAYS: i32 = 20;
/// Days short at which the length of the shortage counts in full.
const HUNGER_FULL_DAYS: i32 = 180;
/// Chance per month.
const HUNGER_LEAVE_MIN: f64 = 0.04;
const HUNGER_LEAVE_MAX: f64 = 0.35;
/// Shares of the way from the minimum to the maximum chance; they sum to 1.
const WEIGHT_DAYS: f64 = 0.4;
const WEIGHT_HUNGRY: f64 = 0.35;
const WEIGHT_GRANARY: f64 = 0.25;

/// Days of income below the cost of food before anybody leaves for work.
const IDLE_AFTER_DAYS: i32 = 90;
/// Chance per month.
const LONE_LEAVE: f64 = 0.05;
const IDLE_HOUSEHOLD_LEAVE: f64 = 0.02;

/// Day of the year (0-based) by which the next harvest is in: mid month 9.
const HARVEST_DAY: i64 = 8 * 30 + 15;
/// Land one farmer can look after, in tenths of a hectare.
const DECIHECTARES_PER_FARMER: i64 = 34;
/// Chance of one arriving household per month, for each of the two pulls.
const ARRIVE_PER_PULL: f64 = 0.125;
const RETURN_SHARE: f64 = 0.6;
const MAX_AWAY: Tick = 15 * YEAR;
const COUPLE_SHARE: f64 = 0.75;
const MAX_CHILDREN: usize = 3;
const MAX_HUNGRY_CAUSES: usize = 2;

pub struct Migration;

impl System for Migration {
    const NAME: &'static str = "migration";
    const PERIOD: Tick = MONTH;

    fn run(world: &mut World) {
        let mut dice = world.dice(Self::NAME);
        // Judged before anyone leaves: a village that was starving this month
        // draws nobody, even if the starving have just gone.
        let anyone_short = world.resident_households().any(|h| h.short.is_some());
        // Ids are taken first: a partial departure appends a household.
        let residents: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
        for home in residents {
            if !leave_hungry(world, home, &mut dice) {
                leave_idle(world, home, &mut dice);
            }
        }
        if !anyone_short {
            arrive(world, &mut dice);
        }
    }
}

// ---- leaving ----------------------------------------------------------------

fn leave_hungry(world: &mut World, home: HouseholdId, dice: &mut Dice) -> bool {
    let household = world.household(home);
    let Some(short) = household.short else {
        return false;
    };
    if household.short_days < HUNGER_AFTER_DAYS {
        return false;
    }
    let travellers = able(world, home);
    if !may_travel(world, home, &travellers) || !dice.chance(hunger_chance(world, home)) {
        return false;
    }
    let mut causes = vec![short];
    causes.extend(
        world
            .household(home)
            .members
            .iter()
            .filter_map(|p| world.person(*p).hungry)
            .take(MAX_HUNGRY_CAUSES),
    );
    world.depart(&travellers, LeaveReason::Hunger, &causes);
    true
}

fn hunger_chance(world: &World, home: HouseholdId) -> f64 {
    let household = world.household(home);
    let days = f64::from(household.short_days - HUNGER_AFTER_DAYS)
        / f64::from(HUNGER_FULL_DAYS - HUNGER_AFTER_DAYS);
    let hungry = household
        .members
        .iter()
        .filter(|p| world.person(**p).hungry.is_some())
        .count() as f64
        / household.members.len() as f64;
    let granary = match world.economy.store_band {
        StoreBand::Empty => 1.0,
        StoreBand::Low => 0.5,
        StoreBand::Ample => 0.0,
    };
    let severity =
        WEIGHT_DAYS * days.clamp(0.0, 1.0) + WEIGHT_HUNGRY * hungry + WEIGHT_GRANARY * granary;
    HUNGER_LEAVE_MIN + (HUNGER_LEAVE_MAX - HUNGER_LEAVE_MIN) * severity
}

fn leave_idle(world: &mut World, home: HouseholdId, dice: &mut Dice) {
    let household = world.household(home);
    let Some(workless) = household.workless else {
        return;
    };
    if household.idle_days < IDLE_AFTER_DAYS {
        return;
    }
    let lone: Vec<PersonId> = household
        .members
        .iter()
        .copied()
        .filter(|p| may_go_alone(world, home, *p))
        .collect();
    if !lone.is_empty() && dice.chance(LONE_LEAVE) {
        let goer = *dice.pick(&lone);
        world.depart(&[goer], LeaveReason::NoWork, &[workless]);
        return;
    }
    let travellers = able(world, home);
    if may_travel(world, home, &travellers) && dice.chance(IDLE_HOUSEHOLD_LEAVE) {
        world.depart(&travellers, LeaveReason::NoWork, &[workless]);
    }
}

/// Members fit for the road.
fn able(world: &World, home: HouseholdId) -> Vec<PersonId> {
    world
        .household(home)
        .members
        .iter()
        .copied()
        .filter(|p| world.person(*p).weak.is_none())
        .collect()
}

/// An adult goes along, and any child who stays still has one.
fn may_travel(world: &World, home: HouseholdId, leavers: &[PersonId]) -> bool {
    let age = |p: &PersonId| world.person(*p).age(world.tick);
    let stayers = || {
        world
            .household(home)
            .members
            .iter()
            .filter(|p| !leavers.contains(p))
    };
    leavers.iter().any(|p| age(p) >= ADULT_AGE)
        && (stayers().all(|p| age(p) >= CHILD_UNDER_AGE) || stayers().any(|p| age(p) >= ADULT_AGE))
}

fn may_go_alone(world: &World, home: HouseholdId, id: PersonId) -> bool {
    let person = world.person(id);
    let members = &world.household(home).members;
    let has_child_at_home = members.iter().any(|m| {
        let child = world.person(*m);
        child.age(world.tick) < CHILD_UNDER_AGE
            && (child.mother == Some(id) || child.father == Some(id))
    });
    members.len() > 1
        && (ADULT_AGE..=LONE_LEAVER_MAX_AGE).contains(&person.age(world.tick))
        && person.partner.is_none()
        && person.weak.is_none()
        && !has_child_at_home
        && may_travel(world, home, &[id])
}

// ---- arriving ---------------------------------------------------------------

fn arrive(world: &mut World, dice: &mut Dice) {
    if world.economy.store_band != StoreBand::Ample {
        return;
    }
    let plenty = plenty_pulls(world);
    let work = work_pulls(world);
    let pulls = u8::from(plenty) + u8::from(work);
    if !dice.chance(f64::from(pulls) * ARRIVE_PER_PULL) {
        return;
    }
    let reason = if plenty && (!work || dice.chance(0.5)) {
        ArriveReason::Plenty
    } else {
        ArriveReason::Work
    };
    let mut causes = arrival_causes(world, reason);
    let away = longest_away(world);
    if let Some((home, left)) = away.filter(|_| dice.chance(RETURN_SHARE)) {
        causes.push(left);
        // No free plot: they stay away.
        world.come_back(home, reason, &causes);
    } else {
        let couple = dice.chance(COUPLE_SHARE);
        let children = if couple {
            dice.below(MAX_CHILDREN + 1)
        } else {
            0
        };
        world.newcomers(couple, children, reason, &causes, dice);
    }
}

fn plenty_pulls(world: &World) -> bool {
    let today = world.tick.rem_euclid(YEAR) / DAY;
    let to_harvest = (HARVEST_DAY - today - 1).rem_euclid(YEAR / DAY) + 1;
    i64::from(world.economy.days_of_food) > to_harvest && world.economy.price <= BASE_PRICE
}

fn work_pulls(world: &World) -> bool {
    let farmers = world.workers(Occupation::Farmer) as i64;
    farmers * DECIHECTARES_PER_FARMER < i64::from(world.land.arable_ha) * 10
}

fn arrival_causes(world: &World, reason: ArriveReason) -> Vec<EventId> {
    let fields = &world.agriculture;
    match reason {
        ArriveReason::Plenty => std::iter::once(world.economy.store_event)
            .chain(fields.last_harvest)
            .collect(),
        ArriveReason::Work if !fields.labour_lost.is_empty() => fields.labour_lost.clone(),
        ArriveReason::Work => vec![fields.last_harvest.unwrap_or(EventId(0))],
    }
}

/// The household to ask home first, with the event of its leaving.
fn longest_away(world: &World) -> Option<(HouseholdId, EventId)> {
    let (_, home) = world
        .households
        .iter()
        .filter_map(|h| match h.status {
            HouseholdStatus::Away { since } if world.tick - since <= MAX_AWAY => {
                let grown = |p: &PersonId| world.person(*p).age(world.tick) >= ADULT_AGE;
                h.members.iter().any(grown).then_some((since, h.id))
            }
            _ => None,
        })
        .min()?;
    Some((home, left_event(world, home)?))
}

fn left_event(world: &World, home: HouseholdId) -> Option<EventId> {
    let member = *world.household(home).members.first()?;
    world
        .events
        .history(member)
        .iter()
        .rev()
        .copied()
        .find(|id| {
            world.events.get(*id).is_some_and(|e| {
                e.household == Some(home) && matches!(e.kind, EventKind::Left { .. })
            })
        })
}

// ---- tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Event;
    use crate::sim::Sim;
    use crate::valley::Valley;

    fn village(seed: u64) -> World {
        World::found(seed, &Valley::generate(seed))
    }

    /// One month passes and migration runs; checks what must hold after any run.
    /// Returns the events of the run.
    fn month(world: &mut World) -> Vec<Event> {
        world.tick += MONTH;
        let before = world.events.len();
        let weak: Vec<PersonId> = world
            .residents
            .iter()
            .copied()
            .filter(|p| world.person(*p).weak.is_some())
            .collect();
        Migration::run(world);
        assert_eq!(world.audit(), Vec::<String>::new());
        assert!(weak.iter().all(|p| world.person(*p).is_resident()));
        let age = |p: &PersonId| world.person(*p).age(world.tick);
        let accompanied = |people: &[PersonId]| {
            people.iter().all(|p| age(p) >= CHILD_UNDER_AGE)
                || people.iter().any(|p| age(p) >= ADULT_AGE)
        };
        let events: Vec<Event> = world.events.iter().skip(before).cloned().collect();
        for e in &events {
            assert!(accompanied(&e.people), "{:?} {:?}", e.kind, e.people);
        }
        for h in world.resident_households() {
            assert!(accompanied(&h.members), "{} left children alone", h.id);
        }
        events
    }

    fn starve(world: &mut World) {
        world.economy.store_band = StoreBand::Empty;
        world.economy.days_of_food = 0;
        world.economy.price = 6 * BASE_PRICE;
        let store = world.economy.store_event;
        let homes: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
        for home in homes {
            if world.household(home).short.is_none() {
                let kind = EventKind::HouseholdShort { permille: 500 };
                let short = world.emit_household(kind, &[store], home);
                world.households[home.index()].short = Some(short);
            }
            world.households[home.index()].short_days += 30;
            let short = world.households[home.index()].short.unwrap();
            for p in world.household(home).members.clone() {
                if world.person(p).hungry.is_none() {
                    let hungry = world.emit_person(EventKind::WentHungry, &[short], p);
                    world.people[p.index()].hungry = Some(hungry);
                }
            }
        }
    }

    fn feed(world: &mut World) {
        world.economy.store_band = StoreBand::Ample;
        world.economy.days_of_food = 500;
        world.economy.price = BASE_PRICE;
        for h in &mut world.households {
            h.short = None;
            h.short_days = 0;
            h.workless = None;
            h.idle_days = 0;
        }
        for p in &mut world.people {
            p.hungry = None;
            p.weak = None;
        }
    }

    fn is_left(e: &Event) -> bool {
        matches!(e.kind, EventKind::Left { .. })
    }

    /// Share of people gone after one and two years of famine, when every
    /// `weak_every`-th person cannot walk for the whole of it.
    fn famine(weak_every: Option<usize>) -> (f64, f64) {
        let (mut year, mut two_years) = (0.0, 0.0);
        for seed in 0..10 {
            let mut w = village(seed);
            let start = w.residents.len() as f64;
            if let Some(n) = weak_every {
                for p in (0..w.people.len()).step_by(n) {
                    let cause = [EventId(0)];
                    let weak = w.emit_person(EventKind::Weakened, &cause, PersonId(p as u32));
                    w.people[p].weak = Some(weak);
                }
            }
            for m in 1..=24 {
                starve(&mut w);
                for e in month(&mut w).iter().filter(|e| is_left(e)) {
                    assert_eq!(
                        e.kind,
                        EventKind::Left {
                            reason: LeaveReason::Hunger
                        }
                    );
                    let kind = |id: &EventId| w.events.get(*id).unwrap().kind.clone();
                    assert!(matches!(
                        kind(&e.causes[0]),
                        EventKind::HouseholdShort { .. }
                    ));
                    assert!(e.causes.len() <= 1 + MAX_HUNGRY_CAUSES);
                    assert!(
                        e.causes[1..]
                            .iter()
                            .all(|c| kind(c) == EventKind::WentHungry)
                    );
                }
                if m == 12 {
                    year += 1.0 - w.residents.len() as f64 / start;
                }
            }
            two_years += 1.0 - w.residents.len() as f64 / start;
        }
        (year / 10.0, two_years / 10.0)
    }

    #[test]
    fn a_long_famine_empties_the_village_with_reasons_and_causes() {
        let (year, two_years) = famine(None);
        println!("famine: {year:.2} gone after 1 year, {two_years:.2} after 2");
        assert!(year > 0.5 && two_years > 0.8, "{year} {two_years}");
        let (year, two_years) = famine(Some(8));
        println!("with 1 in 8 weak: {year:.2} gone after 1 year, {two_years:.2} after 2");
        assert!(year > 0.4 && two_years < 0.8, "{year} {two_years}");
    }

    #[test]
    fn the_first_month_of_hunger_takes_about_one_household_in_twenty() {
        let (mut left, mut asked) = (0, 0);
        for seed in 0..100 {
            let mut w = village(seed);
            w.economy.store_band = StoreBand::Ample;
            for n in 0..w.households.len() {
                let home = HouseholdId(n as u32);
                let kind = EventKind::HouseholdShort { permille: 800 };
                w.households[n].short = Some(w.emit_household(kind, &[EventId(0)], home));
                w.households[n].short_days = HUNGER_AFTER_DAYS;
                asked += 1;
            }
            left += month(&mut w).iter().filter(|e| is_left(e)).count();
        }
        let rate = left as f64 / asked as f64;
        println!("mild hunger: {rate:.3} of households a month");
        assert!((0.03..0.05).contains(&rate), "{rate}");
    }

    #[test]
    fn nobody_leaves_in_a_comfortable_year() {
        for seed in 0..10 {
            let mut sim = Sim::new(seed);
            sim.advance(YEAR);
            let mut w = sim.world().clone();
            feed(&mut w);
            for _ in 0..12 {
                assert!(!month(&mut w).iter().any(is_left));
            }
        }
    }

    #[test]
    fn the_idle_go_alone_more_often_than_as_households() {
        let (mut lone, mut whole) = (0, 0);
        for seed in 0..20 {
            let mut w = village(seed);
            // The founders have no grown, unmarried children; give them some.
            for p in &mut w.people {
                if p.occupation == Occupation::Child && p.id.0 % 3 == 0 {
                    p.born = -20 * YEAR;
                }
            }
            for n in 0..w.households.len() {
                let home = HouseholdId(n as u32);
                let workless = w.emit_household(EventKind::WorkScarce, &[EventId(0)], home);
                w.households[n].workless = Some(workless);
                w.households[n].idle_days = IDLE_AFTER_DAYS;
            }
            for _ in 0..12 {
                for e in month(&mut w).iter().filter(|e| is_left(e)) {
                    assert_eq!(
                        e.kind,
                        EventKind::Left {
                            reason: LeaveReason::NoWork
                        }
                    );
                    let cause = w.events.get(e.causes[0]).unwrap();
                    assert_eq!(cause.kind, EventKind::WorkScarce);
                    assert_eq!(e.causes.len(), 1);
                    let home = e.household.unwrap();
                    if home.index() >= 50 {
                        lone += 1;
                        assert_eq!(e.people.len(), 1);
                        let age = w.person(e.people[0]).age(w.tick);
                        assert!((ADULT_AGE..=LONE_LEAVER_MAX_AGE).contains(&age));
                    } else {
                        whole += 1;
                    }
                }
            }
        }
        println!("no work, 20 villages x 12 months: {lone} alone, {whole} households");
        assert!(lone > 0 && whole > 0);
    }

    #[test]
    fn plenty_brings_people_home() {
        let (mut returned, mut new) = (0, 0);
        for seed in 0..100 {
            let mut w = village(seed);
            for _ in 0..12 {
                starve(&mut w);
                month(&mut w);
            }
            feed(&mut w);
            for _ in 0..48 {
                let any_away = longest_away(&w).is_some();
                for e in month(&mut w) {
                    let home = e.household.unwrap();
                    match e.kind {
                        EventKind::Returned { .. } => {
                            returned += 1;
                            assert_eq!(w.household(home).members, e.people);
                            for p in &e.people {
                                let past: Vec<&EventKind> = w
                                    .events
                                    .history(*p)
                                    .iter()
                                    .map(|id| &w.events.get(*id).unwrap().kind)
                                    .collect();
                                let left = past
                                    .iter()
                                    .rposition(|k| matches!(k, EventKind::Left { .. }));
                                assert!(left.is_some_and(|i| i < past.len() - 1));
                            }
                            assert!(e.causes.iter().any(|c| is_left(w.events.get(*c).unwrap())));
                        }
                        EventKind::Arrived { .. } if any_away => new += 1,
                        _ => {}
                    }
                }
            }
        }
        let share = f64::from(returned) / f64::from(returned + new);
        println!(
            "returns: {returned} of {} arrivals ({share:.2})",
            returned + new
        );
        assert!((0.5..0.7).contains(&share), "{share}");
    }

    #[test]
    fn households_arrive_only_when_something_pulls() {
        let count = |days_of_food: i32, arable_ha: i32| {
            let mut arrivals = 0;
            for seed in 0..20 {
                let mut w = village(seed);
                w.land.arable_ha = arable_ha;
                feed(&mut w);
                w.economy.days_of_food = days_of_food;
                for _ in 0..48 {
                    for e in month(&mut w) {
                        assert!(matches!(e.kind, EventKind::Arrived { .. }));
                        assert!(!e.causes.is_empty());
                        arrivals += 1;
                    }
                }
            }
            f64::from(arrivals) / (20.0 * 48.0)
        };
        let (none, one, both) = (count(0, 1), count(500, 1), count(500, 2000));
        println!("arrivals a month: no pull {none:.3}, plenty {one:.3}, both {both:.3}");
        assert_eq!(none, 0.0);
        assert!((0.1..0.15).contains(&one), "{one}");
        assert!((0.22..0.28).contains(&both), "{both}");
    }

    #[test]
    fn one_short_household_or_a_thin_store_stops_arrivals() {
        let mut w = village(1);
        w.land.arable_ha = 2000;
        feed(&mut w);
        let kind = EventKind::HouseholdShort { permille: 800 };
        w.households[0].short = Some(w.emit_household(kind, &[EventId(0)], HouseholdId(0)));
        for _ in 0..48 {
            assert!(month(&mut w).is_empty());
        }
        w.households[0].short = None;
        w.economy.store_band = StoreBand::Low;
        for _ in 0..48 {
            assert!(month(&mut w).is_empty());
        }
    }
}
