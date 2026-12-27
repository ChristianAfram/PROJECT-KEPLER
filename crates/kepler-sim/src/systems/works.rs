//! Works: what a village builds together, and why.
//!
//! Owns `world.works`. Runs daily. In a world founded with fixed ways nobody has
//! ideas and nothing is built; only burnt houses are put up again.
//! - Labour. `people` send some of those whose own work can spare them to the
//!   building site (`Crew`). Their minutes go to burnt houses first, then to
//!   upkeep, and the rest to the work under way. What is left over is lost.
//! - Upkeep. Every work wears a little each day. Making that good costs labour and
//!   a little money. While the store is empty or many homes are short of food
//!   nobody sees to it, nor ever to more works than the people left can keep up,
//!   the oldest first; what is neglected wears fast. `WorkWorn` below `SOUND` and
//!   `WorkRuined` at nothing cite the lightning since it was last told of, the open
//!   shortage and those who are gone. `WorkMended` once it is well above that again
//!   cites what ended the neglect, if anything had to, then the wear.
//! - Giving up. A building site that hunger keeps empty for long falls to ruin
//!   too, and makes room for another idea.
//! - Ideas. Once a month, after the years of settling in, the village looks back
//!   on twelve years: what customs learn from (`Lesson`) and besides dry seasons,
//!   hard winters, dead children, fevers, homes short of food, traders, and years
//!   in which all the land was sown, each once a year. What was lived through since
//!   the last idea of its kind speaks for a work; when that is as much as this
//!   homeland needs for it, the work with most of what it needs becomes the idea of
//!   somebody it touches: one of the people in those events or their closest kin,
//!   else one of a trade that would use it; where people have ties, whoever of them
//!   has most people behind them (`ties`). `IdeaCame` cites the events. One idea
//!   at a time, and not more than one in some years; an idea the player whispered
//!   takes its place at any time.
//!   So does one that somebody who is lived in spoke for and was listened to.
//! - Beginning. With nobody pressed by hunger, people enough to keep up one work
//!   more, nothing else being built, and a treasury that holds several times the
//!   price (`waits_for`), the village takes the idea up. The price for stone and
//!   iron goes `Treasury -> Hinterland`. `WorkBegun` is about whose idea it was and
//!   cites the idea and, if that had to wait, what ended the waiting. A ruin of the
//!   kind is built up again, for less. An idea that waited too long is forgotten,
//!   which is not logged.
//! - What an old story that is taught here speaks against, nobody thinks of, and an
//!   idea of it that somebody was given waits in vain.
//! - What a work gives is cited by what comes of it (`makers`): the harvest names
//!   the mill, the smithy and, after a bad season, the channel; the sowing the
//!   clearings; a full store the storehouse and the barn; the herders' season the
//!   barn; a second caravan the hall. `approximate`: what does not happen has no
//!   event, so nothing names the healer, nor what better pay for craft bought.
//! - A world begun in version 1.0 builds from the day it was first read by a later
//!   one, see `works::Works::since`.
//!
//! No rule asks for the homeland: its numbers are in `homeland::Building`. What a
//! work is worth is in `works::Gains`.

use std::cmp::Reverse;

use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::commands::Mark;
use crate::customs::Lesson;
use crate::dice::Dice;
use crate::events::{DeathReason, Event, EventKind};
use crate::homeland::Drinks;
use crate::ids::{EventId, PersonId};
use crate::ledger::Money;
use crate::life::{self, Choice};
use crate::people::Occupation;
use crate::systems::System;
use crate::systems::economy::main_haul;
use crate::systems::shrines;
use crate::systems::tales::shunned;
use crate::ties;
use crate::works::{Cost, Idea, SOUND, Sites, Stage, WHOLE, Wait, Work, WorkKind};
use crate::world::{FieldStage, Regime, RiverBand, SoilBand, StoreBand, World};

/// How far back people look for reasons.
const MEMORY: Tick = 12 * YEAR;
/// The first years after the founding go into settling in, and nobody thinks of
/// more than that by themselves.
const SETTLING: Tick = 10 * YEAR;
/// Least time between two ideas of the village's own.
const BETWEEN_IDEAS: Tick = 7 * YEAR;
/// Part of what a work needs from which people talk of it, permille.
const TALKED_OF: i64 = 250;
/// How long an idea waits for better times before it is forgotten.
const PATIENCE: Tick = 5 * YEAR;
/// An idea that waited this long had something in its way.
const WAITED: Tick = 2 * MONTH;
/// The treasury holds at least this many times the price of what is begun.
const PURSES: i64 = 3;
/// One home short of food in so many keeps the village from its works.
const MANY_SHORT: usize = 15;
/// Fewest people who begin anything, and how many it takes to keep up one work.
const FEWEST: usize = 60;
const PEOPLE_PER_WORK: usize = 36;
/// What building up a ruin costs of what the work first did, percent.
const RUIN_PERCENT: i64 = 60;
/// A work loses a point of condition in so many days, if it is cared for. How fast
/// it goes without care is up to its kind.
const WEAR_DAYS: i64 = 5;
/// Points made good on one work in a day at most, and what each costs.
const MENDED_A_DAY: i32 = 2;
const MEND_MINUTES: i64 = 400;
const MEND_PENCE: i64 = 10;
/// Points a building site loses in a day of hunger, and gains in any other.
const SITE_DECAY: i32 = 2;
/// Condition from which a worn work counts as mended.
const MENDED: i32 = 750;
/// Most events of one sort cited together.
const MAX_LIVED_CITED: usize = 5;
const MAX_GONE_CITED: usize = 3;

const CHILD_UNDER_AGE: i32 = 5;
/// Days off the usual date from which a winter was a hard one.
const HARD_WINTER_DAYS: i32 = 6;
/// Ages of those whose ideas the village listens to, both inclusive.
const CHAMPION_AGES: (i32, i32) = (18, 75);

pub struct Works;

impl System for Works {
    const NAME: &'static str = "works";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let mut labour = std::mem::take(&mut world.works.labour);
        rebuild_homes(world, &mut labour);
        if !world.builds() {
            return;
        }
        for index in 0..world.works.built.len() {
            keep_up(world, index, &mut labour);
        }
        // One building site at a time: the shrine gets what is left.
        if shrines::under_way(world).is_some() {
            world.works.labour = labour;
        } else {
            build(world, labour);
        }
        if world.tick % MONTH == 0 {
            think(world);
            begin(world);
        }
    }
}

// ---- who builds ------------------------------------------------------------

