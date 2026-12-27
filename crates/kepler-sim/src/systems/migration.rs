//! Migration: leave or arrive based on food and work stress.
//!
//! Calls `world.depart`, `come_back`, `newcomers`. Runs monthly, households in
//! id order. An adult is 18 or older; a child is under 14.
//! - Leaving. A household with `short` open and `short_days` >= 10 leaves with a
//!   probability rising with `short_days`, hungry members and how low the granary
//!   is (4 % a month at first, 35 % at worst): `LeaveReason::Hunger`, causes
//!   `household.short` and up to two members' `hungry`. Unless the store is Ample
//!   (then they are short of money), the probability shrinks as the store comes
//!   to last for those still here, to nothing at 85 % of the days to the harvest;
//!   households that went earlier in the same run count.
//!   With `workless` open, `idle_days` >= 90 and savings for less than a month: a
//!   single adult of 18-30 (no partner, no child at home) who lives with others
//!   goes alone (5 % a month), or else the whole household goes (2 %):
//!   `LeaveReason::NoWork`, causes `workless` and whatever has decided its
//!   livelihood since. `weak` and ill people cannot travel and stay behind, so
//!   travellers always include an adult who is neither, and children are never left
//!   without an adult.
//! - Where people have ties, a household that has cause to leave is four times as
//!   likely to when people it is close to went that month (`go_along`), and cites
//!   their `Left` too, and what named the tie.
//! - Who has been lived in goes or stays as they decided: whoever has made up their mind
//!   to go leaves first (`go_as_decided`), alone if they may, else with their house,
//!   `LeaveReason::OwnWill`. Where somebody decided to stay their house stays.
//! - Whoever dreads a god for a deed of the last year (`dread`) and has cause to leave
//!   is three times as likely to, and cites it. Those who might come, or come home,
//!   hear of it: the more people live in dread, the fewer do.
//! - Where roads lead to other lands, `crate::realm` lets more of the hungry go,
//!   to where they are better off (`driven_out`, `flee`).
//! - Arriving. Only if nobody was `short` when the run began and the store band
//!   is Ample. Attraction from plenty: `days_of_food` beyond the next harvest
//!   (mid month 9) and price at or below base, worth 1 household every 8 months.
//!   From work: 40 % a month times the share of `arable_ha` beyond 3.4 ha per
//!   farmer, the hands that other livings can use counting like land.
//! - An empty valley is settled again: while the fields lie fallow and the soil
//!   band is Good, 40 % a month that a household comes for the free land. Like the
//!   founders it brings food until a month past the harvest, and its seed.
//! - A household that is `Away` (at most 15 years, with an adult, longest away
//!   first) makes up 60 % of arrivals while any are left. Otherwise `newcomers`,
//!   75 % couples with 0-3 children, the rest single adults.
//! - Where people have ties, one household a month at most comes home to somebody it is
//!   close to (`come_home`), once the store is Ample again and nobody here lacks work.
//!   It asks for no plenty beyond that, and cites the tie too, the store, and if want of
//!   work drove it out the latest `WorkReturned` since, without which it does not come.
//!   Nobody comes back in the hour in which they left.
//! - By custom strangers are sent for (these chances rise, and the custom is
//!   among the causes) or turned away; those who left may always come back.
//! - Causes of arriving: `Plenty` cites `agriculture.last_harvest` (before the
//!   first one the founding stock) and, if the granary has recovered since,
//!   that; `Work` cites `agriculture.labour_lost` (if empty, `last_sowing`, which
//!   says how much land was worked, and before the first one the founding), in an
//!   empty valley also `hydrology.soil_event`. A return also cites the
//!   household's own `Left` event.

use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::customs::CustomKind;
use crate::dice::Dice;
use crate::events::{ArriveReason, EventKind, LeaveReason};
use crate::gods::{Feeling, God, Verdict};
use crate::homeland::Drinks;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Food, Money};
use crate::life::{self, Choice};
use crate::people::HouseholdStatus;
use crate::systems::System;
use crate::systems::agriculture::seed_reserve;
use crate::systems::economy::{horizon_days, livelihood_causes, main_haul};
use crate::systems::livings::room_for_hands;
use crate::ties::{self, TieKind};
use crate::world::{BASE_PRICE, FieldStage, RiverBand, SoilBand, StoreBand, World};

/// Years of age.
const ADULT_AGE: i32 = 18;
const CHILD_UNDER_AGE: i32 = 14;
const LONE_LEAVER_MAX_AGE: i32 = 30;

