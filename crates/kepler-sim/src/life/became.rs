//! What became of a choice: everything the log leads back to it, the most lasting
//! first.
//!
//! This is what followed, not what would never have been without it. A child born of a
//! wedding that somebody chose is there because of it; whether the village would have
//! kept its feast without a word that was said for it, only another life of the same
//! world can tell.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::Choice;
use crate::customs::{CustomKind, Form};
use crate::events::EventKind;
use crate::gods::God;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::systems::customs::kept_for;
use crate::world::World;

/// How lasting something is, the most lasting first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasting {
    /// A custom that is kept today.
    Kept(CustomKind, Form),
    /// Nobody believes in this god any more.
    Forgotten(God),
    /// A work that stands, by its place in [`crate::works::Works::built`].
    Stands(u32),
    /// A house that is lived in today.
    Home(HouseholdId),
    /// A feud that goes on, by its place in [`crate::ties::Ties::feuds`].
    Feud(u32),
    /// So many people live here who would not have been born or come.
    People(u32),
    /// Something that is over: a birth, a word, a death.
    Over,
}

impl Lasting {
    fn place(self) -> u8 {
        match self {
            Self::Kept(..) => 0,
            Self::Forgotten(_) => 1,
            Self::Stands(_) => 2,
            Self::Home(_) => 3,
            Self::Feud(_) => 4,
            Self::People(_) => 5,
            Self::Over => 6,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Became {
    pub what: Lasting,
    pub event: EventId,
    /// From the event back to the choice, effect first, each citing the next.
    pub chain: Vec<EventId>,
}

/// Everything that goes back to `from`, with the cause through which it does so in the
/// fewest steps.
pub fn reached(world: &World, from: EventId) -> BTreeMap<EventId, EventId> {
    let mut steps: BTreeMap<EventId, (u32, EventId)> = BTreeMap::from([(from, (0, from))]);
    for event in world.events.iter().skip(from.index() + 1) {
        let known = event.causes.iter();
        let known = known.filter_map(|c| Some((steps.get(c)?.0 + 1, *c)));
        if let Some(nearest) = known.min() {
            steps.insert(event.id, nearest);
        }
    }
    steps.into_iter().map(|(e, (_, via))| (e, via)).collect()
}

fn chain(reached: &BTreeMap<EventId, EventId>, event: EventId) -> Vec<EventId> {
    let mut chain = vec![event];
    let mut last = event;
    while let Some(via) = reached.get(&last).filter(|via| **via != last) {
        chain.push(*via);
        last = *via;
    }
    chain
}

/// What became of a `Chosen`: what is there today first, then what is over, by how
/// much it counts and what came first. Empty for any other event.
pub fn became(world: &World, chosen: EventId) -> Vec<Became> {
    let kind = world.events.get(chosen).map(|e| &e.kind);
    if !matches!(kind, Some(EventKind::Chosen { .. })) {
        return Vec::new();
    }
    let reached = reached(world, chosen);
    let mut found: Vec<(Lasting, EventId)> = Vec::new();
    let mut note = |what: Lasting, event: EventId| {
        if reached.contains_key(&event) && event != chosen {
            found.push((what, event));
        }
    };
    for kind in CustomKind::ALL {
        let held = world.customs.get(kind);
        note(Lasting::Kept(kind, held.form), held.event);
        note(Lasting::Kept(kind, held.form), kept_for(world, kind));
    }
    for god in world.gods.iter().flat_map(|_| God::ALL) {
        let lost = world.gods.as_ref().and_then(|g| g.of(god).lost);
        lost.into_iter()
            .for_each(|e| note(Lasting::Forgotten(god), e));
    }
    for (n, work) in world.works.built.iter().enumerate() {
        if work.stands() {
            note(Lasting::Stands(n as u32), work.begun);
        }
    }
    for home in world.resident_households() {
        note(Lasting::Home(home.id), home.founded);
    }
    for (n, feud) in world.ties.iter().flat_map(|t| &t.feuds).enumerate() {
        if feud.is_open() {
            note(Lasting::Feud(n as u32), feud.latest);
        }
    }
    let origins = world.residents.iter().map(|p| world.person(*p).origin);
    let origins: Vec<EventId> = origins.filter(|o| reached.contains_key(o)).collect();
    if let Some(last) = origins.iter().max() {
        note(Lasting::People(origins.len() as u32), *last);
    }
    let today: Vec<EventId> = found.iter().map(|f| f.1).collect();
    let over = reached
        .keys()
        .filter(|e| **e != chosen && !today.contains(e));
    let over = over.filter(|e| tells(world, **e));
    let over: Vec<EventId> = over.copied().collect();
    found.extend(over.into_iter().map(|e| (Lasting::Over, e)));
    let by_kind = |event: &EventId| world.events.get(*event).map_or(0, |e| weight(&e.kind));
    found.sort_by_key(|(what, event)| (what.place(), Reverse(by_kind(event)), *event));
    let told = found.into_iter().map(|(what, event)| Became {
        what,
        event,
        chain: chain(&reached, event),
    });
    told.collect()
}

fn tells(world: &World, event: EventId) -> bool {
    world.events.get(event).is_some_and(|e| weight(&e.kind) > 0)
}

/// What is worth telling of what is over, and how much. Nothing for what every day
/// brings.
fn weight(kind: &EventKind) -> u32 {
    match kind {
        EventKind::CustomChanged { .. } => 90,
        EventKind::WorkRuined { .. } | EventKind::WorkFinished { .. } => 80,
        EventKind::FeudBegan { .. } | EventKind::FeudEnded { .. } => 70,
        EventKind::Settled { .. } | EventKind::Left { .. } => 60,
        EventKind::IdeaCame { .. } => 55,
        EventKind::Married => 50,
        EventKind::TradeTaken { .. } => 45,
        EventKind::Born => 40,
        EventKind::LifeHandedOn { .. } | EventKind::LineEnded => 35,
        EventKind::FellInLove { .. } | EventKind::Befriended | EventKind::FellOut => 30,
        EventKind::FoodShared { .. } | EventKind::FoodRefused => 25,
        EventKind::Died { .. } => 20,
        EventKind::Answered { .. } => 10,
        _ => 0,
    }
}

/// Every choice made in one life, or in all, oldest first.
pub fn choices(world: &World, by: Option<PersonId>) -> Vec<(EventId, PersonId, Choice)> {
    let chosen = world.events.iter().filter_map(|e| match e.kind {
        EventKind::Chosen { choice } => Some((e.id, *e.people.first()?, choice)),
        _ => None,
    });
    chosen
        .filter(|(_, who, _)| by.is_none_or(|p| p == *who))
        .collect()
}
