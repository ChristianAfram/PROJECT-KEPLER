//! What there was to see on a day, as people see it.
//!
//! A deed of a god is seen as what came of it: grain in the store in the morning,
//! lightning out of a clear sky. Whose it was is not to be seen, so it is not said
//! here, and nothing here may ask.

use crate::clock::{DAY, Tick};
use crate::commands::{Command, Mark, PENCE_PER_POUND};
use crate::events::{DeathReason, Event, EventKind};
use crate::gods::price;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::people::MAX;
use crate::world::{BASE_PRICE, RiverBand, SoilBand, StoreBand, World};

/// A harvest below the one has failed, from the other on it is a good one, permille of
/// a perfect season.
const POOR_HARVEST: i32 = 600;
const RICH_HARVEST: i32 = 800;
/// A winter so many days out of its time is remembered.
const HARD_WINTER_DAYS: i32 = 12;
/// A fever that comes so soon after somebody fell ill is the same one.
const FEVER_LASTS: Tick = 60 * DAY;
/// Whoever dies younger than this was taken before their time.
const OLD: i32 = 60;
/// Less than this nobody talks about.
const NOTICED: i32 = 60;

/// How far something reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// It is the same for everybody.
    Village,
    /// It hit one house, or nobody, and everybody saw it.
    Seen,
    /// It is the affair of one house and its kin.
    House,
}

/// Something that touched people, for better or worse.
#[derive(Clone, Debug)]
pub(super) struct Happening {
    pub what: EventId,
    pub reach: Reach,
    pub good: bool,
    /// How much it means to whom it hit, permille.
    pub hard: i32,
    /// How little it looks like the course of things, permille.
    pub odd: i32,
    /// Whether it picked out one house among all.
    pub aimed: bool,
    /// What a power that does this costs a god, in favour. 0 if none does it at once.
    pub price: i64,
    /// The house it hit, and who has left it by it.
    pub people: Vec<PersonId>,
}

/// What happened from the event `from` on, in the order in which it did.
pub(super) fn since(world: &World, from: u32) -> Vec<Happening> {
    let news = world.events.iter().skip(from as usize);
    let told = news.filter_map(|e| seen(world, e));
    told.filter(|h| h.hard >= NOTICED).collect()
}

/// Something good or bad for everybody.
fn village(good: bool, hard: i32, odd: i32) -> (Reach, bool, i32, i32) {
    (Reach::Village, good, hard, odd)
}

fn house(good: bool, hard: i32, odd: i32) -> (Reach, bool, i32, i32) {
    (Reach::House, good, hard, odd)
}