/// Days short before a household thinks of leaving.
const HUNGER_AFTER_DAYS: i32 = 10;
/// Days short at which the length of the shortage counts in full.
const HUNGER_FULL_DAYS: i32 = 180;
/// Chance per month.
const HUNGER_LEAVE_MIN: f64 = 0.04;
const HUNGER_LEAVE_MAX: f64 = 0.35;
/// Share of the days to the harvest the store must last for nobody to leave,
/// and the share at which they leave at the full rate.
const ENOUGH_SHARE: f64 = 0.85;
const HOPELESS_SHARE: f64 = 0.5;
/// Shares of the way from the minimum to the maximum chance; they sum to 1.
const WEIGHT_DAYS: f64 = 0.4;
const WEIGHT_HUNGRY: f64 = 0.35;
const WEIGHT_GRANARY: f64 = 0.25;

/// Chance per month that a hungry family sets out for a better land it knows.
const FLIGHT: f64 = 0.3;

/// Days of income below the cost of food before anybody leaves for work.
const IDLE_AFTER_DAYS: i32 = 90;
/// Chance per month.
const LONE_LEAVE: f64 = 0.05;
const IDLE_HOUSEHOLD_LEAVE: f64 = 0.02;

/// Chance per month of one household drawn by a full store.
const ARRIVE_FOR_PLENTY: f64 = 0.125;
/// The same for work, if all the land lay idle; in proportion if part does.
const ARRIVE_FOR_WORK: f64 = 0.4;
/// Food that settlers of an empty valley bring beyond the harvest day, days.
const PROVISIONS_SPARE_DAYS: i64 = 30;
const RETURN_SHARE: f64 = 0.6;
/// How much sooner than by itself a household goes when people it is close to go.
const GOES_ALONG: f64 = 4.0;
/// Chance per month that one household comes home to people it is close to.
const HOMECOMING: f64 = 0.35;
/// Fear of a god, permille, from which people would rather live elsewhere, for how long
/// after the deed that last raised it, and how much sooner they go if they must anyway.
const DREADS: i32 = 500;
const DREADS_FOR: Tick = YEAR;
const FLEES: f64 = 3.0;
const MAX_AWAY: Tick = 15 * YEAR;
const COUPLE_SHARE: f64 = 0.75;
const MAX_HUNGRY_CAUSES: usize = 2;

pub struct Migration;

impl System for Migration {
    const NAME: &'static str = "migration";
    const PERIOD: Tick = MONTH;

    fn run(world: &mut World) {
        let mut dice = world.dice(Self::NAME);
        go_as_decided(world);
        // Judged before anyone leaves: a village that was starving this month
        // draws nobody, even if the starving have just gone.
        let anyone_short = world.resident_households().any(|h| h.short.is_some());
        // Ids are taken first: a partial departure appends a household.
        let residents: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
        let mouths = world.daily_need();
        let before = world.events.len();
        for home in residents {
            if !leave_hungry(world, home, mouths, &mut dice) {
                leave_idle(world, home, &mut dice);
            }
        }
        go_along(world, before, mouths, &mut dice);
        if !anyone_short {
            arrive(world, &mut dice);
            come_home(world, &mut dice);
        }
    }
}

// ---- leaving ----------------------------------------------------------------

/// Who would leave if this person did: they alone, or those of their house who are fit
/// to. `None` if they cannot go.
pub(crate) fn leavers_with(world: &World, person: PersonId) -> Option<Vec<PersonId>> {
    let home = world.person(person).household;
    if may_go_alone(world, home, person) {
        return Some(vec![person]);
    }
    let travellers = able(world, home);
    let goes = travellers.contains(&person) && may_travel(world, home, &travellers);
    goes.then_some(travellers)
}

fn go_as_decided(world: &mut World) {
    for (person, because) in life::goes(world) {
        // Somebody of their house may have taken them along already.
        if !world.person(person).is_resident() {
            continue;
        }
        let Some(travellers) = leavers_with(world, person) else {
            continue;
        };
        world.depart(&travellers, LeaveReason::OwnWill, &[because]);
        if let Some(lives) = &mut world.lives {
            for gone in travellers {
                lives.drop_will(gone, |c| matches!(c, Choice::Go | Choice::LeadOut));
            }
        }
    }
}

fn leave_hungry(world: &mut World, home: HouseholdId, mouths: i64, dice: &mut Dice) -> bool {
    let household = world.household(home);
    let Some(short) = household.short else {
        return false;
    };
    if household.short_days < HUNGER_AFTER_DAYS {
        return false;
    }
    let travellers = able(world, home);
    let dread = dread(world, home);
    let chance = sooner(hunger_chance(world, home, mouths), dread);
    if !may_travel(world, home, &travellers)
        || !dice.chance(chance)
        || life::house_stays(world, home)
    {
        return false;
    }
    go_hungry(world, home, short, dread, &travellers);
    true
}

fn go_hungry(
    world: &mut World,
    home: HouseholdId,
    short: EventId,
    dread: Option<EventId>,
    travellers: &[PersonId],
) -> EventId {
    let mut causes = vec![short];
    causes.extend(
        world
            .household(home)
            .members
            .iter()
            .filter_map(|p| world.person(*p).hungry)
            .take(MAX_HUNGRY_CAUSES),
    );
    causes.extend(dread);
    world.depart(travellers, LeaveReason::Hunger, &causes)
}

