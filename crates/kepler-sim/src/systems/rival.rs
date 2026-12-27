//! The rival: a god that wants the same people as the player.
//!
//! Runs daily after everything else, on what the day has brought, and does nothing
//! in a world without gods or once it is forgotten. It owns nothing. It acts
//! only through `commands::act(world, God::Rival, command, causes)`: the commands of
//! the player at the same prices, out of its favour in this land, logged as
//! `RivalDeed` with what moved it as the causes.
//!
//! It must know nothing that a player cannot see, so it reads the world as it stands
//! and the log, never the seed or dice of other systems, and nothing of what the
//! player has left to spend. Its luck is its own stream of dice.
//!
//! Its [`Character`] comes from the world's seed and is nowhere stored. What it sees
//! becomes a list of things it might do, each with what moved it: help where people
//! suffer, frighten those who follow the player, answer what the player did, court
//! a village where the player is weak, send a dream that puts its name on a good deed
//! in a story that many know. It keeps favour back for need, waits at
//! least [`BETWEEN_DEEDS`] and then for a day that suits it. It frightens only a
//! village that has people and food to spare, because it wants believers.
//!
//! Like a player it learns from the feed when a deed counts: soon after people have
//! prayed to it they will know who answered, and soon after they have prayed to the
//! other they will thank the other. While it is losing it holds no favour back, but
//! does its good deeds only when it was asked.

use std::mem::discriminant;

use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::commands::{Command, Mark, act};
use crate::dice::Dice;
use crate::events::EventKind;
use crate::gods::{BELIEVES, Beliefs, Feeling, God, Gods, Shrine, price};
use crate::ids::{EventId, PersonId};
use crate::people::Occupation;
use crate::systems::System;
use crate::systems::tales::leaves;
use crate::tales::{Held, Slot, Tale, TaleId};
use crate::ties;
use crate::works::{Stage, WorkKind};
use crate::world::{FieldStage, RiverBand, SoilBand, StoreBand, World};

/// Least time between two of its deeds in one land.
pub const BETWEEN_DEEDS: Tick = 20 * DAY;
/// So many of its last deeds people still have before their eyes, and for so long.
const REPEATS: usize = 6;
const IN_MEMORY: Tick = 5 * YEAR;
/// A rival less kind than this rules by fear: it strikes until its village dreads it
/// this much, mean permille, and gives little.
const CRUEL: u32 = 400;
const DREAD: i32 = 550;
const SELDOM: u64 = 4;
/// Where fewer than one in so many hold with the player, the rival has won. Once they
/// have built for it too, it does no more than a deed a year.
const OPPOSED: usize = 10;
/// How long a deed of the player is still worth an answer.
const ANSWERABLE: Tick = 2 * MONTH;
/// Least time between two droughts, cold spells or fevers of its own.
const BETWEEN_HARSH_YEARS: Tick = 10 * YEAR;
/// What is this pressing is done out of the last of its favour.
const URGENT: u32 = 700;
/// Least chance a day that it takes up a deed of the player.
const ANSWERING: f64 = 0.08;
/// How long after a prayer to it an answer is still one, and how long people who have
/// prayed to the player think of the player first.
const PRAYER_FRESH: Tick = 6 * DAY;
const THINK_OF_OTHER: Tick = 12 * DAY;
/// While people prayed to it within so long, it saves its presents for their prayers,
/// unless it is [`RICH`].
const STILL_PRAYED_TO: Tick = 7 * MONTH;
/// Favour it then keeps back for the next one, unless something is pressing.
const FOR_A_PRAYER: i64 = 100;
/// From this much favour on it need not wait for a prayer to be generous.
const RICH: i64 = 250;
/// It frightens only when it holds so many times the price.
const PLENTY: i64 = 2;
/// A village with fewer people than this can do with more.
const SMALL: usize = 250;
/// Fewest people a village has that it frightens, and that it sends a fever to.
const FRIGHTENED: usize = 60;
const FEVERED: usize = 150;
const FAVOUR_PER_TONNE: i64 = 8;
const POUNDS_PER_FAVOUR: i64 = 5;
/// Hunger that its last gift of grain did not end is nothing that another would end.
const BETWEEN_RELIEFS: Tick = 6 * MONTH;
/// One in so many has to know a story for it to care whose name is in it.
const WELL_KNOWN: usize = 3;
/// Days of bread a gift is meant to cover in need.
const RELIEF_DAYS: i64 = 30;
/// Least favour worth spending on a present, and most grain and silver in any gift, in
/// tonnes and pounds: a village fed for nothing soon has more people than fields. A
/// present to a large village may be so many days of bread, or pounds a head.
const LEAST_GIFT: i64 = 48;
const MOST_GRAIN: i64 = 8;
const MOST_SILVER: i64 = 500;
const PRESENT_DAYS: i64 = 10;
const SILVER_EACH: i64 = 1;

pub struct Rival;

