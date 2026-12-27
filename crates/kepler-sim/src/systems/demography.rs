//! Demography: deaths, coming of age, births, marriage, household care.
//!
//! Owns `occupation`, and calls `world.birth`, `death`, `marry`, `take_in`.
//! Runs monthly, in that order, people in id order.
//! - Deaths. Yearly background risk: 6 % in the first two years, 0.8 % to 14,
//!   0.6 % to 40, then doubling every 9 years. Multiplied by up to 12 as health
//!   falls from 500 to 1. Hunger that has cost health below 500 adds up to 25 % a
//!   month, with the square of the loss; health 0 is certain death. Reason:
//!   `Starvation` if health was 0 and `hungry`; `Weakness` if hunger made the
//!   difference (the same roll would have been survived at full health);
//!   `Fever` if somebody ill would have survived at full health; `OldAge` over 60;
//!   else `Misfortune`. Causes: `troubles()` for the first two, and for the first
//!   three the illness; `origin` for the last two.
//!   Works can lower the background risk of residents up to 60 years.
//! - People away age and die by the background risk only (`Away`, approximate).
//! - At 14 `CameOfAge`: usually a parent's trade, but Farmer if the fields went
//!   underworked last season (`sown_ha` under 80 % of `arable_ha`), and never
//!   Farmer if there is already more than 1 farmer per 2.2 ha. The same goes for
//!   the hands the homeland's other livings can use, underworked below half of
//!   them; the trades themselves are the homeland's. At 62 `Retired`.
//!   Causes: `origin`, plus `agriculture.last_sowing`, or the last season of the
//!   living, if that made one of its people of someone who would have become
//!   something else. Who has been lived in and was taken on takes up the trade they
//!   chose, at any age (`TradeTaken`), and cites who agreed to it.
//! - Births. Women 18-42 with a living, resident partner in the same household:
//!   about 1 in 50 a month at best, falling with age over 32, with hunger (from
//!   100, zero from 500) and with health under 500; none within 20 months of the
//!   last birth. Causes: `married` or, if none, `origin`.
//! - Marriage. Unattached residents 18-45 who are not ill, opposite sex, ages
//!   within 10 years, not siblings or parent and child, not of one household; less
//!   likely when the store is short or either is hungry. `marry` puts them in a new home; no free
//!   plot, no wedding. By custom they join his or her family's home instead,
//!   while it has room; where ways are living, that is also what they do when no
//!   plot is free. Causes: both `origin`s, and the tie that decided who (`ties`).
//!   Two of whom one was lived in and the other said yes marry nobody else, and soon.
//! - What only lowers the odds of a birth or a wedding (hunger, weakness, a
//!   thin store) is not a cause of the ones that happen all the same.
//! - Households left with nobody over 13, and lone elders over 70, are `take_in`-ed
//!   by the closest relatives in the valley who would not have more than 5 mouths
//!   per worker, else by the household with the fewest.
//!   Causes: the deaths or departures that left them alone (parents, partner,
//!   departed children, adults who died in that home); else `origin`.

use std::cmp::Reverse;

use crate::clock::{MONTH, Tick};
use crate::dice::Dice;
use crate::events::{DeathReason, EventKind};
use crate::homeland::Living;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Food, Money};
use crate::life;
use crate::people::{MAX, Occupation, Person, Sex, Status};
use crate::systems::{System, livings};
use crate::ties;
use crate::world::{FieldStage, StoreBand, World};

/// Yearly risk of death below `INFANT_UNTIL` years.
const INFANT_RISK: f64 = 0.06;
const INFANT_UNTIL: i32 = 2;
/// Yearly risk from `INFANT_UNTIL` to `ADULT_AGE`.
const CHILD_RISK: f64 = 0.008;
/// Yearly risk from `ADULT_AGE` to `AGEING_FROM`.
const ADULT_RISK: f64 = 0.006;
const AGEING_FROM: i32 = 40;
/// Years for the risk to double after `AGEING_FROM`.
const RISK_DOUBLING_YEARS: f64 = 9.0;
/// Health below which death gets likelier and births rarer (0..=1000).
pub(super) const FRAIL_HEALTH: i32 = 500;
/// Risk multiplier at health 1.
const FRAIL_MAX_FACTOR: f64 = 12.0;
/// Added monthly risk of someone starved to the point of health 0; it grows with
/// the square of the health lost below `FRAIL_HEALTH`.
const FAMINE_RISK: f64 = 0.25;
/// Deaths not owed to hunger are `OldAge` above this many years.
const OLD_AGE: i32 = 60;