/// Why this house would rather live elsewhere: what the god did that its most
/// frightened grown member fears it for, if they fear it more than they trust it and
/// the deed is still fresh. Dread that was only handed down drives nobody away.
fn dread(world: &World, home: HouseholdId) -> Option<EventId> {
    let gods = world.gods.as_ref()?;
    let members = world.household(home).members.iter();
    let grown = members.filter(|p| world.person(**p).age(world.tick) >= ADULT_AGE);
    let held = grown.flat_map(|p| God::ALL.map(|god| gods.faith(*p, god)));
    let afraid = held.flatten().filter_map(|faith| {
        let why = faith.why(Feeling::Fear);
        let deed = world.events.get(why.event)?;
        let blamed = matches!(
            deed.kind,
            EventKind::Credited {
                verdict: Verdict::Blame,
                ..
            }
        );
        let fresh = why.land == world.homeland && world.tick - deed.tick <= DREADS_FOR;
        let dreads = faith.fear >= DREADS && faith.fear > faith.trust;
        (blamed && fresh && dreads).then_some((faith.fear, why.event))
    });
    afraid.max().map(|(_, deed)| deed)
}

fn sooner(chance: f64, dread: Option<EventId>) -> f64 {
    match dread {
        Some(_) => (chance * FLEES).min(1.0),
        None => chance,
    }
}

/// Share of the households in which nobody dreads a god: who hears of the others
/// stays away.
fn at_peace(world: &World) -> f64 {
    if world.gods.is_none() {
        return 1.0;
    }
    let homes: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
    let calm = homes.iter().filter(|h| dread(world, **h).is_none()).count();
    calm as f64 / homes.len().max(1) as f64
}

/// Households that would go to a better land if they knew one: they have been
/// short for long, and somebody has gone hungry.
pub(crate) fn driven_out(world: &World) -> Vec<HouseholdId> {
    let homes = world.resident_households().filter(|h| {
        h.short.is_some()
            && h.short_days >= HUNGER_AFTER_DAYS
            && h.members.iter().any(|p| world.person(*p).hungry.is_some())
            && may_travel(world, h.id, &able(world, h.id))
            && !life::house_stays(world, h.id)
    });
    homes.map(|h| h.id).collect()
}

/// Chance per month that one of them goes. Where the store will not last, people
/// leave anyway (`hunger_chance`). Where it will, but not for the poor, they stay
/// as long as they know no better place, and a road shows them one.
pub(crate) fn flight_chance(world: &World) -> f64 {
    match world.economy.store_band {
        StoreBand::Ample => FLIGHT,
        _ => FLIGHT * (1.0 - hopelessness(world, world.daily_need())),
    }
}

/// One of them goes, without those too weak for the road. Returns who left, as
/// a household, and the event of it.
pub(crate) fn flee(world: &mut World, home: HouseholdId) -> Option<(HouseholdId, EventId)> {
    let short = world.household(home).short?;
    let travellers = able(world, home);
    let left = go_hungry(world, home, short, dread(world, home), &travellers);
    Some((world.person(travellers[0]).household, left))
}

/// How badly the store fails those still here, 0..=1: 0 once it would carry them
/// to the harvest. `mouths` is what the valley ate per day before this month's
/// departures; every household that goes leaves more for the rest.
fn hopelessness(world: &World, mouths: i64) -> f64 {
    if world.economy.store_band == StoreBand::Ample {
        // Short for want of money: others leaving does not help.
        return 1.0;
    }
    let days = i64::from(world.economy.days_of_food) * mouths / world.daily_need().max(1);
    let share = days as f64 / horizon_days(world) as f64;
    ((ENOUGH_SHARE - share) / (ENOUGH_SHARE - HOPELESS_SHARE)).clamp(0.0, 1.0)
}

fn hunger_chance(world: &World, home: HouseholdId, mouths: i64) -> f64 {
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
    let pressure = HUNGER_LEAVE_MIN + (HUNGER_LEAVE_MAX - HUNGER_LEAVE_MIN) * severity;
    pressure * hopelessness(world, mouths)
}

/// Money for more than a month of food.
fn has_savings(world: &World, home: HouseholdId) -> bool {
    let month = 30 * world.household_need(home) * world.economy.price / 1000;
    world.money.balance(Money::Purse(home)) > month
}