impl System for Rival {
    const NAME: &'static str = "rival";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let now = world.tick;
        let Some(gods) = &world.gods else { return };
        let standing = gods.of(God::Rival);
        if standing.lost.is_some() || world.residents.is_empty() {
            return;
        }
        // With hardly anybody left to win from the player, and a shrine of its own, it
        // has all it wants and only sees to it that they do not forget it.
        let heads = world.residents.len();
        let unopposed = gods.believers(God::You) * OPPOSED < heads;
        let honoured = |s: &Shrine| s.god == God::Rival && s.stage == Stage::Standing;
        let content = unopposed
            && gods.believers(God::Rival) * 2 >= heads
            && gods.shrines.iter().any(honoured);
        let pause = if content { YEAR } else { BETWEEN_DEEDS };
        if standing.last_deed.is_some_and(|(t, _)| now - t < pause) {
            return;
        }
        let character = Character::of(world.seed);
        let mut dice = world.dice("rival");
        // Whether today is a day for anything, and whether for what can wait.
        // A deed of the player is not left lying for long.
        let prayer = unanswered(world, gods);
        let eager = match (prayer, to_answer(world, gods)) {
            (Some(_), _) => character.eagerness.max(character.heeds()),
            (_, Some(_)) => character.eagerness.max(ANSWERING),
            _ => character.eagerness,
        };
        let (stirred, luck) = (dice.chance(0.2), dice.unit());
        let idle = luck < eager;
        // It would have let the day pass, had it not been asked or provoked.
        let hurried = idle && luck >= character.eagerness;
        if !stirred && !idle {
            return;
        }
        let held = gods.of(God::Rival).held();
        let mut wants = Vec::new();
        look(world, gods, &character, &mut dice, &mut wants);
        let losing = losing(gods);
        let reserve = if losing { 0 } else { character.reserve };
        let cruel = character.is_cruel();
        // One that rules by fear keeps nothing back for prayers.
        let saves =
            !cruel && prayer.is_none() && prayed(world, God::Rival, STILL_PRAYED_TO).is_some();
        let reserve = if saves {
            reserve.max(FOR_A_PRAYER)
        } else {
            reserve
        };
        // Who follows the player thanks the player, unless they have just asked it.
        let rich = held >= RICH;
        let taken = !rich
            && prayer.is_none()
            && (losing && saves || prayed(world, God::You, THINK_OF_OTHER).is_some());
        wants.retain(|w| {
            let urgent = w.score >= URGENT;
            let spare = if urgent { 0 } else { reserve };
            let day = if urgent { stirred } else { idle };
            let credited = !taken || harms(w.command);
            let costs = price(&w.command);
            let plenty = !harms(w.command) || cruel || costs * PLENTY <= held;
            day && credited && plenty && costs <= held - spare && !w.causes.is_empty()
        });
        // Who would rather be dreaded gives only to those who pray, as long as somebody
        // does not fear it enough.
        if cruel && prayer.is_none() && wants.iter().any(|w| harms(w.command)) {
            wants.retain(|w| harms(w.command));
        }
        // A prayer comes first, then a deed to answer.
        let deed = to_answer(world, gods).map(|a| a.1);
        let hurried_by = prayer.map(|p| p.0).or(deed).filter(|_| hurried);
        for first in [prayer.map(|p| p.0), deed].into_iter().flatten() {
            if wants.iter().any(|w| w.causes.contains(&first)) {
                wants.retain(|w| w.causes.contains(&first));
                break;
            }
        }
        // The same again is less of a wonder, the more so the oftener they saw it.
        let lately: Vec<Command> = own_deeds(world).take(REPEATS).collect();
        let weights: Vec<u64> = wants
            .iter()
            .map(|w| {
                let same = |c: &&Command| discriminant(*c) == discriminant(&w.command);
                let seen = 1 + lately.iter().filter(same).count() as u64;
                let weight = u64::from(w.score) * character.taste(w.command) * 1000;
                let seldom = cruel && !harms(w.command);
                weight / (seen * seen) / if seldom { SELDOM } else { 1 }
            })
            .collect();
        let total: u64 = weights.iter().sum();
        if total == 0 {
            return;
        }
        let mut drawn = (dice.unit() * total as f64) as u64;
        for (mut want, weight) in wants.into_iter().zip(weights) {
            if drawn < weight {
                if let Some(event) = hurried_by
                    && want.score < URGENT
                    && !want.causes.contains(&event)
                {
                    want.causes.insert(0, event);
                }
                act(world, God::Rival, want.command, &want.causes);
                return;
            }
            drawn -= weight;
        }
    }
}

/// What sets one rival apart from another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Character {
    /// How much it would rather help than frighten, 0..1000.
    pub kindness: u32,
    /// Chance that a day on which nothing presses is the day for a deed.
    pub eagerness: f64,
    /// Favour it keeps back for need.
    pub reserve: i64,
    /// Share of its favour that it puts into a present, permille.
    pub openhanded: i64,
    /// How much it likes each kind of power, 1..=16.
    likes: [u64; 13],
}