/// Years at which a child takes up a trade.
const ADULT_AGE: i32 = 14;
const RETIREMENT_AGE: i32 = 62;
/// Chance of following a parent's trade when nothing else decides.
const PARENT_TRADE_CHANCE: f64 = 0.8;
/// Share of arable land under which the fields count as underworked.
const UNDERWORKED_SHARE: f64 = 0.8;
/// Share of the hands a living can use under which it counts as underworked.
const SHORT_HANDED_SHARE: f64 = 0.5;

/// Chance per month of a birth under the best conditions.
const BIRTH_CHANCE: f64 = 1.0 / 50.0;
/// Years, both inclusive.
const MOTHER_AGES: (i32, i32) = (18, 42);
/// Years after which the odds fall, reaching zero past `MOTHER_AGES.1`.
const FERTILITY_DECLINES_AFTER: i32 = 32;
/// Hunger (0..=1000) from which births get rarer, and at which they stop.
const BIRTH_HUNGER: (i32, i32) = (100, 500);
const BIRTH_SPACING: Tick = 20 * MONTH;

/// Years, both inclusive.
const MARRYING_AGES: (i32, i32) = (18, 45);
const MARRIAGE_AGE_GAP: i32 = 10;
/// Chance per month that an unattached woman with a match marries.
const WEDDING_CHANCE: f64 = 0.08;
/// The same for two who are promised to each other.
const PROMISED: f64 = 0.5;
/// Factors on both in bad times.
const SHORT_STORE_FACTOR: f64 = 0.4;
const HUNGRY_FACTOR: f64 = 0.3;

/// Most people in a house that takes in a couple for want of a plot.
const CROWDED_ROOF: usize = 8;

/// A household of one above this many years is taken in.
const LONE_ELDER_AGE: i32 = 70;
/// Mouths per 100 workers beyond which kin cannot take in more.
const FULL_HOUSE: usize = 500;
/// Most causes cited for a take-in; the latest are kept.
const MAX_TAKE_IN_CAUSES: usize = 6;

pub struct Demography;

impl System for Demography {
    const NAME: &'static str = "demography";
    const PERIOD: Tick = MONTH;

    fn run(world: &mut World) {
        let mut dice = world.dice(Self::NAME);
        deaths(world, &mut dice);
        working_life(world, &mut dice);
        births(world, &mut dice);
        marriages(world, &mut dice);
        care(world);
    }
}

// ---- deaths ----------------------------------------------------------------

fn yearly_risk(age: i32) -> f64 {
    if age < INFANT_UNTIL {
        INFANT_RISK
    } else if age < ADULT_AGE {
        CHILD_RISK
    } else {
        let past = f64::from((age - AGEING_FROM).max(0));
        (ADULT_RISK * (past / RISK_DOUBLING_YEARS).exp2()).min(0.999)
    }
}

fn monthly_risk(age: i32) -> f64 {
    1.0 - (1.0 - yearly_risk(age)).powf(1.0 / 12.0)
}

/// Extra risk a month for someone hunger has brought this low.
fn famine_risk(health: i32) -> f64 {
    let short = f64::from((FRAIL_HEALTH - health).max(0)) / f64::from(FRAIL_HEALTH);
    FAMINE_RISK * short * short
}

fn frailty_factor(health: i32) -> f64 {
    let short = f64::from((FRAIL_HEALTH - health).max(0));
    1.0 + (FRAIL_MAX_FACTOR - 1.0) * short / f64::from(FRAIL_HEALTH - 1)
}