fn leave_idle(world: &mut World, home: HouseholdId, dice: &mut Dice) {
    let household = world.household(home);
    let Some(workless) = household.workless else {
        return;
    };
    if household.idle_days < IDLE_AFTER_DAYS || has_savings(world, home) {
        return;
    }
    let lone: Vec<PersonId> = household
        .members
        .iter()
        .copied()
        .filter(|p| may_go_alone(world, home, *p) && !life::stays(world, *p))
        .collect();
    let mut causes = vec![workless];
    // What has kept work from paying since then.
    causes.extend(
        livelihood_causes(world, home)
            .into_iter()
            .filter(|c| *c > workless),
    );
    let dread = dread(world, home);
    causes.extend(dread);
    if !lone.is_empty() && dice.chance(sooner(LONE_LEAVE, dread)) {
        let goer = ties::goer(world, &lone, *dice.pick(&lone));
        world.depart(&[goer], LeaveReason::NoWork, &causes);
        return;
    }
    let travellers = able(world, home);
    if may_travel(world, home, &travellers)
        && dice.chance(sooner(IDLE_HOUSEHOLD_LEAVE, dread))
        && !life::house_stays(world, home)
    {
        world.depart(&travellers, LeaveReason::NoWork, &causes);
    }
}

/// Households that go because people they are close to went this month (since event
/// number `before`). Only those who might have left by themselves: they are short of
/// food and the store will not last, or their work has not paid for long and their
/// savings are gone, and they go sooner than by themselves, not for certain: a
/// village that empties at once never knows a bare store. One follows each that left.
fn go_along(world: &mut World, before: usize, mouths: i64, dice: &mut Dice) {
    if world.ties.is_none() {
        return;
    }
    let left = world.events.iter().skip(before);
    let left = left.filter(|e| matches!(e.kind, EventKind::Left { .. }));
    let left: Vec<(EventId, Vec<PersonId>)> = left.map(|e| (e.id, e.people.clone())).collect();
    for (event, gone) in left {
        let homes = world.resident_households().filter_map(|h| {
            let hungry = h.short.filter(|_| h.short_days >= HUNGER_AFTER_DAYS);
            let hungry = hungry.map(|short| (short, hunger_chance(world, h.id, mouths)));
            let hungry = hungry.filter(|(_, chance)| *chance > 0.0);
            let idle = h
                .workless
                .filter(|_| h.idle_days >= IDLE_AFTER_DAYS && !has_savings(world, h.id));
            let (trouble, chance) = hungry.or(idle.map(|w| (w, IDLE_HOUSEHOLD_LEAVE)))?;
            let reason = match hungry {
                Some(_) => LeaveReason::Hunger,
                None => LeaveReason::NoWork,
            };
            let tie = ties::follows(world, h, &gone)?;
            let travellers = able(world, h.id);
            // What made them close without a name, such as a house built together, is
            // no reason to go.
            let named = (tie.kind != TieKind::Known).then_some(tie.why);
            let causes: Vec<EventId> = [trouble, event].into_iter().chain(named).collect();
            may_travel(world, h.id, &travellers)
                .then_some((tie, chance, reason, causes, travellers))
        });
        let closest = homes.max_by_key(|(tie, ..)| (tie.warmth, std::cmp::Reverse(tie.from)));
        if let Some((_, chance, reason, causes, travellers)) = closest
            && dice.chance((chance * GOES_ALONG).min(1.0))
        {
            world.depart(&travellers, reason, &causes);
        }
    }
}

/// Members fit for the road.
fn able(world: &World, home: HouseholdId) -> Vec<PersonId> {
    world
        .household(home)
        .members
        .iter()
        .copied()
        .filter(|p| is_fit(world, *p))
        .collect()
}

fn is_fit(world: &World, id: PersonId) -> bool {
    world.person(id).weak.is_none() && world.powers.illness(id).is_none()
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
        && is_fit(world, id)
        && !has_child_at_home
        && may_travel(world, home, &[id])
}

// ---- arriving ---------------------------------------------------------------

fn arrive(world: &mut World, dice: &mut Dice) {
    if world.residents.is_empty() {
        resettle(world, dice);
        return;
    }
    if world.economy.store_band != StoreBand::Ample {
        return;
    }
    let plenty = if plenty_pulls(world) {
        ARRIVE_FOR_PLENTY
    } else {
        0.0
    };
    let work = ARRIVE_FOR_WORK * idle_land(world);
    let pull = plenty + work;
    let welcome_percent = world.customs.welcome_percent();
    if !dice.chance(pull * welcome_percent as f64 / 100.0 * at_peace(world)) {
        return;
    }
    let reason = if dice.chance(plenty / pull) {
        ArriveReason::Plenty
    } else {
        ArriveReason::Work
    };
    let mut causes = arrival_causes(world, reason);
    if welcome_percent > 100 {
        causes.extend(world.customs.departure(CustomKind::Newcomers));
    }
    welcome(world, reason, causes, dice);
}