/// Who can be spared for the building site today.
#[derive(Clone, Copy)]
pub(super) struct Crew {
    /// One in so many goes, week by week in turn. 0: nobody.
    one_in: i64,
    farmers: bool,
    herders: bool,
}

pub(super) fn crew(world: &World, month: u8) -> Crew {
    let sites = match world.works.sites() {
        Sites::Upkeep | Sites::Quiet if shrines::under_way(world).is_some() => Sites::Building,
        sites => sites,
    };
    let one_in = match sites {
        Sites::Homes | Sites::Building => 4,
        Sites::Upkeep => 12,
        Sites::Quiet => 0,
    };
    // Hungry people look for food and not for stones; a roof cannot wait.
    let hungry = sites != Sites::Quiet && pressed(world);
    let one_in = if hungry && world.works.burnt.is_empty() {
        0
    } else {
        one_in
    };
    let profile = world.homeland.profile();
    let idle = |trade: Occupation| {
        let mut livings = profile.livings.iter().filter(|l| l.trade == trade);
        livings.all(|l| !(l.months.0..=l.months.1).contains(&month))
    };
    Crew {
        one_in,
        farmers: world.agriculture.stage == FieldStage::Fallow && idle(Occupation::Farmer),
        herders: idle(Occupation::Herder) && world.economy.store_band == StoreBand::Ample,
    }
}

impl Crew {
    /// Whether this person goes to the site in the week of `day` instead of to
    /// their own work.
    pub(super) fn takes(&self, person: PersonId, trade: Occupation, day: i64) -> bool {
        let spared = match trade {
            Occupation::Farmer => self.farmers,
            Occupation::Herder => self.herders,
            Occupation::Crafter | Occupation::Woodcutter => true,
            _ => false,
        };
        self.one_in > 0 && spared && (i64::from(person.0) + day / 7) % self.one_in == 0
    }
}

// ---- building --------------------------------------------------------------

fn rebuild_homes(world: &mut World, labour: &mut i64) {
    while *labour > 0
        && let Some(burnt) = world.works.burnt.first_mut()
    {
        let done = burnt.left.min(*labour);
        burnt.left -= done;
        *labour -= done;
        if burnt.left > 0 {
            return;
        }
        let burnt = world.works.burnt.remove(0);
        let home = world.last_holder(burnt.plot);
        let lives_there = home.filter(|h| world.household(*h).plot == Some(burnt.plot));
        let causes = [burnt.event];
        match lives_there {
            Some(home) => world.emit_household(EventKind::HouseRebuilt, &causes, home),
            None => {
                let (tick, kind) = (world.tick, EventKind::HouseRebuilt);
                world.events.push(tick, kind, &causes, &[], home, false)
            }
        };
    }
}

fn build(world: &mut World, labour: i64) {
    let mut works = world.works.built.iter_mut();
    let Some(work) = works.find(|w| w.stage == Stage::Building) else {
        return;
    };
    work.done += labour;
    if work.done < work.wanted {
        return;
    }
    work.done = work.wanted;
    let (kind, nth, begun) = (work.kind, work.nth, work.begun);
    let days = ((world.tick - work.since) / DAY) as i32;
    let finished = EventKind::WorkFinished {
        work: kind,
        nth,
        days,
    };
    let event = world.emit(finished, &[begun]);
    let tick = world.tick;
    let mut works = world.works.built.iter_mut();
    if let Some(work) = works.find(|w| w.stage == Stage::Building) {
        work.stage = Stage::Standing;
        work.since = tick;
        work.condition = WHOLE;
        work.event = event;
    }
}

// ---- wear and upkeep -------------------------------------------------------

/// The finishing of every work of these kinds that stands, for the systems it gives
/// something to, to name among the causes of what came of it.
pub(super) fn makers(world: &World, kinds: &[WorkKind]) -> Vec<EventId> {
    let standing = world.works.standing();
    let mut makers: Vec<EventId> = standing
        .filter(|w| kinds.contains(&w.kind))
        .filter_map(|work| {
            let mut log = world.events.iter().rev();
            let finished = log.find(|e| {
                matches!(e.kind, EventKind::WorkFinished { work: kind, nth, .. }
                    if (kind, nth) == (work.kind, work.nth))
            });
            finished.map(|e| e.id)
        })
        .collect();
    makers.sort();
    makers
}

pub(super) fn is_worn(world: &World, work: &Work) -> bool {
    let event = world.events.get(work.event);
    event.is_some_and(|e| matches!(e.kind, EventKind::WorkWorn { .. }))
}

fn keep_up(world: &mut World, index: usize, labour: &mut i64) {
    let work = world.works.built[index];
    let mut condition = work.condition.min(WHOLE);
    let destroyed = condition <= 0;
    let day = world.tick / DAY + index as i64;
    match work.stage {
        Stage::Ruined => return,
        // By something else than wear, and past mending.
        _ if destroyed => {}
        // Half-built walls that nobody works on fall in, and are given up at last.
        Stage::Building if pressed(world) => condition -= SITE_DECAY,
        Stage::Building => condition = (condition + SITE_DECAY).min(WHOLE),
        Stage::Standing if neglected(world, index) => {
            condition -= i32::from(day % work.kind.lasts() == 0);
        }
        Stage::Standing => {
            condition -= i32::from(day % WEAR_DAYS == 0);
            let points = (WHOLE - condition).min(MENDED_A_DAY);
            let points = i64::from(points).min(*labour / MEND_MINUTES);
            let points = points.min(world.money.balance(Money::Treasury) / MEND_PENCE);
            let paid = world.money.transfer(
                Money::Treasury,
                Money::Hinterland,
                points.max(0) * MEND_PENCE,
            );
            condition += (paid / MEND_PENCE) as i32;
            *labour -= paid / MEND_PENCE * MEND_MINUTES;
        }
    }
    let condition = condition.max(0);
    world.works.built[index].condition = condition;

    let (kind, nth) = (work.kind, work.nth);
    let worn = is_worn(world, &work);
    let (event, stage) = if condition == 0 {
        let mut causes = harmed_by(world, index);
        if worn {
            causes.push(work.event);
        }
        let ruined = EventKind::WorkRuined { work: kind, nth };
        (world.emit(ruined, &causes), Stage::Ruined)
    } else if work.stands() && !worn && condition < SOUND {
        let causes = harmed_by(world, index);
        let kind = EventKind::WorkWorn { work: kind, nth };
        (world.emit(kind, &causes), Stage::Standing)
    } else if worn && condition >= MENDED {
        let mut causes = cared_for_since(world, work.event);
        causes.push(work.event);
        let kind = EventKind::WorkMended { work: kind, nth };
        (world.emit(kind, &causes), Stage::Standing)
    } else {
        return;
    };
    let tick = world.tick;
    let work = &mut world.works.built[index];
    if work.stage != stage {
        work.since = tick;
    }
    work.stage = stage;
    work.event = event;
}