/// Hungry now, or still weak from a spell of hunger.
pub(super) fn hunger_behind(world: &World, p: &Person) -> bool {
    p.hungry.is_some()
        || p.weak
            .and_then(|weak| world.events.get(weak))
            .is_some_and(|weak| {
                weak.causes.iter().any(|c| {
                    world
                        .events
                        .get(*c)
                        .is_some_and(|e| e.kind == EventKind::WentHungry)
                })
            })
}

fn deaths(world: &mut World, dice: &mut Dice) {
    let living: Vec<PersonId> = world
        .people
        .iter()
        .filter(|p| p.is_alive())
        .map(|p| p.id)
        .collect();
    for id in living {
        if let Some((reason, causes)) = fate(world, world.person(id), dice.unit()) {
            world.death(id, reason, &causes);
        }
    }
}

/// Whether `roll` kills this person this month, and why.
fn fate(world: &World, p: &Person, roll: f64) -> Option<(DeathReason, Vec<EventId>)> {
    let age = p.age(world.tick);
    // A healer saves nobody from old age, nor those who are not here.
    let nursed = p.is_resident() && age <= OLD_AGE;
    let risk = if nursed {
        world.works.gains().risk
    } else {
        1000
    };
    let background = monthly_risk(age) * risk as f64 / 1000.0;
    // Conditions beyond the valley are not simulated.
    let health = if p.is_resident() { p.health } else { MAX };
    let starving = p.is_resident() && hunger_behind(world, p);
    let ill = world.powers.illness(p.id).map(|i| i.event);
    let extra = if starving { famine_risk(health) } else { 0.0 };
    let dies = health <= 0 || roll < background * frailty_factor(health) + extra;
    if !dies {
        return None;
    }
    let natural = if age > OLD_AGE {
        DeathReason::OldAge
    } else {
        DeathReason::Misfortune
    };
    let reason = if health <= 0 && p.hungry.is_some() {
        DeathReason::Starvation
    } else if starving && roll >= background {
        DeathReason::Weakness
    } else if ill.is_some() && roll >= background {
        DeathReason::Fever
    } else {
        natural
    };
    let causes = match reason {
        DeathReason::Starvation | DeathReason::Weakness => {
            p.troubles().into_iter().chain(ill).collect()
        }
        DeathReason::Fever => ill.into_iter().collect(),
        DeathReason::OldAge | DeathReason::Misfortune => vec![p.origin],
    };
    Some((reason, causes))
}

// ---- coming of age and retirement --------------------------------------------

fn working_life(world: &mut World, dice: &mut Dice) {
    for id in world.residents.clone() {
        let p = world.person(id);
        let (age, origin, occupation) = (p.age(world.tick), p.origin, p.occupation);
        if occupation == Occupation::Child && age >= ADULT_AGE {
            let (trade, field_cause) = choose_trade(world, id, dice);
            world.people[id.index()].occupation = trade;
            let mut causes = vec![origin];
            causes.extend(field_cause);
            let kind = EventKind::CameOfAge { occupation: trade };
            world.emit_person(kind, &causes, id);
        } else if occupation.works() && age >= RETIREMENT_AGE {
            world.people[id.index()].occupation = Occupation::Elder;
            world.emit_person(EventKind::Retired, &[origin], id);
        } else if occupation.works()
            && let Some((to, because)) = life::trade(world, id).filter(|t| t.0 != occupation)
        {
            world.people[id.index()].occupation = to;
            let from = occupation;
            world.emit_person(EventKind::TradeTaken { from, to }, &[because], id);
        }
    }
}