impl Character {
    /// The character of the rival of a world with this seed.
    pub fn of(seed: u64) -> Self {
        let mut dice = Dice::new(seed, "rival character", 0);
        Self {
            kindness: dice.range(150.0, 850.0) as u32,
            eagerness: 1.0 / dice.range(8.0, 90.0),
            reserve: dice.range(0.0, 160.0) as i64,
            openhanded: dice.range(500.0, 1000.0) as i64,
            likes: std::array::from_fn(|_| {
                let like = dice.below(4) as u64 + 1;
                like * like
            }),
        }
    }

    /// Whether it would rather be dreaded than loved.
    pub fn is_cruel(&self) -> bool {
        self.kindness < CRUEL
    }

    /// Chance a day that it answers a prayer.
    fn heeds(&self) -> f64 {
        0.6 + f64::from(self.kindness) / 2500.0
    }

    fn taste(&self, command: Command) -> u64 {
        let kind = match command {
            Command::Drought { .. } => 0,
            Command::Rain { .. } => 1,
            Command::GiftGrain { .. } => 2,
            Command::Cold { .. } => 3,
            Command::Fair { .. } => 4,
            Command::OpenStores { .. } => 5,
            Command::GiftMoney { .. } => 6,
            Command::Settlers { .. } => 7,
            Command::Fever { .. } => 8,
            Command::Strike { .. } => 9,
            Command::Heal { .. } => 10,
            Command::Inspire { .. } => 11,
            // It never lives a life, so those need no taste of their own.
            Command::Dream { .. }
            | Command::Live { .. }
            | Command::Choose { .. }
            | Command::LeaveLife => 12,
        };
        self.likes[kind]
    }
}

/// Something it might do, how much it wants to, and what moved it.
struct Want {
    command: Command,
    score: u32,
    causes: Vec<EventId>,
}

fn want(wants: &mut Vec<Want>, command: Command, score: u32, causes: &[EventId]) {
    let causes = causes.to_vec();
    wants.push(Want {
        command,
        score,
        causes,
    });
}

/// What it did in this land, the latest first.
fn own_deeds(world: &World) -> impl Iterator<Item = Command> {
    let events = world.events.iter().rev();
    let events = events.take_while(|e| world.tick - e.tick < IN_MEMORY);
    events.filter_map(|e| match e.kind {
        EventKind::RivalDeed(command) => Some(command),
        _ => None,
    })
}

fn losing(gods: &Gods) -> bool {
    gods.believers(God::Rival) < gods.believers(God::You)
}

/// The player's last deed, if it is recent and not answered yet.
fn to_answer(world: &World, gods: &Gods) -> Option<(Command, EventId)> {
    let (tick, event) = gods.of(God::You).last_deed?;
    let answered = gods.of(God::Rival).last_deed.is_some_and(|d| d.1 > event);
    if answered || world.tick - tick > ANSWERABLE {
        return None;
    }
    let (_, command) = world.events.get(event)?.kind.deed()?;
    Some((command, event))
}

/// The last prayer to this god within so long, and what it was about.
fn prayed(world: &World, to: God, within: Tick) -> Option<(EventId, EventId)> {
    let mut lately = world.events.iter().rev();
    let mut lately = lately
        .by_ref()
        .take_while(|e| world.tick - e.tick <= within);
    let prayer = lately.find(|e| matches!(e.kind, EventKind::Prayed { god, .. } if god == to))?;
    Some((prayer.id, prayer.causes[0]))
}

/// A prayer to it that is fresh and that it has done nothing about.
fn unanswered(world: &World, gods: &Gods) -> Option<(EventId, EventId)> {
    let prayer = prayed(world, God::Rival, PRAYER_FRESH)?;
    let last = gods.of(God::Rival).last_deed;
    last.is_none_or(|d| d.1 < prayer.0).then_some(prayer)
}

fn harms(command: Command) -> bool {
    matches!(
        command,
        Command::Drought { .. }
            | Command::Cold { .. }
            | Command::Fever { .. }
            | Command::Strike { .. }
    )
}

/// Everything there is a reason for today.
fn look(world: &World, gods: &Gods, character: &Character, dice: &mut Dice, wants: &mut Vec<Want>) {
    let answer = to_answer(world, gods);
    // What the player harmed, it is all the readier to comfort.
    let comfort = answer.filter(|a| harms(a.0)).map(|a| a.1);
    if let Some((prayer, about)) = unanswered(world, gods) {
        heed(world, gods, character, (prayer, about), dice, wants);
    }
    hunger(world, gods, comfort, wants);
    sickness(world, comfort, wants);
    thirst(world, comfort, wants);
    court(world, gods, character, dice, wants);
    fame(world, gods, wants);
    // While it is prayed to, its answer waits for the next prayer.
    if let Some((_, deed)) = answer
        && prayed(world, God::Rival, STILL_PRAYED_TO).is_none()
    {
        let score = 500 + character.kindness / 4;
        for present in presents(world, gods, character) {
            want(wants, present, score, &[deed]);
        }
    }
    // What the player is thanked for it can do as well.
    if let Some((command, deed)) = answer
        && matches!(
            command,
            Command::Rain { .. }
                | Command::OpenStores { .. }
                | Command::Settlers { .. }
                | Command::Fair { .. }
        )
    {
        want(wants, command.bounded(), 500, &[deed]);
    }
    frighten(world, gods, character, answer.map(|a| a.1), dice, wants);
}