/// Whether nobody sees to this work: people are hungry, or too few for so many.
fn neglected(world: &World, index: usize) -> bool {
    pressed(world) || beyond_hands(world, index)
}

/// Whether hunger leaves nobody the time for anything else: a bare store, or
/// many homes short of food. A store that is only low does not.
pub(super) fn pressed(world: &World) -> bool {
    if world.economy.store_band == StoreBand::Ample {
        return false;
    }
    let (mut homes, mut short) = (0, 0);
    for home in world.resident_households() {
        homes += 1;
        short += usize::from(home.short.is_some());
    }
    world.economy.store_band == StoreBand::Empty || short * MANY_SHORT > homes
}

fn beyond_hands(world: &World, index: usize) -> bool {
    let older = world.works.built[..index].iter().filter(|w| w.stands());
    older.count() >= world.residents.len() / PEOPLE_PER_WORK
}

/// Why this work is in a worse state than when it was last told of, never empty:
/// the lightning since then, and what keeps people from it now.
fn harmed_by(world: &World, index: usize) -> Vec<EventId> {
    let work = &world.works.built[index];
    let mut causes = Vec::new();
    // At a building site a stroke takes labour, not the walls.
    if work.stands() {
        let since = world.events.iter().rev();
        let mut since = since.take_while(|e| e.id > work.event);
        let struck = |e: &Event| matches!(e.kind, EventKind::LightningStruck { mark: Mark::Work(n) } if n as usize == index);
        causes.extend(since.find(|e| struck(e)).map(|e| e.id));
    }
    if pressed(world) {
        causes.push(world.economy.store_event);
    }
    if beyond_hands(world, index) || causes.is_empty() {
        let gone = world.events.iter().rev();
        let gone = gone.filter(|e| took_hands(e));
        causes.extend(gone.take(MAX_GONE_CITED).map(|e| e.id));
    }
    if causes.is_empty() {
        causes.push(main_haul(world));
    }
    causes
}

fn took_hands(event: &Event) -> bool {
    matches!(event.kind, EventKind::Died { .. } | EventKind::Left { .. }) && !event.approximate
}

/// What gave the village time for its works again since `worn`: a store that was
/// filled, or people who came if it was people that were missing. Nothing if it was
/// only ever a matter of days.
fn cared_for_since(world: &World, worn: EventId) -> Vec<EventId> {
    let mut causes: Vec<EventId> = recovery_since(world, worn).into_iter().collect();
    let harm = world.events.get(worn).map_or(&[][..], |e| &e.causes);
    let mut harm = harm.iter().filter_map(|c| world.events.get(*c));
    if causes.is_empty() && harm.any(took_hands) {
        causes.extend(came_since(world, worn));
    }
    causes
}

/// Who was born or came since then, the largest numbers first.
fn came_since(world: &World, since: EventId) -> Vec<EventId> {
    let mut come = world.economy.mouths_come.clone();
    come.retain(|c| c.event > since);
    come.sort_by_key(|c| (Reverse(c.amount), Reverse(c.event)));
    come.truncate(MAX_GONE_CITED);
    come.iter().map(|c| c.event).collect()
}

fn recovery_since(world: &World, since: EventId) -> Option<EventId> {
    let store = world.economy.store_event;
    let kind = world.events.get(store).map(|e| &e.kind);
    let recovered = matches!(kind, Some(EventKind::GranaryRecovered { .. }));
    (store > since && recovered).then_some(store)
}

// ---- ideas -----------------------------------------------------------------

/// Something lived through that can speak for a work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lived {
    Learnt(Lesson),
    /// Dry soil, or a low river where the fields drink from it.
    Drought,
    /// A winter that came early or stayed long, or a year colder than it should be.
    Cold,
    /// A small child died of something other than hunger.
    ChildDied,
    FeverKilled,
    /// A household could not get enough to eat.
    WentShort,
    /// Every hectare there is was under the plough.
    AllSown,
    /// Traders came to sell their grain.
    TradersCame,
}

/// Weight of one year of each.
type Reasons = &'static [(Lived, i64)];

fn reasons(kind: WorkKind) -> Reasons {
    use Lesson as L;
    use Lived::{AllSown, ChildDied, Cold, Drought, FeverKilled, Learnt, TradersCame, WentShort};
    match kind {
        WorkKind::Storehouse => &[
            (Learnt(L::StoreEmpty), 2),
            (Learnt(L::StoreLow), 1),
            (WentShort, 1),
        ],
        WorkKind::Channel => &[(Drought, 1), (Learnt(L::Heat), 1)],
        WorkKind::Mill => &[(Learnt(L::Glut), 2), (Learnt(L::Refilled), 1)],
        WorkKind::Smithy => &[
            (Learnt(L::LeftWorkless), 1),
            (Learnt(L::HungerAmidPlenty), 2),
            (Learnt(L::Glut), 1),
        ],
        WorkKind::Clearing => &[
            (AllSown, 1),
            (WentShort, 1),
            (Learnt(L::Crowded), 2),
            (Learnt(L::LeftHungry), 1),
            (Learnt(L::StockScarce), 2),
        ],
        WorkKind::Healer => &[(ChildDied, 1), (FeverKilled, 3)],
        WorkKind::Barn => &[
            (Cold, 1),
            (Learnt(L::Frost), 1),
            (Learnt(L::StockScarce), 1),
        ],
        WorkKind::Hall => &[
            (TradersCame, 1),
            (Learnt(L::LeftWorkless), 1),
            (Learnt(L::LeftAlone), 1),
            (Learnt(L::Shown), 2),
        ],
    }
}

/// What people remember, latest first, each sort once a year, and when each kind
/// of work was last thought of.
struct Lookback {
    lived: Vec<(Lived, Tick, EventId)>,
    thought_of: [Tick; WorkKind::ALL.len()],
}