/// The trade, and what to cite if work that lacked hands decided it.
fn choose_trade(world: &World, id: PersonId, dice: &mut Dice) -> (Occupation, Option<EventId>) {
    if let Some((trade, because)) = life::trade(world, id) {
        return (trade, Some(because));
    }
    let p = world.person(id);
    let parents: Vec<Occupation> = [p.mother, p.father]
        .into_iter()
        .flatten()
        .map(|q| world.person(q).occupation)
        .filter(|o| o.works())
        .collect();
    let trades = &world.homeland.profile().trades;
    let mut trade = if !parents.is_empty() && dice.chance(PARENT_TRADE_CHANCE) {
        *dice.pick(&parents)
    } else {
        trades.nth(dice.below(10))
    };

    let arable = world.arable_ha();
    let ha_per_farmer = world.homeland.profile().crop.ha_per_farmer.0;
    let farmers_enough = world.workers(Occupation::Farmer) as f64 > arable / ha_per_farmer;
    let no_room = match trade {
        Occupation::Farmer => farmers_enough,
        _ => crowded(world, trade),
    };
    if no_room {
        trade = *dice.pick(trades.open);
    }
    if trades.open.contains(&trade)
        && let Some((short, season)) = short_handed(world)
    {
        return (short, Some(season));
    }
    if farmers_enough {
        return (trade, None);
    }
    let farming = &world.agriculture;
    // While sowing, `sown_ha` is not yet the season's figure.
    let underworked =
        farming.stage != FieldStage::Sowing && farming.sown_ha < UNDERWORKED_SHARE * arable;
    match farming.last_sowing {
        Some(sowing) if underworked && trade != Occupation::Farmer => {
            (Occupation::Farmer, Some(sowing))
        }
        _ => (trade, None),
    }
}

fn hands(world: &World, living: &Living) -> f64 {
    world.workers(living.trade) as f64 / livings::room_for_hands(world, living)
}

/// Whether a living besides the fields has all the hands it can use.
pub(super) fn crowded(world: &World, trade: Occupation) -> bool {
    let livings = world.homeland.profile().livings.iter();
    let mut of_trade = livings.filter(|l| l.trade == trade && l.hands > 0.0);
    of_trade.any(|l| hands(world, l) >= 1.0)
}

/// The living besides the fields that lacks hands most, with its last season.
fn short_handed(world: &World) -> Option<(Occupation, EventId)> {
    let livings = world.homeland.profile().livings.iter();
    let mut found: Option<(f64, Occupation, EventId)> = None;
    for (living, stock) in livings.zip(&world.livings.stocks) {
        let Some(season) = stock.last_won.filter(|_| living.hands > 0.0) else {
            continue;
        };
        let manned = hands(world, living);
        if manned < SHORT_HANDED_SHARE && found.is_none_or(|f| manned < f.0) {
            found = Some((manned, living.trade, season));
        }
    }
    found.map(|(_, trade, season)| (trade, season))
}

// ---- births ------------------------------------------------------------------

fn age_fertility(age: i32) -> f64 {
    let (first, last) = MOTHER_AGES;
    if age < first || age > last {
        0.0
    } else if age <= FERTILITY_DECLINES_AFTER {
        1.0
    } else {
        f64::from(last + 1 - age) / f64::from(last + 1 - FERTILITY_DECLINES_AFTER)
    }
}

fn hunger_fertility(hunger: i32) -> f64 {
    let (from, stop) = BIRTH_HUNGER;
    (f64::from(stop - hunger) / f64::from(stop - from)).clamp(0.0, 1.0)
}

fn health_fertility(health: i32) -> f64 {
    (f64::from(health) / f64::from(FRAIL_HEALTH)).clamp(0.0, 1.0)
}

/// When each woman last gave birth, by `PersonId`, dead children included.
fn last_births(world: &World) -> Vec<Option<Tick>> {
    let mut last = vec![None; world.people.len()];
    for child in &world.people {
        if let Some(mother) = child.mother {
            let slot: &mut Option<Tick> = &mut last[mother.index()];
            *slot = (*slot).max(Some(child.born));
        }
    }
    last
}

