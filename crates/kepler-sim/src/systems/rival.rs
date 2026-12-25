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
//! a village where the player is weak. It keeps favour back for need, waits at
//! least [`BETWEEN_DEEDS`] and then for a day that suits it. It frightens only a
//! village that has people and food to spare, because it wants believers.

use std::mem::discriminant;

use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::commands::{Command, Mark, act};
use crate::dice::Dice;
use crate::events::EventKind;
use crate::gods::{BELIEVES, God, Gods, price};
use crate::ids::{EventId, PersonId};
use crate::people::Occupation;
use crate::systems::System;
use crate::works::{Stage, WorkKind};
use crate::world::{RiverBand, SoilBand, StoreBand, World};

/// Least time between two of its deeds in one land.
pub const BETWEEN_DEEDS: Tick = 20 * DAY;
/// How long a deed of the player is still worth an answer.
const ANSWERABLE: Tick = 2 * MONTH;
/// Least time between two droughts or cold spells of its own.
const BETWEEN_HARSH_YEARS: Tick = 10 * YEAR;
/// What is this pressing is done out of the last of its favour.
const URGENT: u32 = 700;
/// Least chance a day that it takes up a deed of the player.
const ANSWERING: f64 = 0.08;
/// Fewest people a village has that it frightens, and that it sends a fever to.
const FRIGHTENED: usize = 60;
const FEVERED: usize = 150;
const FAVOUR_PER_TONNE: i64 = 8;
/// Days of bread a gift is meant to cover, in need and as a courtesy.
const RELIEF_DAYS: i64 = 30;
const COURTESY_DAYS: i64 = 8;

pub struct Rival;