/// One of the households that went and still have somebody here they are close to:
/// they come back once what drove them out is over, whether or not the village has
/// so much that it draws strangers. The dearest first.
fn come_home(world: &mut World, dice: &mut Dice) {
    if world.ties.is_none() || world.economy.store_band != StoreBand::Ample {
        return;
    }
    // A village that cannot keep its own people busy has no room for more.
    if world.resident_households().any(|h| h.workless.is_some()) {
        return;
    }
    let homes = away(world).filter_map(|(_, home)| {
        let left = left_event(world, home)?;
        let (reason, work) = match world.events.get(left)?.kind {
            EventKind::Left {
                reason: LeaveReason::Hunger,
            } => (ArriveReason::Plenty, None),
            // Not before there is work again for somebody who had none.
            EventKind::Left {
                reason: LeaveReason::NoWork,
            } => {
                let since = world.events.iter().rev().take_while(|e| e.id > left);
                let mut since = since.filter(|e| e.kind == EventKind::WorkReturned);
                (ArriveReason::Work, Some(since.next()?.id))
            }
            _ => return None,
        };
        let tie = ties::calls_home(world, world.household(home))?;
        Some((tie, home, left, reason, work))
    });
    let dearest = homes.max_by_key(|(tie, home, ..)| (tie.warmth, std::cmp::Reverse(*home)));
    if let Some((tie, home, left, reason, work)) = dearest
        && dice.chance(HOMECOMING * at_peace(world))
    {
        // What was looked at: that the store is full, and for who found no work that
        // others here found some. Land that lies idle draws strangers, not them.
        let mut causes = arrival_causes(world, ArriveReason::Plenty);
        causes.extend(work);
        causes.extend([left, tie.why]);
        // No free plot: they stay away.
        world.come_back(home, reason, &causes);
    }
}

/// Nobody is left: the fields are free for whoever brings what the founders
/// brought, food until the harvest and seed. They come while the fields lie
/// fallow, and not to dry land.
fn resettle(world: &mut World, dice: &mut Dice) {
    let water = &world.hydrology;
    let (watered, water_event) = match world.homeland.profile().crop.drinks {
        Drinks::Soil => (water.soil_band == SoilBand::Good, water.soil_event),
        Drinks::River => (water.river_band != RiverBand::Low, water.river_event),
    };
    if world.agriculture.stage != FieldStage::Fallow || !watered || !dice.chance(ARRIVE_FOR_WORK) {
        return;
    }
    let mut causes = arrival_causes(world, ArriveReason::Work);
    causes.push(water_event);
    let Some(home) = welcome(world, ArriveReason::Work, causes, dice) else {
        return;
    };
    provision(world, &[home]);
}

/// The first to settle an empty valley bring food and seed.
fn provision(world: &mut World, homes: &[HouseholdId]) {
    let days = horizon_days(world) + PROVISIONS_SPARE_DAYS;
    for home in homes {
        let food = days * world.household_need(*home);
        world
            .food
            .transfer(Food::CarriedIn, Food::Pantry(*home), food);
    }
    let seed = seed_reserve(world);
    world.food.transfer(Food::CarriedIn, Food::Granary, seed);
}

/// Households sent by the player, as many as find a plot, whatever custom says of
/// strangers. A valley that stands empty they settle like anybody else.
pub(crate) fn send_settlers(world: &mut World, wanted: u32, command: EventId) {
    let mut dice = world.dice(&format!("settlers {}", world.unlived(command)));
    let deserted = world.residents.is_empty();
    let homes: Vec<HouseholdId> = (0..wanted)
        .map_while(|_| strangers(world, ArriveReason::Sent, &[command], &mut dice))
        .collect();
    if deserted && !homes.is_empty() {
        provision(world, &homes);
    }
    let came = EventKind::SettlersCame {
        households: homes.len() as i32,
        of: wanted as i32,
    };
    world.emit(came, &[command]);
}

/// Someone who left comes back, or strangers settle. `None` if there is no room,
/// or if those who live here turn strangers away.
fn welcome(
    world: &mut World,
    reason: ArriveReason,
    mut causes: Vec<EventId>,
    dice: &mut Dice,
) -> Option<HouseholdId> {
    let away = longest_away(world);
    if let Some((home, left)) = away.filter(|_| dice.chance(RETURN_SHARE)) {
        causes.push(left);
        // No free plot: they stay away.
        world.come_back(home, reason, &causes).then_some(home)
    } else if !world.residents.is_empty() && !world.customs.takes_strangers() {
        None
    } else {
        strangers(world, reason, &causes, dice)
    }
}

/// A household nobody here knows. `None` if there is no room.
fn strangers(
    world: &mut World,
    reason: ArriveReason,
    causes: &[EventId],
    dice: &mut Dice,
) -> Option<HouseholdId> {
    let couple = dice.chance(COUPLE_SHARE);
    let children = if couple {
        dice.below(world.homeland.profile().founding.newcomer_children + 1)
    } else {
        0
    };
    world.newcomers(couple, children, reason, causes, dice)
}