fn births(world: &mut World, dice: &mut Dice) {
    let last = last_births(world);
    for id in world.residents.clone() {
        let mother = world.person(id);
        if mother.sex != Sex::Female
            || last[id.index()].is_some_and(|t| world.tick - t < BIRTH_SPACING)
        {
            continue;
        }
        let Some(father) = mother.partner.filter(|f| {
            let f = world.person(*f);
            f.is_resident() && f.household == mother.household
        }) else {
            continue;
        };
        let fed = hunger_fertility(mother.hunger);
        let well = health_fertility(mother.health);
        let chance = BIRTH_CHANCE * age_fertility(mother.age(world.tick)) * fed * well;
        if !dice.chance(chance) {
            continue;
        }
        let cause = mother.married.unwrap_or(mother.origin);
        world.birth(id, Some(father), &[cause], dice);
    }
}

// ---- marriage ----------------------------------------------------------------

pub(crate) fn may_marry(world: &World, p: &Person) -> bool {
    let well = world.powers.illness(p.id).is_none();
    p.is_resident() && well && p.partner.is_none() && of_age(p, world.tick)
}

fn of_age(p: &Person, at: Tick) -> bool {
    (MARRYING_AGES.0..=MARRYING_AGES.1).contains(&p.age(at))
}

/// Whether these two are of an age to court at this time and no close kin.
pub(crate) fn may_court(world: &World, pair: [PersonId; 2], at: Tick) -> bool {
    let [a, b] = pair.map(|p| world.person(p));
    of_age(a, at) && of_age(b, at) && !share_forebears(world, a, b)
}

pub(crate) fn is_parent(a: &Person, b: &Person) -> bool {
    b.mother == Some(a.id) || b.father == Some(a.id)
}

pub(crate) fn are_siblings(a: &Person, b: &Person) -> bool {
    a.id != b.id
        && (a.mother.is_some() && a.mother == b.mother
            || a.father.is_some() && a.father == b.father)
}

pub(crate) fn matches(world: &World, a: &Person, b: &Person) -> bool {
    a.sex != b.sex
        && a.household != b.household
        && (a.age(world.tick) - b.age(world.tick)).abs() <= MARRIAGE_AGE_GAP
        && !are_siblings(a, b)
        && !is_parent(a, b)
        && !is_parent(b, a)
}

/// The same where people have ties: there close kin neither love nor marry.
pub(super) fn may_love(world: &World, a: &Person, b: &Person) -> bool {
    matches(world, a, b) && !share_forebears(world, a, b)
}

/// Whether two people could marry by who they are to each other.
pub(crate) fn suits(world: &World, a: &Person, b: &Person) -> bool {
    match world.ties {
        Some(_) => may_love(world, a, b),
        None => matches(world, a, b),
    }
}

/// Whether two people are close kin: one is a parent or grandparent of the other, or
/// they have one of these in common, as uncles, aunts and first cousins do.
fn share_forebears(world: &World, a: &Person, b: &Person) -> bool {
    let (a, b) = (forebears(world, a), forebears(world, b));
    a.iter().flatten().any(|p| b.contains(&Some(*p)))
}

/// Somebody, their parents and their grandparents, as far as they are known here.
fn forebears(world: &World, p: &Person) -> [Option<PersonId>; 7] {
    let parents = |p: Option<PersonId>| {
        let p = p.map(|p| world.person(p));
        [p.and_then(|p| p.mother), p.and_then(|p| p.father)]
    };
    let [a, b] = parents(p.mother);
    let [c, d] = parents(p.father);
    [Some(p.id), p.mother, p.father, a, b, c, d]
}