/// Everything, or only what `who` can know of: what befell the whole village, and what
/// befell them or their house.
fn look_back(world: &World, who: Option<PersonId>) -> Lookback {
    let mut back = Lookback {
        lived: Vec::new(),
        thought_of: [-1; WorkKind::ALL.len()],
    };
    let year = |t: Tick| t.div_euclid(YEAR);
    let remember = |lived: &mut Vec<(Lived, Tick, EventId)>, new: (Lived, Tick, EventId)| {
        let known = |l: &&(Lived, Tick, EventId)| l.0 == new.0 && year(l.1) == year(new.1);
        if !lived.iter().any(|l| known(&l)) {
            lived.push(new);
        }
    };
    let now = world.tick;
    for m in world.customs.memories.iter().rev() {
        // The land itself is no news.
        if now - m.tick < MEMORY && m.event != EventId(0) {
            remember(&mut back.lived, (Lived::Learnt(m.lesson), m.tick, m.event));
        }
    }
    let drinks = world.homeland.profile().crop.drinks;
    let lately = world.events.iter().rev();
    for event in lately.take_while(|e| now - e.tick < MEMORY) {
        if let EventKind::IdeaCame { work } = event.kind {
            let last = &mut back.thought_of[work as usize];
            *last = (*last).max(event.tick);
        } else if who.is_none_or(|who| can_know(world, who, event))
            && let Some(lived) = taught_by(event, drinks)
        {
            remember(&mut back.lived, (lived, event.tick, event.id));
        }
    }
    back
}

fn can_know(world: &World, who: PersonId, event: &Event) -> bool {
    let home = world.person(who).household;
    let of_all = event.people.is_empty() && event.household.is_none();
    of_all || event.people.contains(&who) || event.household == Some(home)
}

fn taught_by(event: &Event, drinks: Drinks) -> Option<Lived> {
    match event.kind {
        EventKind::SoilTurned {
            band: SoilBand::Parched | SoilBand::Dry,
            ..
        } if drinks == Drinks::Soil => Some(Lived::Drought),
        EventKind::RiverTurned {
            band: RiverBand::Low,
            ..
        } if drinks == Drinks::River => Some(Lived::Drought),
        EventKind::WeatherTurned {
            regime: Regime::Cold,
        } => Some(Lived::Cold),
        EventKind::WinterCame { days_late } if days_late <= -HARD_WINTER_DAYS => Some(Lived::Cold),
        EventKind::WinterEnded { days_late } if days_late >= HARD_WINTER_DAYS => Some(Lived::Cold),
        EventKind::Died {
            reason: DeathReason::Fever,
            ..
        } if !event.approximate => Some(Lived::FeverKilled),
        EventKind::Died {
            reason: DeathReason::Misfortune,
            age,
        } if age < CHILD_UNDER_AGE && !event.approximate => Some(Lived::ChildDied),
        EventKind::CaravanCame { .. } => Some(Lived::TradersCame),
        EventKind::HouseholdShort { .. } => Some(Lived::WentShort),
        EventKind::FieldsSown { ha, of_ha } if ha >= of_ha => Some(Lived::AllSown),
        _ => None,
    }
}

/// The works people would listen to `who` about: a good part of what they need has been
/// lived through, as far as `who` can know. With the event that says most for each.
pub(super) fn talked_of(world: &World, who: PersonId) -> Vec<(WorkKind, EventId)> {
    if !world.builds() {
        return Vec::new();
    }
    let back = look_back(world, Some(who));
    let needs = &world.homeland.profile().building.needs;
    let waits = world.works.idea.map(|i| i.kind);
    let open = WorkKind::ALL
        .into_iter()
        .filter(|kind| next_of(world, *kind).is_some() && waits != Some(*kind));
    let talked = open.filter_map(|kind| {
        let (speaks, told) = counted(&back, kind, back.thought_of[kind as usize]);
        let enough = speaks * 1000 / needs[kind as usize] >= TALKED_OF;
        Some((kind, *told.first().filter(|_| enough)?))
    });
    talked.collect()
}

/// An idea that somebody spoke for by the player's choice.
fn heed(world: &mut World) {
    let Some((person, kind, because)) = life::spoken_for(world) else {
        return;
    };
    if let Some(lives) = &mut world.lives {
        lives.drop_will(person, |c| c == Choice::SpeakForWork(kind));
    }
    if next_of(world, kind).is_none() {
        return;
    }
    let event = world.emit_person(EventKind::IdeaCame { work: kind }, &[because], person);
    world.works.idea = Some(Idea {
        kind,
        person,
        since: world.tick,
        event,
    });
}

fn think(world: &mut World) {
    let works = &world.works;
    if works.idea.is_some() || works.sites() == Sites::Building || !works.burnt.is_empty() {
        return;
    }
    heed(world);
    if world.works.idea.is_some() {
        return;
    }
    let now = world.tick;
    if now < SETTLING {
        return;
    }
    let back = look_back(world, None);
    let latest = back.thought_of.iter().copied().max().unwrap_or(-1);
    if latest >= 0 && now - latest < BETWEEN_IDEAS {
        return;
    }
    let needs = &world.homeland.profile().building.needs;
    let mut best: Option<(i64, WorkKind, Vec<EventId>)> = None;
    for kind in WorkKind::ALL {
        if next_of(world, kind).is_none() || shunned(world, kind) {
            continue;
        }
        let since = back.thought_of[kind as usize];
        let (speaks, told) = counted(&back, kind, since);
        // Of what it needs, so that the most pressing work comes first.
        let share = speaks * 1000 / needs[kind as usize];
        if share >= 1000 && best.as_ref().is_none_or(|b| share > b.0) {
            best = Some((share, kind, told));
        }
    }
    let Some((_, kind, causes)) = best else {
        return;
    };
    let could = champions(world, kind, &causes);
    let Some((person, decided)) = ties::spokesman(world, &could) else {
        return;
    };
    let event = world.emit_person(EventKind::IdeaCame { work: kind }, &causes, person);
    if person != could[0] {
        let causes: Vec<EventId> = [event].into_iter().chain(decided).collect();
        let kind = EventKind::IdeaPassedOver { work: kind };
        let home = Some(world.person(could[0]).household);
        let people = [could[0], person];
        let tick = world.tick;
        world.events.push(tick, kind, &causes, &people, home, false);
    }
    world.works.idea = Some(Idea {
        kind,
        person,
        since: now,
        event,
    });
}

/// How much was lived through after `since` that speaks for this work, and the
/// events that did most to say so: of what counted most first, then the latest.
fn counted(back: &Lookback, kind: WorkKind, since: Tick) -> (i64, Vec<EventId>) {
    let because = reasons(kind);
    let after = || back.lived.iter().filter(|l| l.1 > since);
    let sum = |lived: Lived, weight: i64| weight * after().filter(|l| l.0 == lived).count() as i64;
    let mut by_weight: Vec<(i64, Lived)> = because.iter().map(|(l, w)| (sum(*l, *w), *l)).collect();
    by_weight.sort_by_key(|(sum, _)| Reverse(*sum));
    let told = by_weight
        .iter()
        .flat_map(|(_, lived)| after().filter(|l| l.0 == *lived))
        .map(|l| l.2);
    let told = told.take(MAX_LIVED_CITED).collect();
    (by_weight.iter().map(|(sum, _)| sum).sum(), told)
}