/// What was asked for, or else something nice.
fn heed(
    world: &World,
    gods: &Gods,
    character: &Character,
    (prayer, about): (EventId, EventId),
    dice: &mut Dice,
    wants: &mut Vec<Want>,
) {
    let causes = [prayer, about];
    let nice = presents(world, gods, character);
    let silver = nice[0];
    let about = world.events.get(about).map(|e| &e.kind);
    match about {
        Some(EventKind::FellIll | EventKind::Weakened) => sickness(world, Some(prayer), wants),
        Some(EventKind::SoilTurned { .. } | EventKind::RiverTurned { .. }) => {
            want(wants, Command::Rain { mm: 40 }, 600, &causes);
        }
        Some(EventKind::HouseBurned | EventKind::WorkScarce) => {
            want(wants, silver, 600, &causes);
        }
        Some(EventKind::GranaryLow { .. } | EventKind::GranaryEmpty | EventKind::WentHungry) => {
            // Bread, or what buys it, or what lets more of it grow.
            want(wants, grain(world, gods, RELIEF_DAYS), 600, &causes);
            for present in nice {
                if !matches!(present, Command::GiftGrain { .. }) {
                    want(wants, present, 600, &causes);
                }
            }
        }
        _ => {
            for present in nice {
                want(wants, present, 400, &causes);
            }
            inspire(world, 400, &causes, dice, wants);
        }
    }
}

/// Bread for so many days, as far as it has favour for it.
fn grain(world: &World, gods: &Gods, days: i64) -> Command {
    let need = world.daily_need() * days;
    let wanted = ((need + 999_999) / 1_000_000).min(MOST_GRAIN);
    let afford = gods.of(God::Rival).held() / FAVOUR_PER_TONNE;
    // A token is nothing anybody would thank a god for.
    let tons = wanted.min(afford.max((wanted + 3) / 4));
    Command::GiftGrain {
        tons: u32::try_from(tons).unwrap_or(0),
    }
}

/// Grain, silver and other welcome things for no need, out of what it has.
fn presents(world: &World, gods: &Gods, character: &Character) -> Vec<Command> {
    let spends = gods.of(God::Rival).held() * character.openhanded / 1000;
    let spends = spends.max(LEAST_GIFT);
    // For many it takes more to be noticed.
    let most_grain = MOST_GRAIN.max(world.daily_need() * PRESENT_DAYS / 1_000_000);
    let most_silver = MOST_SILVER.max(world.residents.len() as i64 * SILVER_EACH);
    let tons = (spends / FAVOUR_PER_TONNE).min(most_grain) as u32;
    let pounds = (spends * POUNDS_PER_FAVOUR).min(most_silver) as u32;
    let mut presents = vec![Command::GiftMoney { pounds }];
    let mut homes = world.resident_households();
    let poor = homes.any(|h| h.short.is_some() || h.workless.is_some());
    let full = world.economy.store_band == StoreBand::Ample;
    // Nobody marvels at grain in a full store, unless they have just prayed.
    if !full || unanswered(world, gods).is_some() {
        presents.push(Command::GiftGrain { tons });
    }
    if poor && full && world.powers.stores_opened_by(world.tick).is_none() {
        presents.push(Command::OpenStores { months: 3 });
    }
    // Rain that the fields do not wait for hardly anybody thanks a god for.
    let dry = matches!(world.hydrology.soil_band, SoilBand::Dry | SoilBand::Parched);
    if world.agriculture.stage == FieldStage::Growing && dry {
        presents.push(Command::Rain { mm: 40 });
    }
    presents
}

/// The causes of what moved it, the player's harm first.
fn moved(comfort: Option<EventId>, by: &[EventId]) -> Vec<EventId> {
    comfort.into_iter().chain(by.iter().copied()).collect()
}

fn hunger(world: &World, gods: &Gods, comfort: Option<EventId>, wants: &mut Vec<Want>) {
    let homes = world.resident_households().count();
    let short: Vec<EventId> = world
        .resident_households()
        .filter_map(|h| h.short)
        .collect();
    let band = world.economy.store_band;
    let store = (band != StoreBand::Ample).then_some(world.economy.store_event);
    let in_want = short.len() * 15 > homes;
    let mut lately = world.events.iter().rev();
    let mut lately = lately
        .by_ref()
        .take_while(|e| world.tick - e.tick < BETWEEN_RELIEFS);
    let helped = lately.any(|e| matches!(e.kind, EventKind::RivalDeed(Command::GiftGrain { .. })));
    if helped || (store.is_none() && !in_want) {
        return;
    }
    let score = match band {
        StoreBand::Empty => 900,
        _ if in_want => 750,
        _ => 450,
    } + if comfort.is_some() { 100 } else { 0 };
    let by: Vec<EventId> = store.into_iter().chain(short.into_iter().take(3)).collect();
    let causes = moved(comfort, &by);
    want(wants, grain(world, gods, RELIEF_DAYS), score, &causes);
    if band == StoreBand::Ample {
        let open = Command::OpenStores { months: 3 };
        if world.powers.stores_opened_by(world.tick).is_none() {
            want(wants, open, score, &causes);
        }
    }
}