fn marriages(world: &mut World, dice: &mut Dice) {
    for id in world.residents.clone() {
        let roof = roof(world);
        if roof == 0 && world.free_plot().is_none() {
            return;
        }
        let bride = world.person(id);
        if bride.sex != Sex::Female || !may_marry(world, bride) {
            continue;
        }
        let suitors: Vec<PersonId> = world
            .residents
            .iter()
            .map(|m| world.person(*m))
            .filter(|m| may_marry(world, m) && suits(world, bride, m))
            .filter(|m| !life::will_not_have(world, id, m.id))
            .map(|m| m.id)
            .collect();
        if suitors.is_empty() {
            continue;
        }
        let drawn = *dice.pick(&suitors);
        let Some((groom, tie)) = ties::suitor(world, id, &suitors, drawn) else {
            continue;
        };
        let groom = world.person(groom);
        let promised = life::promised(world, id).is_some_and(|(to, _)| to == groom.id);
        let mut chance = if promised { PROMISED } else { WEDDING_CHANCE };
        let mut causes = vec![bride.origin, groom.origin];
        causes.extend(tie);
        if world.economy.store_band != StoreBand::Ample {
            chance *= SHORT_STORE_FACTOR;
        }
        if bride.hungry.is_some() || groom.hungry.is_some() {
            chance *= HUNGRY_FACTOR;
        }
        let groom = groom.id;
        if dice.chance(chance) {
            let roof = shared_roof(world, groom, id, roof);
            world.marry(groom, id, roof, &causes);
        }
    }
}

/// Most people in a house that a young couple still joins. Where every plot of a
/// village that has grown is taken they live with the family, custom or not.
fn roof(world: &World) -> usize {
    let custom = world.customs.roof();
    if world.builds() && world.free_plots() == 0 {
        custom.max(CROWDED_ROOF)
    } else {
        custom
    }
}

/// The home, his or hers, in which custom has them live with the family. `None`
/// if they are to found their own or there would be too many.
fn shared_roof(
    world: &World,
    groom: PersonId,
    bride: PersonId,
    roof: usize,
) -> Option<HouseholdId> {
    let room_for = |host: PersonId, guest: PersonId| {
        let home = world.person(host).household;
        let mouths = world.household(home).members.len() + world.movers(guest).len();
        (mouths <= roof).then_some(home)
    };
    room_for(groom, bride).or_else(|| room_for(bride, groom))
}

// ---- orphans and lone elders -------------------------------------------------

fn needs_care(world: &World, home: HouseholdId) -> bool {
    let house = world.household(home);
    let age = |p: &PersonId| world.person(*p).age(world.tick);
    house.is_resident()
        && (house.members.iter().all(|p| age(p) < ADULT_AGE)
            || matches!(&house.members[..], [only] if age(only) > LONE_ELDER_AGE))
}

fn care(world: &mut World) {
    let homes: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
    for home in homes {
        // An earlier move may have emptied this home or given it company.
        if !needs_care(world, home) {
            continue;
        }
        let members = world.household(home).members.clone();
        let Some(to) = relatives_home(world, &members).or_else(|| best_able(world, home)) else {
            continue;
        };
        let causes = left_alone_by(world, home, &members);
        world.take_in(&members, to, &causes);
    }
}

/// Smaller is closer; `None` if not close kin.
pub(crate) fn kinship(world: &World, a: &Person, b: &Person) -> Option<u8> {
    let parents = |p: &Person| {
        [p.mother, p.father]
            .into_iter()
            .flatten()
            .map(|q| world.person(q))
    };
    if is_parent(a, b) || is_parent(b, a) {
        Some(0)
    } else if are_siblings(a, b) {
        Some(1)
    } else if parents(b).any(|q| is_parent(a, q)) || parents(a).any(|q| is_parent(b, q)) {
        Some(2)
    } else if parents(b).any(|q| are_siblings(a, q)) || parents(a).any(|q| are_siblings(b, q)) {
        Some(3)
    } else {
        None
    }
}

/// The home of the closest grown relative living elsewhere in the valley.
fn relatives_home(world: &World, members: &[PersonId]) -> Option<HouseholdId> {
    let home = world.person(members[0]).household;
    world
        .residents
        .iter()
        .map(|r| world.person(*r))
        .filter(|r| r.household != home && r.age(world.tick) >= ADULT_AGE)
        .filter(|r| mouths_per_100_workers(world, r.household, members) <= FULL_HOUSE)
        .filter_map(|r| {
            let closest = members
                .iter()
                .filter_map(|m| kinship(world, r, world.person(*m)))
                .min()?;
            Some((closest, r.id, r.household))
        })
        .min()
        .map(|(_, _, household)| household)
}