fn seen(world: &World, event: &Event) -> Option<Happening> {
    let mut aimed = false;
    // Of what comes of a deed later nothing is said: it was paid for once.
    let power = match event.kind {
        EventKind::Command(command) | EventKind::RivalDeed(command) => Some(command),
        EventKind::Healed => event.people.first().map(|p| Command::Heal { person: *p }),
        EventKind::SettlersCame { households, .. } => Some(Command::Settlers {
            households: households.max(0) as u32,
        }),
        _ => None,
    };
    let mut home = event.household;
    let (reach, good, hard, odd) = match event.kind {
        EventKind::Command(command) | EventKind::RivalDeed(command) => plain(world, command)?,
        EventKind::LightningStruck { mark } => {
            let clear = !stormy(world);
            let odd = if clear { MAX } else { 400 };
            let harm = harm(world, event.id);
            aimed = clear && matches!(mark, Mark::Home(_));
            (Reach::Seen, false, harm, odd)
        }
        EventKind::Healed => {
            aimed = true;
            (Reach::Seen, true, relief(world, event.id), MAX)
        }
        EventKind::SettlersCame { households, .. } => village(true, 160 * households, 300),
        EventKind::WorkFinished { .. } => village(true, 400, 400),
        EventKind::HarvestDone {
            per_ha_permille, ..
        } => {
            let before = last_harvest(world, event.id).unwrap_or(MAX);
            if per_ha_permille < POOR_HARVEST {
                village(false, 300 + (POOR_HARVEST - per_ha_permille), 400)
            } else if before < POOR_HARVEST {
                village(true, 500, 400)
            } else if per_ha_permille >= RICH_HARVEST {
                village(true, 250, 200)
            } else {
                return None;
            }
        }
        EventKind::SoilTurned { band, .. } => match band {
            SoilBand::Parched => village(false, 300, 200),
            SoilBand::Dry | SoilBand::Good if was_parched(world, event) => village(true, 400, 300),
            _ => return None,
        },
        EventKind::WinterCame { days_late } if days_late <= -HARD_WINTER_DAYS => {
            village(false, 300, 250)
        }
        EventKind::WinterEnded { days_late } if days_late >= HARD_WINTER_DAYS => {
            village(false, 300, 250)
        }
        EventKind::GranaryEmpty => village(false, 500, 250),
        EventKind::GranaryRecovered { .. } => village(true, 300, 300),
        EventKind::StoreBurned { .. } if struck(world, event).is_none() => village(false, 500, 400),
        EventKind::FellIll if is_first_ill(world, event) => {
            home = None;
            village(false, 600, 700)
        }
        EventKind::Recovered if healed(world, event).is_none() => house(true, 400, 250),
        EventKind::Regained if healed(world, event).is_none() => house(true, 400, 250),
        EventKind::Weakened => house(false, 400, 150),
        EventKind::Born => house(true, 300, 50),
        EventKind::Died { reason, age } => match reason {
            DeathReason::Fever => house(false, 800, 500),
            DeathReason::Starvation | DeathReason::Weakness => house(false, 800, 250),
            DeathReason::Misfortune if age < OLD => house(false, 700, 200),
            DeathReason::Misfortune | DeathReason::OldAge => return None,
        },
        _ => return None,
    };
    let mut people = home.map_or_else(Vec::new, |h| dwellers(world, h));
    people.extend(event.people.iter().filter(|_| home.is_some()));
    people.sort_unstable();
    people.dedup();
    Some(Happening {
        what: event.id,
        reach,
        good,
        hard: hard.min(MAX),
        odd,
        aimed,
        price: power.map_or(0, |p| price(&p)),
        people,
    })
}

/// Whether two things look the same. Of a deed only what it was is seen.
pub(super) fn alike(one: &EventKind, other: &EventKind) -> bool {
    let power = |k: &EventKind| {
        k.deed()
            .map(|(_, command)| std::mem::discriminant(&command))
    };
    match (power(one), power(other)) {
        (None, None) => std::mem::discriminant(one) == std::mem::discriminant(other),
        (one, other) => one == other,
    }
}

fn dwellers(world: &World, home: HouseholdId) -> Vec<PersonId> {
    world.household(home).members.clone()
}

/// What is there out of nowhere, for all to see. What a deed does not show by itself
/// is seen in what comes of it later, or never.
fn plain(world: &World, command: Command) -> Option<(Reach, bool, i32, i32)> {
    let heads = world.residents.len().max(1) as i64;
    let permille = |n: i64| n.min(i64::from(MAX)) as i32;
    let store = world.events.get(world.economy.store_event);
    // Or was yesterday, before this filled it.
    let filled = store.is_some_and(|e| {
        world.tick - e.tick < DAY && matches!(e.kind, EventKind::GranaryRecovered { .. })
    });
    let in_want = filled || world.economy.store_band != StoreBand::Ample;
    let found = match command {
        Command::GiftGrain { tons } => {
            let days = i64::from(tons) * 1_000_000 / world.daily_need().max(1);
            village(true, permille(days * if in_want { 16 } else { 10 }), MAX)
        }
        Command::GiftMoney { pounds } => {
            let pence = i64::from(pounds) * PENCE_PER_POUND / heads;
            village(true, permille(pence * 200 / BASE_PRICE), MAX)
        }
        Command::OpenStores { .. } => {
            let short = world.resident_households().any(|h| h.short.is_some());
            village(true, if short { 400 } else { 150 }, 700)
        }
        Command::Rain { mm } => {
            let mm = i64::from(mm);
            let water = &world.hydrology;
            // It has sunk in by now, so what counts is how things stood before.
            if thirsty(world) {
                village(true, permille(mm * 16), 900)
            } else if water.river_band == RiverBand::Flood
                || water.soil_band == SoilBand::Waterlogged
            {
                village(false, permille(mm * 5), 700)
            } else {
                village(true, permille(mm * 4), 700)
            }
        }
        _ => return None,
    };
    Some(found)
}