fn sickness(world: &World, comfort: Option<EventId>, wants: &mut Vec<Want>) {
    let ill = world.powers.ill.iter();
    let ill = ill.filter(|i| i.until > world.tick);
    let weak = world.residents.iter().filter_map(|p| {
        let weak = world.person(*p).weak?;
        Some((*p, weak))
    });
    let sick: Vec<(PersonId, EventId)> = ill.map(|i| (i.person, i.event)).chain(weak).collect();
    // Whose healing the most would see: the one with the largest household.
    let seen = sick.iter().max_by_key(|(p, _)| {
        let home = world.person(*p).household;
        (world.household(home).members.len(), *p)
    });
    let Some(&(person, why)) = seen else { return };
    let score = if sick.len() * 10 > world.residents.len() {
        800
    } else {
        350
    } + if comfort.is_some() { 300 } else { 0 };
    let causes = moved(comfort, &[why]);
    want(wants, Command::Heal { person }, score, &causes);
}

fn thirst(world: &World, comfort: Option<EventId>, wants: &mut Vec<Want>) {
    let water = &world.hydrology;
    let drinks = world.homeland.profile().crop.drinks;
    let (dry, parched, why) = match drinks {
        crate::homeland::Drinks::Soil => (
            matches!(water.soil_band, SoilBand::Parched | SoilBand::Dry),
            water.soil_band == SoilBand::Parched,
            water.soil_event,
        ),
        crate::homeland::Drinks::River => {
            (water.river_band == RiverBand::Low, false, water.river_event)
        }
    };
    if !dry {
        return;
    }
    let score = if parched { 750 } else { 400 } + if comfort.is_some() { 200 } else { 0 };
    let causes = moved(comfort, &[why]);
    want(wants, Command::Rain { mm: 40 }, score, &causes);
}

/// Kindness that wins a village over, above all one where the player is weak.
fn court(
    world: &World,
    gods: &Gods,
    character: &Character,
    dice: &mut Dice,
    wants: &mut Vec<Want>,
) {
    let heads = world.residents.len();
    let theirs = gods.of(God::You).told.2;
    let own = gods.of(God::Rival).told.2;
    let weak = gods.believers(God::You) * 2 < heads;
    let score = if weak { 450 } else { 150 };
    // How the village stands to both, where the player is weak that first.
    let causes = if weak { [theirs, own] } else { [own, theirs] };
    let rich = gods.of(God::Rival).held() >= RICH;
    if rich || prayed(world, God::Rival, STILL_PRAYED_TO).is_none() {
        for present in presents(world, gods, character) {
            want(wants, present, score, &causes);
        }
    }
    // More people only where those who are there have bread and work.
    let mut homes = world.resident_households();
    let room = heads < SMALL && homes.all(|h| h.short.is_none() && h.workless.is_none());
    if room && world.free_plots() > 2 && world.economy.store_band == StoreBand::Ample {
        let settlers = Command::Settlers { households: 1 };
        want(wants, settlers, score / 2, &causes);
    }
    inspire(world, score, &causes, dice, wants);
}

/// An idea for somebody, where nobody has one and nothing is being built.
fn inspire(world: &World, score: u32, causes: &[EventId], dice: &mut Dice, wants: &mut Vec<Want>) {
    if world.builds() && world.works.idea.is_none() && world.works.under_way().is_none() {
        let open: Vec<WorkKind> = WorkKind::ALL
            .into_iter()
            .filter(|k| {
                let had = world.works.built.iter();
                let had = had.filter(|w| w.kind == *k && w.stage != Stage::Ruined);
                had.count() < k.most() as usize
            })
            .collect();
        let adults: Vec<PersonId> = world
            .residents
            .iter()
            .copied()
            .filter(|p| world.person(*p).occupation != Occupation::Child)
            .collect();
        if !open.is_empty() && !adults.is_empty() {
            let work = *dice.pick(&open);
            let person = *dice.pick(&adults);
            want(wants, Command::Inspire { person, work }, score, causes);
        }
    }
}

