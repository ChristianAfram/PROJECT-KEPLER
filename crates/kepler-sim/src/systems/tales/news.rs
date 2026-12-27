//! What of the last year is worth a story. The log since then is read once.

use std::collections::BTreeSet;

use super::listeners;
use crate::clock::{Tick, YEAR};
use crate::commands::Command;
use crate::customs::{Form, Lesson};
use crate::events::{DeathReason, Event, EventKind};
use crate::gods::{God, Verdict};
use crate::ids::{EventId, PersonId};
use crate::life::Choice;
use crate::tales::{About, Crowd, Named, Spot};
use crate::world::World;

/// A tenth of the village has to have lived through it.
const LEAST_SHARE: usize = 100;
/// What the first or last day of a work counts, as if so many had lived through it,
/// permille; and from what age people have seen it.
const A_DAY: usize = 450;
const SAW_AT: i32 = 14;

/// Something that happened to a good part of the village.
#[derive(Clone, Debug)]
pub(super) struct Happening {
    pub about: About,
    /// The event a story of it would go back to.
    pub at: EventId,
    pub tick: Tick,
    /// Who was in it. Nobody is named if it was everybody.
    people: BTreeSet<PersonId>,
    pub number: Crowd,
    /// How much of the village, permille.
    pub share: usize,
    pub hero: Option<(Named, EventId)>,
    pub spot: Spot,
    /// The god whom most held to be behind it, and the event that says so.
    pub credited: Option<(God, EventId)>,
}

impl Happening {
    /// Who can tell of it: those it touched and their households, else everybody.
    pub fn witnesses(&self, world: &World) -> Vec<PersonId> {
        let homes = self.people.iter().map(|p| world.person(*p).household);
        let homes: BTreeSet<_> = homes.collect();
        let day = self.people.is_empty() && self.share == A_DAY;
        let least = if day { SAW_AT } else { 0 };
        let born_by = world.tick - Tick::from(least) * YEAR;
        let mut witnesses = Vec::with_capacity(world.residents.len());
        witnesses.extend(listeners(world).filter(|p| {
            let person = world.person(*p);
            person.born <= born_by && (self.people.is_empty() || homes.contains(&person.household))
        }));
        witnesses
    }
}

/// Something that comes over one after the other within the year.
struct Toll {
    about: About,
    spot: Spot,
    first: Option<EventId>,
    people: BTreeSet<PersonId>,
    hero: Option<(Named, EventId)>,
}

impl Toll {
    fn of(about: About, spot: Spot) -> Self {
        Self {
            about,
            spot,
            first: None,
            people: BTreeSet::new(),
            hero: None,
        }
    }

    fn add(&mut self, event: &Event) {
        self.first.get_or_insert(event.id);
        self.people.extend(&event.people);
    }

    /// The same, and the first household it is about is named in the story.
    fn add_house(&mut self, event: &Event) {
        self.add(event);
        if self.hero.is_none() {
            self.hero = event.household.map(|h| (Named::House(h), event.id));
        }
    }

    fn took(&mut self, event: &Event) {
        if self.hero.is_none() {
            let who = event.people.first();
            self.hero = who.map(|p| (Named::Person(*p), event.id));
        }
    }
}

/// Who brought this custom about, if what they did counted more than anything that
/// people lived through: whoever first spoke for it and was listened to, or came from
/// another land and kept to it. With the event of theirs that says so.
fn brought_by(
    world: &World,
    changed: &Event,
    to: Form,
    lesson: Lesson,
) -> Option<(Named, EventId)> {
    if !matches!(lesson, Lesson::Urged | Lesson::Shown) {
        return None;
    }
    let mut deeds: Vec<EventId> = changed.causes.clone();
    deeds.sort_unstable();
    deeds.into_iter().find_map(|deed| {
        let deed = world.events.get(deed)?;
        match deed.kind {
            EventKind::Answered { choice, yes: true } if choice == Choice::SpeakForCustom(to) => {
                Some((Named::Person(*deed.people.get(1)?), deed.id))
            }
            EventKind::WayShown { form, .. } if form == to => {
                let settled = world.events.get(*deed.causes.first()?)?;
                Some((Named::House(settled.household?), settled.id))
            }
            _ => None,
        }
    })
}