/// Mouths per 100 workers in this home if `more` people joined it.
fn mouths_per_100_workers(world: &World, home: HouseholdId, more: &[PersonId]) -> usize {
    let members = &world.household(home).members;
    let everyone = || members.iter().chain(more);
    let workers = everyone()
        .filter(|p| world.person(**p).occupation.works())
        .count();
    everyone().count() * 100 / workers.max(1)
}

/// Fewest mouths per worker, then most days of food in the pantry, then most
/// money, among homes that cope.
fn best_able(world: &World, except: HouseholdId) -> Option<HouseholdId> {
    world
        .resident_households()
        .map(|h| h.id)
        .filter(|h| *h != except && !needs_care(world, *h))
        .max_by_key(|h| {
            let days = world.food.balance(Food::Pantry(*h)) / world.household_need(*h).max(1);
            let burden = mouths_per_100_workers(world, *h, &[]);
            let money = world.money.balance(Money::Purse(*h));
            (Reverse(burden), days, money, Reverse(*h))
        })
}

/// The deaths and departures that left these people by themselves.
fn left_alone_by(world: &World, home: HouseholdId, members: &[PersonId]) -> Vec<EventId> {
    let kin = |q: &Person| {
        members.iter().any(|m| {
            let m = world.person(*m);
            m.mother == Some(q.id) || m.father == Some(q.id) || m.partner == Some(q.id)
        })
    };
    let child_gone = |q: &Person| {
        !q.is_dead() && !q.is_resident() && members.iter().any(|m| is_parent(world.person(*m), q))
    };
    // The dead keep the household they died in; widowhood clears `partner`.
    let died_here = |q: &Person| match q.status {
        Status::Dead { at } => q.household == home && q.age(at) >= ADULT_AGE,
        _ => false,
    };
    let mut causes: Vec<EventId> = world
        .people
        .iter()
        .filter(|q| !q.is_resident() && (kin(q) || child_gone(q) || died_here(q)))
        .filter_map(|q| parting(world, q.id))
        .collect();
    causes.sort_unstable();
    causes.dedup();
    causes.drain(..causes.len().saturating_sub(MAX_TAKE_IN_CAUSES));
    if causes.is_empty() {
        causes.extend(members.iter().map(|m| world.person(*m).origin));
    }
    causes
}