/// Who could think of it: those it touches, whom it touches most first.
fn champions(world: &World, kind: WorkKind, causes: &[EventId]) -> Vec<PersonId> {
    let heard = |p: &PersonId| {
        let person = world.person(*p);
        let age = person.age(world.tick);
        person.is_resident()
            && person.weak.is_none()
            && (CHAMPION_AGES.0..=CHAMPION_AGES.1).contains(&age)
    };
    // Those who lived through it, or who are closest to them.
    let touched = causes
        .iter()
        .filter_map(|c| world.events.get(*c))
        .flat_map(|e| &e.people);
    let kin = touched.flat_map(|p| {
        let person = world.person(*p);
        let parents = [person.mother, person.father].into_iter().flatten();
        let children = world.people.iter().filter(move |c| {
            matches!(c.mother, Some(m) if m == *p) || matches!(c.father, Some(f) if f == *p)
        });
        [*p].into_iter()
            .chain(parents)
            .chain(children.map(|c| c.id))
    });
    let mut touched: Vec<PersonId> = Vec::new();
    for person in kin.filter(heard) {
        if !touched.contains(&person) {
            touched.push(person);
        }
        // Without ties the first is the one.
        if world.ties.is_none() {
            break;
        }
    }
    if !touched.is_empty() {
        return touched;
    }
    let trades: &[Occupation] = match kind {
        WorkKind::Channel | WorkKind::Clearing | WorkKind::Mill => {
            &[Occupation::Farmer, Occupation::Hunter, Occupation::Herder]
        }
        WorkKind::Barn => &[Occupation::Herder, Occupation::Hunter, Occupation::Farmer],
        WorkKind::Smithy => &[Occupation::Crafter, Occupation::Farmer],
        WorkKind::Hall => &[Occupation::Crafter, Occupation::Woodcutter],
        WorkKind::Storehouse | WorkKind::Healer => &[Occupation::Elder],
    };
    let mut dice = world.dice("idea");
    let adults: Vec<PersonId> = world.residents.iter().copied().filter(heard).collect();
    for trade in trades {
        let of_trade = adults.iter().copied();
        let of_trade: Vec<_> = of_trade
            .filter(|p| world.person(*p).occupation == *trade)
            .collect();
        if !of_trade.is_empty() {
            return drawn_first(of_trade, &mut dice);
        }
    }
    if adults.is_empty() {
        return adults;
    }
    drawn_first(adults, &mut dice)
}

fn drawn_first(mut people: Vec<PersonId>, dice: &mut Dice) -> Vec<PersonId> {
    let drawn = *dice.pick(&people);
    people.retain(|p| *p != drawn);
    people.insert(0, drawn);
    people
}

// ---- beginning -------------------------------------------------------------

/// Which of a kind can be begun: a ruin, or the next that never was.
fn next_of(world: &World, kind: WorkKind) -> Option<u32> {
    let can = |nth: &u32| {
        let work = world.works.get(kind, *nth);
        work.is_none_or(|w| w.stage == Stage::Ruined)
    };
    let mut free = (0..kind.most()).filter(can);
    let ruin = free.clone().find(|n| world.works.get(kind, *n).is_some());
    ruin.or_else(|| free.next())
}

fn price(world: &World, kind: WorkKind, nth: u32) -> Cost {
    let here = &world.homeland.profile().building;
    let ruin = world.works.get(kind, nth).is_some();
    let of_new = if ruin { RUIN_PERCENT } else { 100 };
    let Cost { pence, minutes } = kind.cost();
    Cost {
        pence: pence * here.pence_percent * of_new / 10_000,
        minutes: minutes * here.toil_percent * of_new / 10_000,
    }
}

/// What the idea there is waits for. `None` without an idea, and when nothing is
/// in its way: then it is begun, or dropped if there is no more room for its kind,
/// as the month ends.
pub fn waits_for(world: &World) -> Option<Wait> {
    let idea = world.works.idea?;
    let nth = next_of(world, idea.kind)?;
    if shunned(world, idea.kind) {
        return Some(Wait::Shunned);
    }
    if !world.works.burnt.is_empty() {
        return Some(Wait::Homes);
    }
    if let Some(work) = world.works.under_way() {
        let (kind, nth) = (work.kind, work.nth);
        return Some(Wait::Work { kind, nth });
    }
    if shrines::under_way(world).is_some() {
        return Some(Wait::Shrine);
    }
    if pressed(world) {
        return Some(Wait::Hunger);
    }
    let spare = spare_hands(world);
    if spare < 0 {
        let people = spare.unsigned_abs() as usize;
        return Some(Wait::Hands { people });
    }
    let held = world.money.balance(Money::Treasury);
    let pence = PURSES * price(world, idea.kind, nth).pence - held;
    (pence > 0).then_some(Wait::Money { pence })
}

/// What an idea had to wait for, now that nothing is in its way.
fn made_way(world: &World, idea: EventId, since: Tick) -> Vec<EventId> {
    // They ask themselves once a month, so the last hindrance went within this one.
    let lately = world.events.iter().rev();
    let mut lately = lately.take_while(|e| e.id > idea && world.tick - e.tick <= MONTH);
    let cleared = lately.find(|e| {
        matches!(
            e.kind,
            EventKind::WorkFinished { .. }
                | EventKind::ShrineFinished { .. }
                | EventKind::ShrineRuined { .. }
                | EventKind::HouseRebuilt
                | EventKind::GranaryRecovered { .. }
        )
    });
    if let Some(cleared) = cleared {
        return vec![cleared.id];
    }
    if world.tick - since < WAITED {
        return Vec::new();
    }
    let come = world.economy.mouths_come.iter();
    let come = come.filter(|c| c.event > idea && world.tick - c.tick <= MONTH);
    if spare_hands(world) < come.map(|c| c.amount).sum() {
        return came_since(world, idea);
    }
    // Then it was the money, which food brings, or homes that went short.
    let haul = Some(main_haul(world)).filter(|h| *h > idea);
    recovery_since(world, idea).or(haul).into_iter().collect()
}

/// How many people there are beyond those it takes to keep up one work more.
fn spare_hands(world: &World) -> i64 {
    let wanted = FEWEST.max(PEOPLE_PER_WORK * (world.works.standing().count() + 1));
    world.residents.len() as i64 - wanted as i64
}