/// Its name on a good deed in a story that many know, above all on one of its own that
/// is told of the player.
fn fame(world: &World, gods: &Gods, wants: &mut Vec<Want>) {
    let Some(tales) = &world.tales else { return };
    let mut best: Option<(u32, usize, &Held, &Tale)> = None;
    for held in &tales.held {
        let Some(tale) = tales.get(held.tale) else {
            continue;
        };
        let Some(facts) = tales.facts(tale) else {
            continue;
        };
        let wanted = tale.telling.god() != Some(God::Rival) && facts.truly.is_some();
        let good = leaves(facts.about) == Feeling::Trust;
        let known = tales.knowing(held.seat);
        if !wanted || !good || known * WELL_KNOWN < world.residents.len() {
            continue;
        }
        let own = facts.truly == Some(God::Rival);
        let score = if own { 400 } else { 250 };
        if best.is_none_or(|b| (score, known) > (b.0, b.1)) {
            best = Some((score, known, held, tale));
        }
    }
    let Some((score, _, held, tale)) = best else {
        return;
    };
    // Whoever knows it and is listened to most.
    let grown =
        world.residents.iter().copied().filter(|p| {
            world.person(*p).occupation != Occupation::Child && tales.knows(*p, held.seat)
        });
    let grown: Vec<PersonId> = grown.collect();
    let Some((person, _)) = ties::spokesman(world, &grown) else {
        return;
    };
    let dream = Command::Dream {
        person,
        tale: TaleId {
            home: world.homeland,
            nth: held.tale,
        },
        slot: Slot::Doer,
    };
    let causes = [tale.event, gods.of(God::You).told.2];
    want(wants, dream, score, &causes);
}