pub(super) fn since(world: &World, heard: usize) -> Vec<Happening> {
    let village = world.residents.len().max(1);
    let mut hunger = Toll::of(About::Hunger, Spot::Houses);
    let mut fever = Toll::of(About::Fever, Spot::Houses);
    let mut fire = Toll::of(About::Fire, Spot::Houses);
    let mut came = Toll::of(About::Newcomers, Spot::Village);
    let mut left = Toll::of(About::Leaving, Spot::Village);
    let mut found = Vec::new();
    let mut gifts = Vec::new();
    let mut credits = Vec::new();
    // On such a day everybody was there.
    let day = |event: &Event, about, spot, share, hero| Happening {
        about,
        at: event.id,
        tick: event.tick,
        people: BTreeSet::new(),
        number: Crowd::All,
        share,
        hero,
        spot,
        credited: None,
    };
    let champion = |event: &Event, work, nth| {
        let mut built = world.works.built.iter();
        let work = built.find(|w| (w.kind, w.nth) == (work, nth))?;
        Some((Named::Person(work.champion?), event.id))
    };
    for event in world.events.iter().skip(heard).filter(|e| !e.approximate) {
        match event.kind {
            EventKind::Founding => {
                let eldest = world.people.iter().min_by_key(|p| (p.born, p.id));
                let hero = eldest.map(|p| (Named::Person(p.id), event.id));
                found.push(day(event, About::Founding, Spot::Village, 1000, hero));
            }
            EventKind::GranaryEmpty => {
                hunger.first = Some(event.id);
                hunger.spot = Spot::Store;
            }
            EventKind::WentHungry => hunger.add(event),
            EventKind::FellIll => fever.add(event),
            EventKind::Died { reason, .. } => match reason {
                DeathReason::Starvation | DeathReason::Weakness => hunger.took(event),
                DeathReason::Fever => fever.took(event),
                DeathReason::OldAge | DeathReason::Misfortune => {}
            },
            EventKind::HouseBurned => fire.add_house(event),
            EventKind::Arrived { .. } | EventKind::Settled { .. } => came.add_house(event),
            EventKind::Left { .. } => left.add_house(event),
            EventKind::WorkFinished { work, nth, .. } => {
                let hero = champion(event, work, nth);
                let (about, spot) = (About::Raised(work), Spot::Work(work));
                found.push(day(event, about, spot, A_DAY, hero));
            }
            EventKind::WorkRuined { work, nth } => {
                let hero = champion(event, work, nth);
                let (about, spot) = (About::Lost(work), Spot::Ruin(work));
                found.push(day(event, about, spot, A_DAY, hero));
            }
            EventKind::ShrineFinished { god, .. } => {
                let about = About::ShrineRaised(god);
                found.push(day(event, about, Spot::Shrine, A_DAY, None));
            }
            EventKind::ShrineRuined { god, .. } => {
                let about = About::ShrineLost(god);
                found.push(day(event, about, Spot::Village, A_DAY, None));
            }
            EventKind::CustomChanged { to, lesson, .. } => {
                if let Some(who) = brought_by(world, event, to, lesson) {
                    found.push(day(event, About::Way(to), Spot::Village, 1000, Some(who)));
                }
            }
            EventKind::Command(command) | EventKind::RivalDeed(command) => {
                if matches!(
                    command,
                    Command::GiftGrain { .. }
                        | Command::GiftMoney { .. }
                        | Command::OpenStores { .. }
                ) {
                    gifts.push(day(event, About::Gift, Spot::Store, 0, None));
                }
            }
            EventKind::Credited {
                what, god, verdict, ..
            } => {
                let heads = match event.people.len() {
                    0 => village,
                    some => some,
                };
                credits.push((what, god, verdict, event.id, heads));
            }
            _ => {}
        }
    }
    let tolls = [hunger, fever, fire, came, left].into_iter();
    let tolls = tolls.filter_map(|toll| {
        let at = toll.first?;
        let heads = toll.people.len();
        Some(Happening {
            about: toll.about,
            at,
            tick: world.events.get(at)?.tick,
            number: Crowd::of(heads, village),
            share: (heads * 1000 / village).min(1000),
            people: toll.people,
            hero: toll.hero,
            spot: toll.spot,
            credited: None,
        })
    });
    // The latest gift of a year is remembered best, and only if they were thankful.
    let gifts = gifts.into_iter().rev().filter_map(|mut gift| {
        let of = credits.iter().filter(|c| c.0 == gift.at);
        let heads: usize = of.filter(|c| c.2 == Verdict::Thanks).map(|c| c.4).sum();
        gift.share = (heads * 1000 / village).min(1000);
        gift.number = Crowd::of(heads, village);
        (heads > 0).then_some(gift)
    });
    let mut all: Vec<Happening> = found.into_iter().chain(tolls).chain(gifts).collect();
    all.retain(|h| h.share >= LEAST_SHARE);
    for new in &mut all {
        // They may have asked who did it, or who did what led to it.
        let causes = world.events.get(new.at).map_or(&[][..], |e| &e.causes);
        let of = credits
            .iter()
            .filter(|c| c.0 == new.at || causes.contains(&c.0));
        // The first of equals.
        let most = of.reduce(|a, b| if b.4 > a.4 { b } else { a });
        new.credited = most.map(|c| (c.1, c.3));
    }
    all
}
