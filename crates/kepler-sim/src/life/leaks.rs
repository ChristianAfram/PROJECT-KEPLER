//! Nothing that a villager cannot know may show in what a front end is given: for each
//! such fact the world is changed in it alone, and what is shown must stay the same.
//! What the village remembers is no such fact: it is what people talk of, and it says
//! which works and customs somebody could speak for.

use super::*;
use crate::commands::{Command, Illness, LoggedCommand};
use crate::customs::Tradition;
use crate::events::EventKind;
use crate::gods::WithGods;
use crate::homeland::Homeland;
use crate::ledger::{Food, Money};
use crate::narrate::tests::every_kind;
use crate::sim::Sim;
use crate::systems::demography::kinship;
use crate::systems::life::{LOW_DAYS, days_of_food};
use crate::tales::{Crowd, Root, WithMyths};
use crate::ties::{Bonds, Nature};

/// Somebody's evening after some years, in a village with feuds, faith and hunger.
fn an_evening(seed: u64, years: i64) -> (World, PersonId) {
    let sim = Sim::found_among(Homeland::Valley, seed, Tradition::Living, WithGods::On);
    let mut sim = sim.with_ties(Bonds::On).with_myths(WithMyths::On);
    sim.advance_years(years);
    sim.advance(next_evening(sim.world().tick) - sim.world().tick);
    let mut world = sim.into_world();
    let ties = world.ties.as_ref().expect("ties");
    // Whoever has the most to do with others.
    let grown = |p: &PersonId| world.person(*p).age(world.tick) >= LIVED_FROM;
    let who = world.residents.iter().copied().filter(grown);
    let me = who
        .max_by_key(|p| (ties.of(*p).len(), *p))
        .expect("somebody");
    if let Some(lives) = &mut world.lives {
        lives.lived = Some(me);
    }
    (world, me)
}

fn shown(world: &World) -> (Known, Evening) {
    let (known, evening) = (known(world), evening(world));
    (known.expect("a life"), evening.expect("an evening"))
}