/// Fear for those who follow the player, or from a cruel one for all who do not dread
/// it yet. Only where there are people and bread to spare, and never a second blow
/// while one is still felt. The kinder it is, the less often.
fn frighten(
    world: &World,
    gods: &Gods,
    character: &Character,
    deed: Option<EventId>,
    dice: &mut Dice,
    wants: &mut Vec<Want>,
) {
    let heads = world.residents.len();
    // One that rules by fear strikes as long as nobody starves, but sends no hardship
    // that would make them.
    let full = world.economy.store_band == StoreBand::Ample;
    let fed = full || character.is_cruel() && world.economy.store_band == StoreBand::Low;
    let at_ease =
        fed && heads >= FRIGHTENED && world.powers.ill.is_empty() && world.works.burnt.is_empty();
    if !at_ease {
        return;
    }
    // Who trusts the player and does not hold with the rival yet.
    let cruel = character.is_cruel();
    let follows =
        |b: &Beliefs| b[God::You as usize].trust >= BELIEVES && !b[God::Rival as usize].believes();
    let bold = |b: &Beliefs| b[God::Rival as usize].fear < DREAD;
    let followers = gods.faith.iter();
    let followers = followers.filter(|(_, b)| if cruel { bold(b) } else { follows(b) });
    let followers: Vec<PersonId> = followers.map(|(p, _)| *p).collect();
    if followers.len() * 5 < heads {
        return;
    }
    // A blow at those of the other god is the clearest sign of whose it is.
    let theirs = |p: &PersonId| gods.faith(*p, God::You).map_or(0, |f| f.trust);
    let follower = if cruel {
        let most = followers.iter().max_by_key(|p| (theirs(p), **p));
        *most.expect("a fifth of the village")
    } else {
        *dice.pick(&followers)
    };
    let mood = gods.of(God::You).told.2;
    let why = gods.faith(follower, God::You).map(|f| f.trust_why);
    let why = why.filter(|w| w.land == world.homeland).map(|w| w.event);
    let causes: Vec<EventId> = deed.into_iter().chain(why).chain([mood]).collect();
    let share = followers.len() * 1000 / heads;
    let answering = if deed.is_some() { 150 } else { 0 };
    let cruelty = 1000 - character.kindness as usize;
    let score = (cruelty * (500 + share) / 2000) as u32 + answering;
    let home = world.person(follower).household;
    if let Some(plot) = world.household(home).plot {
        let at = Mark::Home(plot);
        want(wants, Command::Strike { at }, score, &causes);
    }
    let now = world.tick;
    let mut lately = world.events.iter().rev();
    let harsh = lately
        .by_ref()
        .take_while(|e| now - e.tick < BETWEEN_HARSH_YEARS)
        .any(|e| {
            matches!(
                e.kind,
                EventKind::RivalDeed(
                    Command::Drought { .. } | Command::Cold { .. } | Command::Fever { .. }
                )
            )
        });
    let calm = world.weather.held_until.is_none_or(|t| t <= now);
    if harsh || !full || now < BETWEEN_HARSH_YEARS {
        return;
    }
    if heads >= FEVERED {
        want(wants, Command::Fever { severity: 1 }, score, &causes);
    }
    if calm {
        want(wants, Command::Drought { years: 1 }, score, &causes);
        want(wants, Command::Cold { years: 1 }, score, &causes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customs::Tradition;
    use crate::gods::{Feeling, WithGods};
    use crate::homeland::Homeland;
    use crate::ledger::Favour;
    use crate::people::MAX;
    use crate::sim::Sim;
    use crate::works::WHOLE;

    fn world(seed: u64) -> World {
        let sim = Sim::found_among(Homeland::Valley, seed, Tradition::Living, WithGods::On);
        sim.into_world()
    }

    fn give(world: &mut World, favour: i64) {
        let gods = world.gods.as_mut().expect("gods");
        let book = &mut gods.of_mut(God::Rival).favour;
        book.transfer(Favour::Founding, Favour::Held, favour);
    }

    /// Run the rival alone for days on a world that otherwise stands still.
    fn days(world: &mut World, days: i64) -> Vec<(Tick, Command, Vec<EventId>)> {
        let before = world.events.len();
        for _ in 0..days {
            world.tick += DAY;
            Rival::run(world);
        }
        let new = world.events.iter().skip(before);
        new.filter_map(|e| match e.kind {
            EventKind::RivalDeed(command) => Some((e.tick, command, e.causes.clone())),
            _ => None,
        })
        .collect()
    }

    #[test]
    fn it_waits_cites_and_never_asks_for_what_it_cannot_pay() {
        let mut w = world(1);
        give(&mut w, 1_000_000);
        let deeds = days(&mut w, 10 * 360);
        assert!(deeds.len() > 20, "{}", deeds.len());
        assert!(deeds.iter().all(|d| !d.2.is_empty()));
        for pair in deeds.windows(2) {
            assert!(pair[1].0 - pair[0].0 >= BETWEEN_DEEDS);
        }
        let paid: i64 = deeds.iter().map(|d| price(&d.1)).sum();
        let took: i64 = w
            .events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::PowerPaid {
                    god: God::Rival,
                    favour,
                } => Some(favour),
                _ => None,
            })
            .sum();
        assert_eq!(paid, took);
        let refused = |e: &&crate::events::Event| matches!(e.kind, EventKind::PowerRefused { .. });
        assert_eq!(w.events.iter().filter(refused).count(), 0);
    }

    #[test]
    fn with_nothing_to_spend_it_does_nothing() {
        let mut w = world(1);
        let gods = w.gods.as_mut().expect("gods");
        let book = &mut gods.of_mut(God::Rival).favour;
        let all = book.balance(Favour::Held);
        book.transfer(Favour::Held, Favour::Powers, all);
        let before = w.events.len();
        assert!(days(&mut w, 5 * 360).is_empty());
        assert_eq!(w.events.len(), before);
    }

    #[test]
    fn once_forgotten_it_never_acts() {
        let mut w = world(1);
        give(&mut w, 100_000);
        w.forget_god(God::Rival);
        assert!(days(&mut w, 5 * 360).is_empty());
    }

    #[test]
    fn it_frightens_followers_of_the_player_but_not_a_hungry_village() {
        let mut w = world(1);
        for p in w.residents.clone() {
            w.sway(p, God::You, Feeling::Trust, MAX, EventId(0));
            w.sway(p, God::Rival, Feeling::Trust, -MAX, EventId(0));
            w.sway(p, God::Rival, Feeling::Fear, -MAX, EventId(0));
        }
        give(&mut w, 1_000_000);
        let mut fed = w.clone();
        assert!(days(&mut fed, 20 * 360).iter().any(|d| harms(d.1)));
        w.economy.store_band = StoreBand::Empty;
        let deeds = days(&mut w, 20 * 360);
        assert!(!deeds.is_empty() && !deeds.iter().any(|d| harms(d.1)));
    }

    #[test]
    fn it_answers_what_the_player_did_and_says_so() {
        let mut w = world(1);
        give(&mut w, 1_000_000);
        let fever = Command::Fever { severity: 1 };
        let you = w.gods.as_mut().expect("gods").of_mut(God::You);
        you.favour.transfer(Favour::Founding, Favour::Held, 1_000);
        let deed = act(&mut w, God::You, fever, &[]);
        let gods = w.gods.as_ref().expect("gods");
        assert_eq!(to_answer(&w, gods), Some((fever, deed)));
        let answers = (1..=40).any(|seed| {
            let mut other = w.clone();
            other.seed = seed;
            let first = days(&mut other, 40).into_iter().next();
            first.is_some_and(|d| d.2.contains(&deed))
        });
        assert!(answers);
    }

    #[test]
    fn two_seeds_make_two_characters() {
        let all: Vec<Character> = (1..=20).map(Character::of).collect();
        assert_eq!(all[0], Character::of(1));
        for (i, a) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|b| a != b));
        }
    }

    #[test]
    fn what_makes_it_act_sooner_is_among_the_causes() {
        let mut w = world(1);
        give(&mut w, 1_000_000);
        let you = w.gods.as_mut().expect("gods").of_mut(God::You);
        you.favour.transfer(Favour::Founding, Favour::Held, 1_000);
        // It is prayed to, so that a deed of the player is not what its gifts are for.
        let (heads, favour) = (9, 9);
        let prayer = EventKind::Prayed {
            god: God::Rival,
            heads,
            favour,
        };
        w.emit_favour(prayer, &[EventId(0)], &[], None);
        let before = act(&mut w, God::You, Command::Rain { mm: 1 }, &[]);
        w.tick += PRAYER_FRESH;
        let (mut hurried, mut unhurried) = (0, 0);
        for seed in 1..=300 {
            let mut other = w.clone();
            other.seed = seed;
            other.tick += DAY;
            let mut dice = other.dice("rival");
            let (stirred, luck) = (dice.chance(0.2), dice.unit());
            let own = luck < Character::of(seed).eagerness;
            other.tick -= DAY;
            if let Some((_, _, causes)) = days(&mut other, 1).into_iter().next()
                && !stirred
            {
                if own {
                    unhurried += 1;
                } else {
                    hurried += 1;
                    assert!(causes.contains(&before), "seed {seed}: {causes:?}");
                }
            }
        }
        assert!(hurried > 0 && unhurried > 0, "{hurried}, {unhurried}");
    }

    /// Of all it does in worlds of these characters: how much each kind of deed is.
    fn kinds(cruel: bool) -> (usize, usize, Vec<usize>) {
        let of = |s: &u64| Character::of(*s).is_cruel() == cruel;
        let deeds: Vec<Command> = (1..=40)
            .filter(of)
            .take(8)
            .flat_map(|seed| {
                let mut w = world(seed);
                give(&mut w, 1_000_000);
                // Rain is welcome too, not silver alone.
                w.agriculture.stage = FieldStage::Growing;
                w.hydrology.soil_band = SoilBand::Dry;
                let mut deeds = Vec::new();
                for _ in 0..10 * 12 {
                    deeds.extend(days(&mut w, 30).into_iter().map(|d| d.1));
                    // What it struck is built again.
                    w.works.burnt.clear();
                }
                deeds
            })
            .collect();
        let harm = deeds.iter().filter(|c| harms(**c)).count();
        let same = |c: &Command| {
            let same = |d: &&Command| discriminant(*d) == discriminant(c);
            deeds.iter().filter(same).count()
        };
        (deeds.len(), harm, deeds.iter().map(same).collect())
    }

    #[test]
    fn it_has_more_than_one_idea_and_only_cruel_ones_rule_by_fear() {
        let (all, harm, each) = kinds(false);
        let most = each.iter().max().expect("deeds");
        assert!(all > 100 && most * 10 <= all * 6, "{most} of {all}");
        let (of_cruel, cruel_harm, _) = kinds(true);
        assert!(cruel_harm * 2 > of_cruel, "{cruel_harm} of {of_cruel}");
        assert!(harm * 5 < all, "{harm} of {all}");
    }

    #[test]
    fn what_the_village_has_just_seen_it_does_less_often() {
        let after = |seen: Command| {
            let mut w = world(1);
            give(&mut w, 1_000_000);
            w.agriculture.stage = FieldStage::Growing;
            w.hydrology.soil_band = SoilBand::Dry;
            for _ in 0..REPEATS {
                act(&mut w, God::Rival, seen, &[EventId(0)]);
            }
            w.tick += BETWEEN_DEEDS;
            let silver = (1..=200).filter(|seed| {
                let mut other = w.clone();
                other.seed = *seed;
                let first = days(&mut other, 60).into_iter().next();
                first.is_some_and(|d| matches!(d.1, Command::GiftMoney { .. }))
            });
            silver.count()
        };
        let silver = after(Command::GiftMoney { pounds: 1 });
        let rain = after(Command::Rain { mm: 1 });
        assert!(
            silver * 2 < rain,
            "{silver} after silver, {rain} after rain"
        );
    }

    #[test]
    fn with_nobody_to_win_against_and_a_shrine_it_only_keeps_what_it_has() {
        let hold = |yours: i32, its: i32, stage: Stage| {
            let mut w = world(1);
            give(&mut w, 1_000_000);
            for p in w.residents.clone() {
                for (god, trust) in [(God::You, yours), (God::Rival, its)] {
                    w.sway(p, god, Feeling::Trust, -MAX, EventId(0));
                    w.sway(p, god, Feeling::Fear, -MAX, EventId(0));
                    w.sway(p, god, Feeling::Trust, trust, EventId(0));
                }
            }
            w.gods.as_mut().expect("gods").shrines = vec![Shrine {
                god: God::Rival,
                built_of: Feeling::Trust,
                stage,
                begun: 0,
                since: 0,
                condition: WHOLE,
                done: 1,
                wanted: 1,
                last_visit: 0,
                begun_by: EventId(0),
                event: EventId(0),
                parted: None,
            }];
            days(&mut w, 3 * 360).len()
        };
        assert!(hold(MAX, MAX, Stage::Standing) > 3);
        assert!((1..=3).contains(&hold(0, MAX, Stage::Standing)));
        assert!(hold(0, BELIEVES - 1, Stage::Standing) > 3);
        // It goes on until they build for it, and when that has fallen to ruin.
        assert!(hold(0, MAX, Stage::Building) > 3);
        assert!(hold(0, MAX, Stage::Ruined) > 3);
    }
}