/// Whether the fields wanted rain yesterday.
fn thirsty(world: &World) -> bool {
    let water = &world.hydrology;
    let dry = |band| matches!(band, SoilBand::Parched | SoilBand::Dry);
    let turned = world.events.get(water.soil_event);
    let today = turned.is_some_and(|e| world.tick - e.tick <= DAY);
    dry(water.soil_band) || (today && band_before(world, water.soil_event).is_some_and(dry))
}

fn band_before(world: &World, turned: EventId) -> Option<SoilBand> {
    let earlier = world.events.iter().rev().filter(|e| e.id < turned);
    earlier
        .filter_map(|e| match e.kind {
            EventKind::SoilTurned { band, .. } => Some(band),
            _ => None,
        })
        .next()
}

fn was_parched(world: &World, event: &Event) -> bool {
    band_before(world, event.id) == Some(SoilBand::Parched)
}

fn last_harvest(world: &World, before: EventId) -> Option<i32> {
    let mut earlier = world.events.iter().rev().filter(|e| e.id < before);
    earlier.find_map(|e| match e.kind {
        EventKind::HarvestDone {
            per_ha_permille, ..
        } => Some(per_ha_permille),
        _ => None,
    })
}

fn stormy(world: &World) -> bool {
    let heavy = world.weather.heavy_rain;
    heavy.is_some_and(|(since, _)| world.tick - since <= 2 * DAY)
}

/// What came of `event`, among what is logged after it.
fn came_of(world: &World, event: EventId) -> impl Iterator<Item = &EventKind> {
    let later = world.events.iter().skip(event.index() + 1);
    later
        .filter(move |e| e.causes.contains(&event))
        .map(|e| &e.kind)
}

/// How bad a stroke of lightning was.
fn harm(world: &World, stroke: EventId) -> i32 {
    let harm = came_of(world, stroke).map(|kind| match kind {
        EventKind::HouseBurned => MAX,
        EventKind::StoreBurned { .. } => 900,
        EventKind::WorkRuined { .. } => 800,
        EventKind::WorkWorn { .. } => 700,
        _ => 0,
    });
    // Nobody hurt, but everybody frightened.
    harm.max().unwrap_or(0).max(600)
}

/// What somebody was saved from.
fn relief(world: &World, healed: EventId) -> i32 {
    let relief = came_of(world, healed).map(|kind| match kind {
        EventKind::Regained | EventKind::Recovered => MAX,
        EventKind::HungerEnded => 500,
        _ => 0,
    });
    relief.max().unwrap_or(0)
}

/// The cause of `event` that people saw as something of its own, if there is one.
fn due_to(world: &World, event: &Event, is_it: fn(&EventKind) -> bool) -> Option<EventId> {
    let mut causes = event.causes.iter().filter_map(|c| world.events.get(*c));
    causes.find(|c| is_it(&c.kind)).map(|c| c.id)
}

fn struck(world: &World, event: &Event) -> Option<EventId> {
    due_to(world, event, |k| {
        matches!(k, EventKind::LightningStruck { .. })
    })
}

fn healed(world: &World, event: &Event) -> Option<EventId> {
    due_to(world, event, |k| *k == EventKind::Healed)
}

/// A fever is one misfortune, however many it takes to bed.
fn is_first_ill(world: &World, event: &Event) -> bool {
    let earlier = world.events.iter().rev().filter(|e| e.id < event.id);
    let mut lately = earlier.take_while(|e| world.tick - e.tick < FEVER_LASTS);
    lately.all(|e| e.kind != EventKind::FellIll)
}