/// The latest death or departure in someone's history.
fn parting(world: &World, id: PersonId) -> Option<EventId> {
    world.events.history(id).iter().rev().copied().find(|e| {
        world
            .events
            .get(*e)
            .is_some_and(|e| matches!(e.kind, EventKind::Died { .. } | EventKind::Left { .. }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::YEAR;
    use crate::sim::Sim;

    fn world(seed: u64) -> World {
        Sim::new(seed).world().clone()
    }

    /// Hunger and frailty, with the events the people system would have opened.
    fn starve(world: &mut World, hunger: i32, health: i32) {
        for id in world.residents.clone() {
            let p = &mut world.people[id.index()];
            (p.hunger, p.health) = (hunger, health);
            if p.hungry.is_none() {
                let origin = p.origin;
                let hungry = world.emit_person(EventKind::WentHungry, &[origin], id);
                let weak = world.emit_person(EventKind::Weakened, &[hungry], id);
                world.people[id.index()].hungry = Some(hungry);
                world.people[id.index()].weak = Some(weak);
            }
        }
    }

    fn month(world: &mut World) {
        world.tick += MONTH;
        Demography::run(world);
    }

    fn assert_sound(world: &World) {
        assert_eq!(world.audit(), Vec::<String>::new());
        for h in world.resident_households() {
            assert!(
                h.members
                    .iter()
                    .any(|p| world.person(*p).age(world.tick) >= ADULT_AGE),
                "{} has only children at {}",
                h.id,
                world.tick
            );
        }
    }

    fn assert_no_incest(world: &World) {
        for p in &world.people {
            if let Some(q) = p.partner.map(|q| world.person(q)) {
                assert!(!are_siblings(p, q) && !is_parent(p, q) && !is_parent(q, p));
            }
        }
    }

    #[test]
    fn a_fed_closed_village_grows_slowly_for_a_century() {
        let mut growth = 0.0;
        for seed in 0..5 {
            let mut w = world(seed);
            let start = w.residents.len() as f64;
            for _ in 0..1200 {
                month(&mut w);
                assert_sound(&w);
            }
            assert_no_incest(&w);
            let rate = (w.residents.len() as f64 / start).powf(0.01) - 1.0;
            println!(
                "seed {seed}: {start} -> {} people, {:.2} % a year, {} births, {} deaths",
                w.residents.len(),
                100.0 * rate,
                w.census.births(),
                w.census.deaths()
            );
            growth += rate / 5.0;
        }
        assert!((0.003..=0.012).contains(&growth), "growth {growth}");
    }

    #[test]
    fn life_expectancy_at_twenty_is_between_sixty_and_seventy() {
        let (mut alive, mut years) = (1.0, 20.0);
        for age in 20..130 {
            years += alive * (1.0 - yearly_risk(age) / 2.0);
            alive *= 1.0 - yearly_risk(age);
        }
        println!("expected age at death at 20: {years:.1}");
        assert!((60.0..=70.0).contains(&years), "{years}");
    }

    #[test]
    fn hunger_means_fewer_births_and_deaths_that_say_why() {
        let (mut fed, mut hungry) = (world(1), world(1));
        // Few live longer than this at such health.
        for _ in 0..24 {
            month(&mut fed);
            starve(&mut hungry, 400, 250);
            month(&mut hungry);
            assert_sound(&hungry);
        }
        assert!(hungry.census.births() * 2 < fed.census.births());
        assert!(hungry.census.deaths() > fed.census.deaths() * 2);
        let weakness = hungry
            .events
            .iter()
            .filter(|e| {
                matches!(
                    e.kind,
                    EventKind::Died {
                        reason: DeathReason::Weakness,
                        ..
                    }
                )
            })
            .inspect(|e| {
                let cause = hungry.events.get(e.causes[0]).map(|c| &c.kind);
                assert_eq!(cause, Some(&EventKind::Weakened));
            })
            .count();
        assert!(weakness > 0);
    }

    #[test]
    fn health_zero_and_hungry_is_starvation() {
        let mut w = world(2);
        starve(&mut w, 1000, 0);
        month(&mut w);
        assert!(w.residents.is_empty());
        assert!(w.events.iter().all(|e| match e.kind {
            EventKind::Died { reason, .. } => reason == DeathReason::Starvation,
            _ => true,
        }));
        assert_eq!(w.audit(), Vec::<String>::new());
    }

    #[test]
    fn orphans_are_taken_in_because_of_the_deaths() {
        let mut w = world(4);
        let home = HouseholdId(0);
        w.tick += MONTH;
        let (grown, children): (Vec<_>, Vec<_>) = w
            .household(home)
            .members
            .clone()
            .into_iter()
            .partition(|p| w.person(*p).age(w.tick) >= ADULT_AGE);
        assert!(!children.is_empty());
        let died: Vec<EventId> = grown
            .iter()
            .map(|p| {
                let origin = w.person(*p).origin;
                w.death(*p, DeathReason::Misfortune, &[origin])
            })
            .collect();
        care(&mut w);
        assert_sound(&w);
        let taken = w.events.iter().find(|e| e.kind == EventKind::TakenIn);
        assert_eq!(taken.map(|e| &e.causes), Some(&died));
        assert_ne!(w.person(children[0]).household, home);
    }

    #[test]
    fn a_child_of_fourteen_takes_a_trade_and_elders_retire() {
        let mut w = world(5);
        for _ in 0..240 {
            month(&mut w);
        }
        for p in w.residents.iter().map(|p| w.person(*p)) {
            let age = p.age(w.tick);
            assert_eq!(p.occupation == Occupation::Child, age < ADULT_AGE);
            assert!(age < RETIREMENT_AGE || p.occupation == Occupation::Elder);
        }
        assert!(w.tick > 19 * YEAR);
    }
}