impl System for Rival {
    const NAME: &'static str = "rival";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        let now = world.tick;
        let Some(gods) = &world.gods else { return };
        let standing = gods.of(God::Rival);
        let early = standing
            .last_deed
            .is_some_and(|(t, _)| now - t < BETWEEN_DEEDS);
        if standing.lost.is_some() || early || world.residents.is_empty() {
            return;
        }
        let character = Character::of(world.seed);
        let mut dice = world.dice("rival");
        // Whether today is a day for anything, and whether for what can wait.
        // A deed of the player is not left lying for long.
        let eager = match to_answer(world, gods) {
            Some(_) => character.eagerness.max(ANSWERING),
            None => character.eagerness,
        };
        let (stirred, idle) = (dice.chance(0.2), dice.chance(eager));
        if !stirred && !idle {
            return;
        }
        let held = gods.of(God::Rival).held();
        let mut wants = Vec::new();
        look(world, gods, &character, &mut dice, &mut wants);
        wants.retain(|w| {
            let urgent = w.score >= URGENT;
            let spare = if urgent { 0 } else { character.reserve };
            let day = if urgent { stirred } else { idle };
            day && price(&w.command) <= held - spare && !w.causes.is_empty()
        });
        // While there is a deed to answer, it answers that.
        if let Some((_, deed)) = to_answer(world, gods)
            && wants.iter().any(|w| w.causes.contains(&deed))
        {
            wants.retain(|w| w.causes.contains(&deed));
        }
        // The same again is less of a wonder.
        let last = standing.last_deed.and_then(|(_, e)| world.events.get(e));
        let last = last.and_then(|e| e.kind.deed()).map(|d| d.1);
        let weights: Vec<u64> = wants
            .iter()
            .map(|w| {
                let again = last.is_some_and(|l| discriminant(&l) == discriminant(&w.command));
                let weight = u64::from(w.score) * character.taste(w.command) * 8;
                if again { weight / 8 } else { weight }
            })
            .collect();
        let total: u64 = weights.iter().sum();
        if total == 0 {
            return;
        }
        let mut drawn = (dice.unit() * total as f64) as u64;
        for (want, weight) in wants.into_iter().zip(weights) {
            if drawn < weight {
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
    /// How much it likes each kind of power, 1..=16.
    likes: [u64; 12],
}

impl Character {
    /// The character of the rival of a world with this seed.
    pub fn of(seed: u64) -> Self {
        let mut dice = Dice::new(seed, "rival character", 0);
        Self {
            kindness: dice.range(150.0, 850.0) as u32,
            eagerness: 1.0 / dice.range(8.0, 90.0),
            reserve: dice.range(0.0, 240.0) as i64,
            likes: std::array::from_fn(|_| {
                let like = dice.below(4) as u64 + 1;
                like * like
            }),
        }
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
    hunger(world, gods, comfort, wants);
    sickness(world, comfort, wants);
    thirst(world, comfort, wants);
    court(world, gods, dice, wants);
    if let Some((_, deed)) = answer {
        let score = 500 + character.kindness / 4;
        let silver = Command::GiftMoney { pounds: 400 };
        want(wants, silver, score, &[deed]);
        want(wants, grain(world, gods, COURTESY_DAYS), score, &[deed]);
    }
    // The kinder it is, the less often it frightens.
    let cruelty = 1000 - character.kindness;
    frighten(world, gods, cruelty, answer.map(|a| a.1), dice, wants);
}

/// Favour for so many days of bread, as far as it has any.
fn grain(world: &World, gods: &Gods, days: i64) -> Command {
    let need: i64 = world
        .resident_households()
        .map(|h| world.household_need(h.id))
        .sum();
    let wanted = (need * days + 999_999) / 1_000_000;
    let afford = gods.of(God::Rival).held() / FAVOUR_PER_TONNE;
    // A token is nothing anybody would thank a god for.
    let tons = wanted.min(afford.max((wanted + 3) / 4));
    Command::GiftGrain {
        tons: u32::try_from(tons).unwrap_or(0),
    }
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
    if store.is_none() && !in_want {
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
fn court(world: &World, gods: &Gods, dice: &mut Dice, wants: &mut Vec<Want>) {
    let heads = world.residents.len();
    let theirs = gods.of(God::You).told.2;
    let own = gods.of(God::Rival).told.2;
    let weak = gods.believers(God::You) * 2 < heads;
    let score = if weak { 450 } else { 150 };
    // Where the player is weak, what last cost it a believer opened the door.
    let loss = gods.of(God::You).last_loss;
    let causes = if weak {
        vec![loss, theirs, own]
    } else {
        vec![own, theirs]
    };
    let causes: Vec<EventId> = causes
        .iter()
        .enumerate()
        .filter(|(i, c)| !causes[..*i].contains(c))
        .map(|(_, c)| *c)
        .collect();
    want(wants, grain(world, gods, COURTESY_DAYS), score, &causes);
    let silver = Command::GiftMoney {
        pounds: 200 + 100 * dice.below(5) as u32,
    };
    want(wants, silver, score, &causes);
    let rain = Command::Rain { mm: 15 };
    want(wants, rain, score / 3, &causes);
    if world.free_plots() > 2 && world.economy.store_band == StoreBand::Ample {
        let settlers = Command::Settlers { households: 1 };
        want(wants, settlers, score / 2, &causes);
    }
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
            want(wants, Command::Inspire { person, work }, score, &causes);
        }
    }
}

/// Fear for those who follow the player. Only where there are people and bread to
/// spare, and never a second blow while one is still felt.
fn frighten(
    world: &World,
    gods: &Gods,
    cruelty: u32,
    deed: Option<EventId>,
    dice: &mut Dice,
    wants: &mut Vec<Want>,
) {
    let heads = world.residents.len();
    let at_ease = world.economy.store_band == StoreBand::Ample
        && heads >= FRIGHTENED
        && world.powers.ill.is_empty()
        && world.works.burnt.is_empty();
    if !at_ease {
        return;
    }
    // Who trusts the player and does not hold with the rival yet.
    let followers: Vec<PersonId> = gods
        .faith
        .iter()
        .filter(|(_, b)| {
            b[God::You as usize].trust >= BELIEVES && !b[God::Rival as usize].believes()
        })
        .map(|(p, _)| *p)
        .collect();
    if followers.len() * 5 < heads {
        return;
    }
    let follower = *dice.pick(&followers);
    let mood = gods.of(God::You).told.2;
    let why = gods.faith(follower, God::You).map(|f| f.trust_why);
    let why = why.filter(|w| w.land == world.homeland).map(|w| w.event);
    let causes: Vec<EventId> = deed.into_iter().chain(why).chain([mood]).collect();
    let share = followers.len() * 1000 / heads;
    let answering = if deed.is_some() { 150 } else { 0 };
    let score = (cruelty as usize * (500 + share) / 2000) as u32 + answering;
    let home = world.person(follower).household;
    if let Some(plot) = world.household(home).plot {
        let at = Mark::Home(plot);
        want(wants, Command::Strike { at }, score, &causes);
    }
    if heads >= FEVERED {
        want(wants, Command::Fever { severity: 1 }, score, &causes);
    }
    let now = world.tick;
    let mut lately = world.events.iter().rev();
    let harsh = lately
        .by_ref()
        .take_while(|e| now - e.tick < BETWEEN_HARSH_YEARS)
        .any(|e| {
            matches!(
                e.kind,
                EventKind::RivalDeed(Command::Drought { .. } | Command::Cold { .. })
            )
        });
    let calm = world.weather.held_until.is_none_or(|t| t <= now);
    if !harsh && calm && now >= BETWEEN_HARSH_YEARS {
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
}