fn plenty_pulls(world: &World) -> bool {
    let today = world.tick.rem_euclid(YEAR) / DAY;
    let to_harvest =
        (world.homeland.profile().haul.expected - today - 1).rem_euclid(YEAR / DAY) + 1;
    i64::from(world.economy.days_of_food) > to_harvest && world.economy.price <= BASE_PRICE
}

/// Share of the arable land that has no farmer to look after it, 0..=1. Another
/// living counts as the land that its hands could look after instead.
fn idle_land(world: &World) -> f64 {
    let profile = world.homeland.profile();
    let livings = profile.livings.iter();
    let hands: f64 = livings.map(|l| room_for_hands(world, l)).sum();
    let feeds = |p: &&PersonId| world.person(**p).occupation.feeds();
    let workers = world.residents.iter().filter(feeds).count();
    let ha_per_farmer = profile.crop.ha_per_farmer.1;
    let worked = workers as f64 * ha_per_farmer;
    let land = world.arable_ha() + hands * ha_per_farmer;
    (1.0 - worked / land).clamp(0.0, 1.0)
}

fn arrival_causes(world: &World, reason: ArriveReason) -> Vec<EventId> {
    let fields = &world.agriculture;
    match reason {
        // Only an Ample store draws anyone, so its event is a recovery or the
        // founding. One older than the harvest no longer says why it is full.
        ArriveReason::Plenty => {
            let harvest = main_haul(world);
            let store = world.economy.store_event;
            let recovered = (store > harvest).then_some(store);
            recovered.into_iter().chain([harvest]).collect()
        }
        ArriveReason::Work => {
            // The ill still hold their land: only who is gone leaves it to others.
            let gone = |e: &&EventId| {
                let kind = world.events.get(**e).map(|e| &e.kind);
                !kind.is_some_and(|k| k.deed().is_some())
            };
            let lost: Vec<EventId> = fields.labour_lost.iter().filter(gone).copied().collect();
            if lost.is_empty() {
                vec![fields.last_sowing.unwrap_or(EventId(0))]
            } else {
                lost
            }
        }
        // The command is the whole reason, see `send_settlers`.
        ArriveReason::Sent => Vec::new(),
    }
}

/// The households that might still come back, and since when they have been gone.
fn away(world: &World) -> impl Iterator<Item = (Tick, HouseholdId)> {
    // Who has only just gone is not asked back at once. Worlds without ties do so, to
    // stay as they were.
    let latest = world.tick - Tick::from(world.ties.is_some());
    let gone = move |since: Tick| (world.tick - MAX_AWAY..=latest).contains(&since);
    world.households.iter().filter_map(move |h| match h.status {
        HouseholdStatus::Away { since } if gone(since) => {
            let grown = |p: &PersonId| world.person(*p).age(world.tick) >= ADULT_AGE;
            h.members.iter().any(grown).then_some((since, h.id))
        }
        _ => None,
    })
}

/// The household to ask home first, with the event of its leaving.
fn longest_away(world: &World) -> Option<(HouseholdId, EventId)> {
    let (_, home) = away(world).min()?;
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
                e.household == Some(home)
                    && matches!(
                        e.kind,
                        EventKind::Left { .. } | EventKind::TurnedAway { .. }
                    )
            })
        })
}