fn begin(world: &mut World) {
    let Some(idea) = world.works.idea else {
        return;
    };
    let next = next_of(world, idea.kind);
    let Some(nth) = next.filter(|_| world.tick - idea.since < PATIENCE) else {
        world.works.idea = None;
        return;
    };
    if waits_for(world).is_some() {
        return;
    }
    let cost = price(world, idea.kind, nth);
    let mut causes = vec![idea.event];
    causes.extend(made_way(world, idea.event, idea.since));
    let pence = world
        .money
        .transfer(Money::Treasury, Money::Hinterland, cost.pence);
    let work = idea.kind;
    let begun = EventKind::WorkBegun { work, nth, pence };
    // Who had the idea may be gone by now.
    let event = if world.person(idea.person).is_resident() {
        world.emit_person(begun, &causes, idea.person)
    } else {
        world.emit(begun, &causes)
    };
    let work = Work {
        kind: work,
        nth,
        stage: Stage::Building,
        since: world.tick,
        condition: WHOLE,
        done: 0,
        wanted: cost.minutes,
        champion: Some(idea.person),
        begun: event,
        event,
    };
    let built = &mut world.works.built;
    match built
        .iter_mut()
        .find(|w| (w.kind, w.nth) == (work.kind, nth))
    {
        Some(ruin) => *ruin = work,
        None => built.push(work),
    }
    world.works.idea = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::HOUR;
    use crate::commands::Command;
    use crate::customs::Tradition;
    use crate::homeland::Homeland;
    use crate::ledger::Food;
    use crate::people::{Activity, Place};
    use crate::sim::Sim;
    use crate::works::Burnt;

    fn found(land: Homeland, seed: u64, tradition: Tradition, years: i64) -> World {
        let mut sim = Sim::found_with(land, seed, tradition);
        sim.advance_years(years);
        sim.into_world()
    }

    /// A sound work, as if finished today.
    fn give(world: &mut World, kind: WorkKind) -> usize {
        let event = world.emit(
            EventKind::WorkBegun {
                work: kind,
                nth: 0,
                pence: 0,
            },
            &[EventId(0)],
        );
        world.works.built.push(Work {
            kind,
            nth: 0,
            stage: Stage::Standing,
            since: world.tick,
            condition: WHOLE,
            done: 1,
            wanted: 1,
            champion: None,
            begun: event,
            event,
        });
        world.works.built.len() - 1
    }

    fn whisper(world: &mut World, kind: WorkKind) -> EventId {
        let adult = |p: &&PersonId| world.person(**p).age(world.tick) >= 20;
        let person = *world.residents.iter().find(adult).unwrap();
        let event = world.emit_person(EventKind::IdeaCame { work: kind }, &[EventId(0)], person);
        world.works.idea = Some(Idea {
            kind,
            person,
            since: world.tick,
            event,
        });
        event
    }

    fn news(world: &World, since: usize) -> Vec<Event> {
        world.events.iter().skip(since).cloned().collect()
    }

    /// Days in which only the works system runs.
    fn days(world: &mut World, days: i64, labour: i64) {
        for _ in 0..days {
            world.tick += DAY;
            world.works.labour = labour;
            Works::run(world);
        }
    }

    // ---- W3: what is cited -------------------------------------------------

    /// What happened to works since then, with its causes.
    fn told(world: &World, since: usize) -> Vec<(EventKind, Vec<EventId>)> {
        let news = news(world, since).into_iter();
        let of_works = news.filter(|e| {
            matches!(
                e.kind,
                EventKind::WorkWorn { .. }
                    | EventKind::WorkMended { .. }
                    | EventKind::WorkRuined { .. }
                    | EventKind::WorkBegun { .. }
            )
        });
        of_works.map(|e| (e.kind, e.causes)).collect()
    }

    #[test]
    fn what_lightning_wore_is_mended_without_thanks_to_the_newborn() {
        let mut world = found(Homeland::Valley, 3, Tradition::Living, 1);
        let hall = give(&mut world, WorkKind::Hall);
        world.economy.store_band = StoreBand::Ample;
        let since = world.events.len();
        let mark = Mark::Work(hall as u32);
        let stroke = world.emit(EventKind::LightningStruck { mark }, &[EventId(0)]);
        world.works.built[hall].condition = SOUND;
        days(&mut world, 5, 0);
        let born = world.emit(EventKind::Born, &[EventId(0)]);
        world.note_mouths_come(1, born);
        days(&mut world, 300, 10_000);
        let told = told(&world, since);
        let [(worn, harm), (mended, care)] = &told[..] else {
            panic!("{told:?}");
        };
        assert!(matches!(worn, EventKind::WorkWorn { .. }));
        assert_eq!(harm, &[stroke]);
        assert!(matches!(mended, EventKind::WorkMended { .. }));
        assert_eq!(care.len(), 1, "only the wear itself: {care:?}");
    }

    #[test]
    fn ruin_names_the_hunger_and_not_only_the_lightning() {
        let mut world = found(Homeland::Valley, 3, Tradition::Living, 1);
        let hall = give(&mut world, WorkKind::Hall);
        world.economy.store_band = StoreBand::Empty;
        let since = world.events.len();
        let mark = Mark::Work(hall as u32);
        let stroke = world.emit(EventKind::LightningStruck { mark }, &[EventId(0)]);
        world.works.built[hall].condition = SOUND;
        days(&mut world, WorkKind::Hall.lasts() + 1, 0);
        let told = told(&world, since);
        assert_eq!(told[0].1, [stroke, world.economy.store_event]);
        // A building site only loses labour to a stroke: its walls fall to neglect.
        world.works.built[hall].stage = Stage::Building;
        world.works.built[hall].condition = 1;
        let since = world.events.len();
        world.emit(EventKind::LightningStruck { mark }, &[EventId(0)]);
        days(&mut world, 1, 0);
        let told = self::told(&world, since);
        let (ruined, harm) = &told[0];
        assert!(matches!(ruined, EventKind::WorkRuined { .. }));
        assert_eq!(harm[0], world.economy.store_event);
    }

    #[test]
    fn what_waited_for_a_work_names_its_finishing() {
        let mut world = found(Homeland::Valley, 3, Tradition::Living, 1);
        world.economy.store_band = StoreBand::Ample;
        let barn = give(&mut world, WorkKind::Barn);
        world.works.built[barn].stage = Stage::Building;
        world.works.built[barn].wanted = 1_000_000;
        world.works.built[barn].done = 0;
        let idea = whisper(&mut world, WorkKind::Hall);
        let give = 100 * world.money.balance(Money::Treasury);
        world
            .money
            .transfer(Money::Hinterland, Money::Treasury, give);
        let since = world.events.len();
        days(&mut world, 40, 0);
        assert_eq!(told(&world, since), [], "the barn is in the way");
        days(&mut world, 1, 2_000_000);
        days(&mut world, 30, 0);
        let finished = news(&world, since);
        let finished = finished.iter().find(|e| {
            let kind = WorkKind::Barn;
            matches!(e.kind, EventKind::WorkFinished { work, .. } if work == kind)
        });
        let told = told(&world, since);
        assert!(matches!(told[0].0, EventKind::WorkBegun { .. }));
        assert_eq!(told[0].1, [idea, finished.expect("finished").id]);
        assert_eq!(makers(&world, &[WorkKind::Barn, WorkKind::Hall]).len(), 1);
    }

    // ---- W4: what each kind is worth ---------------------------------------

    /// The number a work is for.
    #[derive(Clone, Copy, Debug)]
    enum Measure {
        Spoiled,
        Harvested,
        /// The same, in three years of drought from now on.
        HarvestedInDrought,
        /// Food brought in for each hour of those who bring it.
        FoodAnHour,
        SownHa,
        DeathsOfMishap,
        /// Animals alive in the herds, day by day.
        HerdKept,
        Earned,
    }

    const YEARS_AFTER: i64 = 20;
    /// Harvest with a sound mill, permille.
    const MILLED: i64 = 1_060;

    fn measure(world: World, what: Measure) -> f64 {
        let start = world.events.len();
        let spoiled = world.food.volume(Food::Spoiled);
        let mut sim = Sim::from_world(world);
        let mut sum = 0.0;
        let mut hours = 0.0;
        let years = if let Measure::HarvestedInDrought = what {
            sim.apply(Command::Drought { years: 3 });
            3
        } else {
            YEARS_AFTER
        };
        for _ in 0..years * YEAR / DAY {
            sim.advance(DAY / 2);
            let w = sim.world();
            let feeding = |p: &&PersonId| {
                let p = w.person(**p);
                p.occupation.feeds() && p.activity == Activity::Working
            };
            hours += w.residents.iter().filter(feeding).count() as f64;
            sim.advance(DAY / 2);
            if let Measure::HerdKept = what {
                sum += sim.world().livings.stocks[0].grams;
            }
            if let Measure::Earned = what {
                let homes = sim.world().resident_households();
                let (homes, income) = homes.fold((0, 0), |(n, sum), h| (n + 1, sum + h.income));
                sum += income as f64 / f64::from(homes.max(1));
            }
        }
        let w = sim.world();
        let events = w.events.iter().skip(start);
        match what {
            Measure::Earned | Measure::HerdKept => return sum,
            Measure::Spoiled => return (w.food.volume(Food::Spoiled) - spoiled) as f64,
            _ => {}
        }
        for e in events {
            sum += match (what, &e.kind) {
                (
                    Measure::Harvested | Measure::HarvestedInDrought | Measure::FoodAnHour,
                    EventKind::HarvestDone { grams, .. },
                )
                | (Measure::FoodAnHour, EventKind::FoodWon { grams, .. }) => *grams as f64,
                (Measure::SownHa, EventKind::FieldsSown { ha, .. }) => f64::from(*ha),
                (
                    Measure::DeathsOfMishap,
                    EventKind::Died {
                        reason: DeathReason::Misfortune,
                        ..
                    },
                ) if !e.approximate => 1.0,
                _ => 0.0,
            };
        }
        match what {
            Measure::FoodAnHour => sum / hours,
            _ => sum,
        }
    }

    /// How much the number changes with the work, permille, over the same worlds.
    fn effect(land: Homeland, kind: WorkKind, what: Measure) -> i64 {
        let of_seed = |seed: u64| {
            let without = found(land, seed, Tradition::Fixed, 10);
            let mut with = without.clone();
            give(&mut with, kind);
            (measure(without, what), measure(with, what))
        };
        let runs: Vec<(f64, f64)> = std::thread::scope(|s| {
            // Two at a time: the machine is shared.
            let half = |seeds: std::ops::RangeInclusive<u64>| {
                s.spawn(move || seeds.map(of_seed).collect::<Vec<_>>())
            };
            let halves = [half(1..=4), half(5..=8)];
            let runs = halves.into_iter();
            runs.flat_map(|r| r.join().expect("ran")).collect()
        });
        let without: f64 = runs.iter().map(|r| r.0).sum();
        let with: f64 = runs.iter().map(|r| r.1).sum();
        ((with / without - 1.0) * 1000.0) as i64
    }

    #[test]
    fn w4_every_work_moves_the_number_it_is_for() {
        use Homeland::{Desert, Snow, Valley};
        let expected = [
            (Valley, WorkKind::Storehouse, Measure::Spoiled, -1),
            (Desert, WorkKind::Channel, Measure::HarvestedInDrought, 1),
            (Valley, WorkKind::Mill, Measure::Harvested, 1),
            // Where hands are what is short; in the woods the game is.
            (Snow, WorkKind::Smithy, Measure::FoodAnHour, 1),
            (Valley, WorkKind::Clearing, Measure::SownHa, 1),
            (Valley, WorkKind::Healer, Measure::DeathsOfMishap, -1),
            (Snow, WorkKind::Barn, Measure::HerdKept, 1),
            (Valley, WorkKind::Hall, Measure::Earned, 1),
        ];
        let mut failed = Vec::new();
        for (land, kind, what, way) in expected {
            let permille = effect(land, kind, what);
            println!(
                "{kind:?} in {land}: {what:?} {:+.1} %",
                permille as f64 / 10.0
            );
            if permille * way < 50 {
                failed.push((land, kind));
            }
        }
        assert!(failed.is_empty(), "too little effect: {failed:?}");
    }

    // ---- the rules ---------------------------------------------------------

    fn stage_of(world: &World, kind: WorkKind) -> Option<Stage> {
        world.works.get(kind, 0).map(|w| w.stage)
    }

    #[test]
    fn works_begin_with_a_whispered_idea_and_take_labour_and_money() {
        for land in Homeland::ALL {
            let mut world = found(land, 3, Tradition::Living, 1);
            world
                .money
                .transfer(Money::Hinterland, Money::Treasury, 2_000_000);
            let idea = whisper(&mut world, WorkKind::Hall);
            let treasury = world.money.balance(Money::Treasury);
            let since = world.events.len();
            days(&mut world, MONTH / DAY, 0);
            let begun = news(&world, since);
            let begun = begun.iter().find_map(|e| match e.kind {
                EventKind::WorkBegun { work, pence, .. } => Some((work, pence, e.causes[0])),
                _ => None,
            });
            let (work, pence, cause) = begun.expect("it was affordable");
            assert_eq!((work, cause), (WorkKind::Hall, idea), "{land}");
            let told = world
                .events
                .get(world.works.built[0].begun)
                .expect("logged");
            let champion = world.works.built[0].champion.expect("somebody's idea");
            assert_eq!(told.people, [champion]);
            assert!(pence > 0);
            assert_eq!(world.money.balance(Money::Treasury), treasury - pence);
            assert_eq!(world.works.idea, None);

            // Without anybody at the site nothing gets done.
            days(&mut world, 100, 0);
            assert_eq!(stage_of(&world, WorkKind::Hall), Some(Stage::Building));
            let wanted = world.works.built[0].wanted;
            days(&mut world, 1, wanted);
            assert_eq!(stage_of(&world, WorkKind::Hall), Some(Stage::Standing));
            assert_eq!(world.audit(), Vec::<String>::new());
        }
    }

    #[test]
    fn works_wait_for_money_and_are_forgotten_in_the_end() {
        let mut world = found(Homeland::Valley, 3, Tradition::Living, 1);
        whisper(&mut world, WorkKind::Mill);
        let all = world.money.balance(Money::Treasury);
        world
            .money
            .transfer(Money::Treasury, Money::Hinterland, all);
        days(&mut world, YEAR / DAY, 0);
        assert!(world.works.idea.is_some() && world.works.built.is_empty());
        let asked = PURSES * price(&world, WorkKind::Mill, 0).pence;
        assert_eq!(waits_for(&world), Some(Wait::Money { pence: asked }));
        days(&mut world, PATIENCE / DAY, 0);
        let whispered = |i: Idea| i.kind == WorkKind::Mill;
        assert!(!world.works.idea.is_some_and(whispered));
        assert!(world.works.built.is_empty());
    }

    #[test]
    fn works_say_what_an_idea_waits_for() {
        let mut world = found(Homeland::Valley, 3, Tradition::Living, 1);
        world
            .money
            .transfer(Money::Hinterland, Money::Treasury, 2_000_000);
        assert_eq!(waits_for(&world), None, "no idea");
        whisper(&mut world, WorkKind::Hall);
        assert_eq!(waits_for(&world), None, "nothing in its way");

        let mut small = world.clone();
        small.residents.truncate(FEWEST - 7);
        assert_eq!(waits_for(&small), Some(Wait::Hands { people: 7 }));

        let mut hungry = world.clone();
        hungry.economy.store_band = StoreBand::Empty;
        assert_eq!(waits_for(&hungry), Some(Wait::Hunger));

        let index = give(&mut world, WorkKind::Mill);
        world.works.built[index].stage = Stage::Building;
        let (kind, nth) = (WorkKind::Mill, 0);
        assert_eq!(waits_for(&world), Some(Wait::Work { kind, nth }));
        world.works.burnt.push(Burnt {
            plot: 0,
            left: 1,
            event: EventId(1),
        });
        assert_eq!(waits_for(&world), Some(Wait::Homes));
    }

    #[test]
    fn works_burnt_homes_come_first_whatever_the_ways() {
        for tradition in [Tradition::Living, Tradition::Fixed] {
            let mut world = found(Homeland::Woods, 2, tradition, 1);
            let home = world.resident_households().next().expect("homes");
            let (id, plot) = (home.id, home.plot.expect("lives somewhere"));
            // Any event will do for what burned it.
            let event = EventId(1);
            world.works.burnt.push(Burnt {
                plot,
                left: 1_000,
                event,
            });
            assert_eq!(world.works.sites(), Sites::Homes);
            days(&mut world, 1, 600);
            assert_eq!(world.works.burnt[0].left, 400);
            let since = world.events.len();
            days(&mut world, 1, 600);
            assert!(world.works.burnt.is_empty());
            let rebuilt = news(&world, since);
            let rebuilt = rebuilt.iter().find(|e| e.kind == EventKind::HouseRebuilt);
            let rebuilt = rebuilt.expect("it stands again");
            assert_eq!(
                (&rebuilt.causes[..], rebuilt.household),
                (&[event][..], Some(id))
            );
        }
    }

    #[test]
    fn works_wear_out_unless_cared_for_and_stand_any_harm() {
        let mut world = found(Homeland::Valley, 3, Tradition::Living, 1);
        let index = give(&mut world, WorkKind::Mill);
        days(&mut world, YEAR / DAY, 100_000);
        assert!(world.works.built[index].condition > 990);
        assert_eq!(world.works.gains().harvest, MILLED);

        // Worn by fire: it gives less, and is mended.
        world.works.built[index].condition = 100;
        let since = world.events.len();
        days(&mut world, 1, 0);
        assert!(world.works.gains().harvest < MILLED);
        days(&mut world, 2 * YEAR / DAY, 100_000);
        let told: Vec<_> = news(&world, since).into_iter().map(|e| e.kind).collect();
        let (work, nth) = (WorkKind::Mill, 0);
        assert!(told.contains(&EventKind::WorkWorn { work, nth }));
        assert!(told.contains(&EventKind::WorkMended { work, nth }));

        for harm in [0, -50, i32::MIN] {
            let mut world = world.clone();
            world.works.built[index].condition = harm;
            days(&mut world, 1, 100_000);
            assert_eq!(world.works.built[index].stage, Stage::Ruined);
            assert_eq!(world.works.built[index].condition, 0);
            assert_eq!(world.works.built[index].use_left(), 0);
        }
        world.works.built[index].condition = i32::MAX;
        days(&mut world, 1, 0);
        assert!(world.works.built[index].condition <= WHOLE);
    }

    #[test]
    fn works_get_no_hands_but_those_who_can_be_spared() {
        let mut sim = Sim::found(Homeland::Valley, 3);
        whisper_to(&mut sim);
        let mut at_site = 0;
        for _ in 0..2 * YEAR / HOUR {
            sim.advance(HOUR);
            let world = sim.world();
            let farming = world.agriculture.stage != FieldStage::Fallow;
            for id in &world.residents {
                let person = world.person(*id);
                if person.place == Place::Site {
                    at_site += 1;
                    assert_eq!(person.activity, Activity::Working);
                    assert!(!farming || person.occupation != Occupation::Farmer);
                }
            }
        }
        assert!(at_site > 0, "nobody ever built");
    }

    fn whisper_to(sim: &mut Sim) {
        let mut world = sim.world().clone();
        whisper(&mut world, WorkKind::Smithy);
        *sim = Sim::from_world(world);
    }
}