/// A fact that is hidden, and how to change it. Whether there was anything to change.
type Hidden = (&'static str, fn(&mut World, PersonId) -> bool);

fn elsewhere(world: &World, me: PersonId) -> Vec<HouseholdId> {
    let own = world.person(me).household;
    let homes = world.resident_households().map(|h| h.id);
    homes.filter(|h| *h != own).collect()
}

const HIDDEN: [Hidden; 16] = [
    ("how much others feel for them", |world, me| {
        let everybody = world.residents.clone();
        let ties = world.ties.as_mut().expect("ties");
        let mut changed = false;
        for from in everybody.iter().filter(|p| **p != me) {
            if let Some(tie) = ties.get_mut(*from, me) {
                // Warmer where warm and colder where cold, on the same side of felt.
                let further = match tie.warmth {
                    100.. => 3,
                    ..=-100 => -3,
                    _ => continue,
                };
                tie.warmth += further;
                changed = true;
            }
        }
        changed
    }),
    ("favour", |world, _| {
        let gods = world.gods.as_mut().expect("gods");
        for god in God::ALL {
            gods.of_mut(god).favour = Default::default();
        }
        true
    }),
    ("deeds and standing of the gods", |world, _| {
        let now = world.tick;
        let gods = world.gods.as_mut().expect("gods");
        let rival = gods.of_mut(God::Rival);
        rival.last_deed = Some((now - 1, EventId(1)));
        rival.told = (999, 1, EventId(1));
        true
    }),
    ("what others believe", |world, me| {
        let gods = world.gods.as_mut().expect("gods");
        let mine = gods.faith.get(&me).copied().expect("a belief");
        let mut changed = false;
        for (who, faith) in &mut gods.faith {
            if *who != me {
                changed |= *faith != mine;
                *faith = mine;
            }
        }
        changed
    }),
    // Whether somebody known is warm to them or keeps their distance is noticed.
    // What they feel for anybody else is not, nor how much.
    ("what others feel for others", |world, me| {
        let everybody = world.residents.clone();
        let ties = world.ties.as_mut().expect("ties");
        let mut changed = false;
        for from in everybody.iter().filter(|p| **p != me) {
            for to in everybody.iter().filter(|p| **p != me) {
                if let Some(tie) = ties.get_mut(*from, *to) {
                    tie.warmth = -tie.warmth - 1;
                    changed = true;
                }
            }
        }
        changed
    }),
    ("the event behind what they feel", |world, me| {
        let ties = world.ties.as_mut().expect("ties");
        let others: Vec<PersonId> = ties.of(me).iter().map(|t| t.to).collect();
        let mut changed = false;
        for to in others {
            if let Some(tie) = ties.get_mut(me, to) {
                tie.why = EventId(1);
                changed = true;
            }
        }
        changed
    }),
    ("tempers", |world, _| {
        let ties = world.ties.as_mut().expect("ties");
        ties.natures.iter_mut().for_each(|n| *n = Nature::default());
        true
    }),
    // That a neighbour's larder is low is known; what is in it is not.
    ("the pantries and purses of others", |world, me| {
        let mut changed = false;
        for home in elsewhere(world, me) {
            let low = |world: &World| days_of_food(world, home) < LOW_DAYS;
            let was = low(world);
            let grams = world.food.balance(Food::Pantry(home));
            let pence = world.money.balance(Money::Purse(home));
            let (food, silver) = (grams / 10, pence / 10);
            world.food.transfer(Food::Pantry(home), Food::Granary, food);
            world
                .money
                .transfer(Money::Purse(home), Money::Hinterland, silver);
            if low(world) != was {
                world.food.transfer(Food::Granary, Food::Pantry(home), food);
                world
                    .money
                    .transfer(Money::Hinterland, Money::Purse(home), silver);
            } else {
                changed |= food + silver > 0;
            }
        }
        changed
    }),
    ("how hungry and how well others are", |world, me| {
        for p in world.people.iter_mut().filter(|p| p.id != me) {
            (p.hunger, p.health) = (777, 333);
        }
        true
    }),
    ("the measure of the common store", |world, _| {
        world.economy.days_of_food += 1;
        true
    }),
    ("what the player ordered", |world, _| {
        world.commands.push(LoggedCommand {
            tick: world.tick,
            command: Command::Rain { mm: 9 },
            event: EventId(1),
        });
        true
    }),
    ("a fever that somebody away from there has", |world, me| {
        // Who is ill stays at home, and that is all there is to see.
        let own = world.person(me).household;
        let beside = beside(world, me, next_evening(world.tick));
        let away = world.residents.iter().copied().find(|p| {
            !beside.contains(p) && world.person(*p).household != own && {
                let person = world.person(*p);
                person.occupation == Occupation::Child
            }
        });
        let until = world.tick + 1;
        world.powers.ill.extend(away.map(|person| Illness {
            person,
            severity: 1,
            until,
            event: EventId(1),
        }));
        away.is_some()
    }),
    ("the truth about stories", |world, _| {
        let here = world.here(EventId(1));
        let tales = world.tales.as_mut().expect("tales");
        for facts in tales.facts.values_mut() {
            facts.root = Root::MadeUp;
            facts.at = here;
            facts.truly = facts.truly.map_or(Some(God::Rival), |_| None);
            facts.first.doer = facts.truly;
            facts.first.number = Crowd::One;
        }
        !tales.facts.is_empty()
    }),
    ("who else knows a story", |world, me| {
        let everybody = world.residents.clone();
        let tales = world.tales.as_mut().expect("tales");
        let mine = tales.known.of(me);
        let others = everybody.iter().filter(|p| **p != me);
        others.for_each(|p| tales.known.set(*p, mine));
        true
    }),
    ("a story they do not know", |world, me| {
        let tales = world.tales.as_mut().expect("tales");
        let known = tales.known.of(me);
        tales.held.retain(|h| known >> h.seat & 1 != 0);
        true
    }),
    ("the course of the life", |world, _| {
        let lives = world.lives.as_mut().expect("lives");
        lives.course.own.push(EventId(1));
        lives.course.over.push(PersonId(1));
        true
    }),
];

#[test]
fn no_hidden_fact_shows() {
    let mut otherwise = 0;
    // Stories can be told otherwise only once they are some years old.
    for (seed, years) in [(1, 6), (2, 6), (3, 6), (4, 6), (1, 16), (2, 16), (3, 16)] {
        let (world, me) = an_evening(seed, years);
        let before = shown(&world);
        assert!(
            before.1.beside.len() > 4 && before.1.open.len() > 4,
            "seed {seed}"
        );
        let tells = |c| {
            matches!(
                c,
                Choice::Tell {
                    change: Some(_),
                    ..
                }
            )
        };
        otherwise += before.1.open.iter().filter(|o| tells(o.choice)).count();
        for (what, change) in HIDDEN {
            let mut other = world.clone();
            assert!(change(&mut other, me), "seed {seed}: {what} is there");
            assert_eq!(shown(&other), before, "seed {seed}: {what}");
        }
    }
    assert!(otherwise > 0, "nobody could tell a story otherwise");
}

#[test]
fn no_event_shows_that_they_had_no_part_in() {
    let (world, me) = an_evening(2, 6);
    let before = shown(&world);
    let myself = world.person(me);
    // Two who are nothing to them by blood, nor beside them.
    let strangers = world.residents.iter().copied().filter(|p| {
        let other = world.person(*p);
        *p != me && kinship(&world, myself, other).is_none() && myself.partner != Some(*p)
    });
    let strangers: Vec<PersonId> = strangers.collect();
    let (a, b) = (strangers[0], strangers[1]);
    for kind in every_kind(a) {
        let mut other = world.clone();
        let home = Some(other.person(a).household);
        other.events.push(
            world.tick,
            kind.clone(),
            &[EventId(1)],
            &[a, b],
            home,
            false,
        );
        assert_eq!(shown(&other), before, "{kind:?}");
    }
}

/// What befell them they know, but not what only the log knows of it.
#[test]
fn whose_doing_it_was_does_not_show() {
    let (world, me) = an_evening(3, 6);
    let shown_with = |kind: EventKind, causes: &[EventId]| {
        let mut world = world.clone();
        world
            .events
            .push(world.tick, kind, causes, &[me], None, false);
        shown(&world)
    };
    let before = shown(&world);
    let hidden = every_kind(me).into_iter().filter(|k| {
        matches!(
            k,
            EventKind::Credited { .. }
                | EventKind::RuinFound { .. }
                | EventKind::RivalDeed(_)
                | EventKind::Command(_)
                | EventKind::PowerPaid { .. }
                | EventKind::PowerRefused { .. }
        )
    });
    let hidden: Vec<EventKind> = hidden.collect();
    assert!(hidden.len() > 10);
    for kind in hidden {
        assert_eq!(shown_with(kind.clone(), &[EventId(1)]), before, "{kind:?}");
    }
    let answer = EventKind::Answered {
        choice: Choice::Stay,
        yes: true,
        reason: crate::events::Reason::Unmoved,
    };
    assert_eq!(
        shown_with(answer.clone(), &[EventId(0)]),
        shown_with(answer, &[EventId(1)])
    );
}

/// The test above would notice.
#[test]
fn what_they_do_know_shows() {
    let (world, me) = an_evening(2, 6);
    let before = shown(&world);
    let friend = before.1.beside[0].id;
    let mut fed = world.clone();
    let kind = EventKind::FoodShared { grams: 9_000 };
    fed.events
        .push(world.tick, kind, &[EventId(1)], &[friend, me], None, false);
    let remembers = shown(&fed).0.remembers;
    assert_eq!(
        remembers.last().map(|m| m.what),
        Some(Moment::FedBy(friend))
    );
}