// ---- tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{Command, act};
    use crate::customs::Tradition;
    use crate::events::Event;
    use crate::gods::WithGods;
    use crate::homeland::Homeland;
    use crate::people::{MAX, Occupation};
    use crate::sim::Sim;
    use crate::ties::Bonds;
    use crate::valley::Valley;

    fn village(seed: u64) -> World {
        World::found(seed, &Valley::generate(seed), Tradition::Living)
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
    fn leaving_stops_once_the_store_would_carry_those_who_stay() {
        for seed in 0..10 {
            let mut w = village(seed);
            let start = w.daily_need();
            w.tick += MONTH;
            for _ in 0..36 {
                starve(&mut w);
                // A store that would carry half of the village to the harvest.
                let days = horizon_days(&w) * start / 2 / w.daily_need();
                w.economy.days_of_food = days as i32;
                Migration::run(&mut w);
            }
            let stayed = w.daily_need() as f64 / start as f64;
            println!("seed {seed}: {stayed:.2} stayed");
            assert!((0.45..0.75).contains(&stayed), "{stayed}");
        }
    }

    #[test]
    fn an_empty_valley_is_settled_again_with_food_and_seed() {
        let mut w = village(3);
        for id in w.residents.clone() {
            let origin = w.person(id).origin;
            w.death(id, crate::events::DeathReason::Misfortune, &[origin]);
        }
        w.food.transfer(Food::Granary, Food::Spoiled, i64::MAX);
        w.economy.store_band = StoreBand::Empty;
        while w.residents.is_empty() {
            month(&mut w);
            assert!(w.tick < 2 * YEAR, "nobody came");
        }
        let home = w.person(w.residents[0]).household;
        let days = w.food.balance(Food::Pantry(home)) / w.household_need(home);
        assert!(days >= horizon_days(&w), "{days} days");
        assert_eq!(w.food.balance(Food::Granary), seed_reserve(&w));
    }

    #[test]
    fn settlers_sent_to_an_empty_valley_bring_food_and_seed() {
        let mut w = village(3);
        for id in w.residents.clone() {
            let origin = w.person(id).origin;
            w.death(id, crate::events::DeathReason::Misfortune, &[origin]);
        }
        w.food.transfer(Food::Granary, Food::Spoiled, i64::MAX);
        let order = crate::commands::Command::Settlers { households: 3 };
        crate::commands::apply(&mut w, order);
        assert_eq!(w.resident_households().count(), 3);
        for home in w.resident_households() {
            let days = w.food.balance(Food::Pantry(home.id)) / w.household_need(home.id);
            assert!(days >= horizon_days(&w), "{days} days");
        }
        assert_eq!(w.food.balance(Food::Granary), seed_reserve(&w));
        assert_eq!(w.food.error(), 0);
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
                w.money
                    .transfer(Money::Purse(home), Money::Hinterland, i64::MAX);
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
        assert!((0.42..0.55).contains(&both), "{both}");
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

    /// Two houses of a village with ties, whose heads are kin, and the event that
    /// made them so.
    fn kin(seed: u64) -> (World, [HouseholdId; 2], EventId) {
        let mut w = village(seed);
        w.bind(Bonds::On);
        let homes = [HouseholdId(0), HouseholdId(9)];
        let [a, b] = homes.map(|h| w.household(h).members[0]);
        let why = w.emit_person(EventKind::Born, &[EventId(0)], a);
        let ties = w.ties.as_mut().expect("bound");
        for (from, to) in [(a, b), (b, a)] {
            ties.add(from, to, 600, why, 0);
            ties.name(from, to, TieKind::Kin, why, 0);
        }
        (w, homes, why)
    }

    #[test]
    fn who_is_close_to_somebody_here_comes_home_once_hunger_is_over() {
        for seed in 0..10 {
            let (mut w, [home, _], why) = kin(seed);
            // Nothing else draws anybody.
            w.land.arable_ha = 1;
            feed(&mut w);
            w.economy.days_of_food = 0;
            for gone in [home, HouseholdId(5)] {
                let members = w.household(gone).members.clone();
                w.depart(&members, LeaveReason::Hunger, &[EventId(0)]);
            }
            w.economy.store_band = StoreBand::Low;
            for _ in 0..12 {
                assert!(month(&mut w).is_empty());
            }
            w.economy.store_band = StoreBand::Ample;
            // Nor to where the neighbours are without work.
            let workless = w.emit_household(EventKind::WorkScarce, &[EventId(0)], HouseholdId(3));
            w.households[3].workless = Some(workless);
            for _ in 0..12 {
                assert!(month(&mut w).is_empty());
            }
            w.households[3].workless = None;
            let come: Vec<Event> = (0..48).flat_map(|_| month(&mut w)).collect();
            // The other house has nobody here and stays away.
            assert_eq!(come.len(), 1, "seed {seed}: {come:?}");
            assert_eq!(come[0].household, Some(home));
            assert!(matches!(come[0].kind, EventKind::Returned { .. }));
            let left = left_event(&w, HouseholdId(5)).expect("left");
            assert!(come[0].causes.contains(&why) && !come[0].causes.contains(&left));
            assert!(
                come[0]
                    .causes
                    .iter()
                    .any(|c| is_left(&w.events.get(*c).unwrap().clone()))
            );
        }
    }

    #[test]
    fn who_comes_home_to_work_cites_what_was_looked_at() {
        let (mut w, [home, _], why) = kin(1);
        w.land.arable_ha = 1;
        feed(&mut w);
        w.economy.days_of_food = 0;
        // Somebody died, whose land lies idle, and it was sown without them.
        let origin = [EventId(0)];
        let idle = w.emit_person(EventKind::Retired, &origin, PersonId(30));
        w.agriculture.labour_lost = vec![idle];
        w.agriculture.last_sowing = Some(idle);
        let members = w.household(home).members.clone();
        let left = w.depart(&members, LeaveReason::NoWork, &origin);
        w.agriculture.labour_lost = vec![idle];
        // Work that came before they went is none they could come back to.
        for _ in 0..48 {
            assert!(month(&mut w).is_empty());
        }
        let works = w.emit_household(EventKind::WorkReturned, &origin, HouseholdId(3));
        let come: Vec<Event> = (0..48).flat_map(|_| month(&mut w)).collect();
        let reason = ArriveReason::Work;
        let home = come
            .iter()
            .find(|e| e.kind == EventKind::Returned { reason });
        let causes = &home.expect("came home").causes;
        for cited in [works, left, why] {
            assert!(causes.contains(&cited), "{causes:?}");
        }
        assert!(!causes.contains(&idle), "{causes:?}");
    }

    #[test]
    fn nobody_is_asked_back_in_the_hour_in_which_they_left() {
        let (mut w, [home, _], _) = kin(1);
        let members = w.household(home).members.clone();
        w.depart(&members, LeaveReason::Hunger, &[EventId(0)]);
        assert_eq!(longest_away(&w), None);
        w.tick += 1;
        assert_eq!(longest_away(&w).map(|(h, _)| h), Some(home));
    }

    #[test]
    fn who_goes_along_goes_sooner_than_alone_but_not_for_certain() {
        let (mut w, [first, second], why) = kin(1);
        let members = w.household(first).members.clone();
        let before = w.events.len();
        let left = w.depart(&members, LeaveReason::NoWork, &[EventId(0)]);
        let workless = w.emit_household(EventKind::WorkScarce, &[EventId(0)], second);
        let home = &mut w.households[second.index()];
        (home.workless, home.idle_days) = (Some(workless), IDLE_AFTER_DAYS);
        let purse = Money::Purse(second);
        let all = w.money.balance(purse);
        w.money.transfer(purse, Money::Hinterland, all);
        let mut went = 0;
        for month in 0..1_000 {
            let mut w = w.clone();
            let mut dice = Dice::new(1, "along", month);
            let events = w.events.len();
            go_along(&mut w, before, 1, &mut dice);
            if let Some(e) = w.events.iter().nth(events) {
                assert_eq!(
                    (e.household, &e.causes[..]),
                    (Some(second), &[workless, left, why][..])
                );
                went += 1;
            }
        }
        let alone = (1_000.0 * IDLE_HOUSEHOLD_LEAVE) as i32;
        assert!((2 * alone..7 * alone).contains(&went), "{went} of 1000");
    }

    /// A village with gods where everybody has long been out of work. What one of the
    /// gods did last is blamed on it.
    fn idle_with_gods(seed: u64) -> (World, EventId) {
        let sim = Sim::found_among(Homeland::Valley, seed, Tradition::Living, WithGods::On);
        let mut w = sim.into_world();
        let homes: Vec<HouseholdId> = w.resident_households().map(|h| h.id).collect();
        for home in homes {
            let workless = w.emit_household(EventKind::WorkScarce, &[EventId(0)], home);
            let household = &mut w.households[home.index()];
            (household.workless, household.idle_days) = (Some(workless), 10 * IDLE_AFTER_DAYS);
            let purse = Money::Purse(home);
            let all = w.money.balance(purse);
            w.money.transfer(purse, Money::Treasury, all);
        }
        let deed = act(&mut w, God::You, Command::Rain { mm: 1 }, &[]);
        let blamed = w.credit(deed, God::You, Verdict::Blame, &[]);
        (w, blamed.expect("there are gods"))
    }

    fn all_dread(w: &mut World, why: EventId) {
        for p in w.residents.clone() {
            w.sway(p, God::You, Feeling::Trust, -MAX, why);
            w.sway(p, God::You, Feeling::Fear, MAX, why);
        }
    }

    #[test]
    fn who_dreads_a_god_goes_sooner_and_says_why() {
        let (mut calm, mut afraid) = (0, 0);
        for seed in 1..=20 {
            let (w, blamed) = idle_with_gods(seed);
            let gone = |mut w: World| -> Vec<Event> {
                let events = month(&mut w).into_iter();
                let left = |e: &Event| matches!(e.kind, EventKind::Left { .. });
                events.filter(left).collect()
            };
            calm += gone(w.clone()).len();
            let mut dreading = w;
            all_dread(&mut dreading, blamed);
            // An old deed drives nobody away any more.
            let mut later = dreading.clone();
            later.tick += DREADS_FOR;
            assert!(gone(later).iter().all(|e| !e.causes.contains(&blamed)));
            let gone = gone(dreading);
            assert!(gone.iter().all(|e| e.causes.contains(&blamed)));
            afraid += gone.len();
        }
        assert!(calm > 0 && afraid > 2 * calm, "{afraid} against {calm}");
    }

    #[test]
    fn strangers_stay_away_from_a_village_in_dread() {
        let (mut w, blamed) = idle_with_gods(1);
        assert_eq!(at_peace(&w), 1.0);
        let trusts = w.clone();
        all_dread(&mut w, blamed);
        assert_eq!(at_peace(&w), 0.0);
        // Who trusts a god more than they fear it does not dread it.
        let mut w = trusts;
        all_dread(&mut w, blamed);
        for p in w.residents.clone() {
            w.sway(p, God::You, Feeling::Trust, MAX, blamed);
        }
        assert_eq!(at_peace(&w), 1.0);
    }
}
