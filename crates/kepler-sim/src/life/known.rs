//! What the person whose life is lived knows, and may decide this evening.
//!
//! All a front end may show while a life is lived is in [`Known`] and [`Evening`].
//! They are types of their own and hold no event, no number of anybody's feelings and
//! nothing that a god sees: not what others feel for anybody else or are like, what
//! their houses hold, what they believe, whose doing anything was or whether people
//! were right about it, nor what any answer will be. What is told of others is what a
//! villager sees or what the two went through together, and whether somebody they know
//! is warm to them or keeps their distance, which one notices, and how they are
//! thought of themselves.
//!
//! `approximate`: who stands beside somebody of an evening is drawn from their ties,
//! their neighbours and luck. Nobody's way over the square is simulated.

use std::cmp::Reverse;

use super::{ADULT_FROM, Choice, will_of};
use crate::clock::{DAY, HOUR, MONTH, Tick};
use crate::customs::{CustomKind, Form};
use crate::dice::Dice;
use crate::events::EventKind;
use crate::gods::{Feeling, God};
use crate::ids::PersonId;
use crate::ledger::{Food, Money};
use crate::people::{Occupation, Person, Sex, Status};
use crate::systems::{demography, life as acts};
use crate::tales::{About, TaleId, Telling};
use crate::ties::{FRIENDS_AT, TieKind};
use crate::works::{Stage, WorkKind};
use crate::world::{StoreBand, World};

/// An evening lasts from 18 to 21 o'clock, once a season.
const SEASON: Tick = 3 * MONTH;
const BEGINS: Tick = 18 * HOUR;
const LASTS: Tick = 3 * HOUR;
/// How far into the season it comes. Every other time a day later, so that both halves
/// of the village are met, of which only one goes out on the same day.
const DAYS_IN: Tick = 9;

/// Who stands beside somebody besides their own house: of those they know best, of
/// whom they might marry, of who is in need, and of the others who are out.
const KNOWN: usize = 5;
const MATCHES: usize = 2;
const NEEDY: usize = 2;
const OTHERS: usize = 3;
/// Warmth from which somebody is felt for, and coldness from which they are not.
const FELT: i32 = 100;

/// One person as another sees them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Met {
    pub id: PersonId,
    pub name: String,
    pub age: i32,
    pub trade: Occupation,
    pub married: bool,
    pub is: Relation,
    /// Whether their houses are at feud, which everybody knows.
    pub feud: bool,
    /// Whether their house goes short. Only of who is seen: one's own, and those one
    /// stands beside.
    pub in_need: bool,
    /// What is known of how their house is placed, what says most first, two things
    /// at most. Only of those of another house that one stands beside.
    pub lately: Vec<Lately>,
    /// What they feel for who looks at them, where one knows them well enough to
    /// tell. Only of who is seen, and only between two adults.
    pub toward: Option<Toward>,
    /// Whose child they are, as anybody can see. Only of those under [`ADULT_FROM`].
    pub child: Option<OfHouse>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Warm,
    Cold,
}

/// A young person, as the village knows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfHouse {
    /// Their father, or else their mother, who lives with them.
    pub parent: Option<(Sex, Occupation)>,
    pub next_door: bool,
}

/// Something a villager knows of a neighbour's house before asking them for anything.
/// Of a larder only that it is low, never what is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lately {
    /// One's own house fed theirs, then.
    Fed(Tick),
    /// One's own house turned theirs away, then.
    TurnedAway(Tick),
    Mourning,
    Newborn,
    LarderLow,
}

/// What somebody is to who sees them. Nothing of what they feel themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Partner,
    Parent,
    Child,
    Sibling,
    Kin,
    Love,
    Friend,
    Grudge,
    /// Liked, and disliked, without a name for it.
    Liked,
    Disliked,
    Known,
    Stranger,
}

/// What there is to eat at home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Larder {
    Bare,
    /// For less than four days.
    Days,
    Full,
}

/// Something that somebody lived through themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    Born,
    Came,
    Took(Occupation),
    Married(PersonId),
    ParentOf(PersonId),
    /// Husband or wife, parent or child died.
    Lost(PersonId),
    FedBy(PersonId),
    Fed(PersonId),
    RefusedBy(PersonId),
    Refused(PersonId),
    FellOutWith(PersonId),
    FeudWith(PersonId),
    PeaceWith(PersonId),
    Chose(Choice),
    /// What they asked for, whom, and whether they were granted it.
    Asked {
        choice: Choice,
        of: PersonId,
        yes: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Remembered {
    pub tick: Tick,
    pub what: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub who: Met,
    /// Those of their house.
    pub home: Vec<Met>,
    /// Everybody else they have ties to who lives here.
    pub people: Vec<Met>,
    pub larder: Larder,
    /// In the purse of the house, pence.
    pub silver: i64,
    /// What everybody sees of the common store.
    pub store: StoreBand,
    pub customs: [Form; 6],
    /// Works in use.
    pub works: Vec<WorkKind>,
    /// The gods they believe in themselves, and out of what.
    pub believes: Vec<(God, Feeling)>,
    /// The stories they know, in the order in which the village began to tell them.
    pub stories: Vec<Story>,
    /// What they still hold to.
    pub decided: Vec<Choice>,
    /// Their own life, oldest first.
    pub remembers: Vec<Remembered>,
}

/// A story as somebody knows it, true or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Story {
    pub tale: TaleId,
    pub about: About,
    pub told: Telling,
}

/// Something that can be decided this evening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Open {
    pub choice: Choice,
    /// Who has to be there for it, of those they stand beside.
    pub to: Option<PersonId>,
    pub minutes: Tick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evening {
    /// When they have time for the next thing, and when the evening is over.
    pub free_at: Tick,
    pub until: Tick,
    pub beside: Vec<Met>,
    /// Whether people here think well of them or little, where they can tell.
    pub standing: Option<Toward>,
    /// What there is still time for.
    pub open: Vec<Open>,
}

/// When the evening of the season `tick` is in begins.
fn evening_of(tick: Tick) -> Tick {
    let season = tick.div_euclid(SEASON);
    season * SEASON + (DAYS_IN + season % 2) * DAY + BEGINS
}

/// When the next evening begins, or the one that is not over yet did.
pub fn next_evening(now: Tick) -> Tick {
    let this = evening_of(now);
    if now < this + LASTS {
        this
    } else {
        evening_of(now + SEASON)
    }
}

/// The evening it is now: when it began and when it will be over.
pub(crate) fn tonight(now: Tick) -> Option<(Tick, Tick)> {
    let began = next_evening(now);
    (now >= began).then_some((began, began + LASTS))
}

/// When whoever is lived in has time for something, on the evening that began then.
pub(crate) fn free_at(world: &World, began: Tick) -> Tick {
    let spent = world.lives.as_ref().map(|l| &l.course);
    let spent = spent.filter(|c| c.evening == began).map_or(0, |c| c.spent);
    world.tick.max(began + spent)
}

/// Whoever is lived in, if they are here.
fn lived(world: &World) -> Option<&Person> {
    let lived = world.lives.as_ref()?.lived?;
    Some(world.person(lived)).filter(|p| p.is_resident())
}

/// What the person whose life is lived knows. `None` if nobody is lived in, or if they
/// are away from the village.
pub fn known(world: &World) -> Option<Known> {
    let me = lived(world)?;
    let home = world.household(me.household);
    let ties = world.ties.iter().flat_map(|t| t.of(me.id));
    let others = ties.map(|t| world.person(t.to));
    let others = others.filter(|p| p.is_resident() && p.household != me.household);
    let days = world.food.balance(Food::Pantry(home.id)) / world.household_need(home.id).max(1);
    let gods = world.gods.iter();
    let believes = gods.flat_map(|gods| {
        God::ALL.into_iter().filter_map(|god| {
            let faith = gods.faith(me.id, god).filter(|f| f.believes())?;
            Some((god, faith.strongest()))
        })
    });
    let standing = world.works.built.iter();
    let standing = standing.filter(|w| w.stage == Stage::Standing);
    Some(Known {
        who: met(world, me, me, true),
        home: housemates(world, me)
            .map(|p| met(world, me, p, true))
            .collect(),
        people: others.map(|p| met(world, me, p, false)).collect(),
        larder: match days {
            0 => Larder::Bare,
            1..=3 => Larder::Days,
            _ => Larder::Full,
        },
        silver: world.money.balance(Money::Purse(home.id)),
        store: world.economy.store_band,
        customs: CustomKind::ALL.map(|kind| world.customs.form(kind)),
        works: standing.map(|w| w.kind).collect(),
        believes: believes.collect(),
        stories: stories(world, me.id),
        decided: will_of(world, me.id).iter().map(|w| w.choice).collect(),
        remembers: remembers(world, me),
    })
}

/// The evening of who is lived in, with those they stand beside and what they can
/// decide. `None` if it is no evening, nobody is lived in or they are not here.
pub fn evening(world: &World) -> Option<Evening> {
    let me = lived(world)?;
    let (began, until) = tonight(world.tick)?;
    let free_at = free_at(world, began);
    let beside = beside(world, me.id, began);
    let open = acts::questions(world, me.id, &beside).into_iter();
    let open = open.filter(|q| !acts::decided_lately(world, me.id, q.choice));
    let open = open.map(|q| Open {
        choice: q.choice,
        to: q.to,
        minutes: acts::minutes(q.choice),
    });
    let beside = beside.iter().map(|p| world.person(*p));
    Some(Evening {
        free_at,
        until,
        beside: beside.map(|p| met(world, me, p, true)).collect(),
        standing: acts::standing_of(world, me.id)
            .map(|good| if good { Toward::Warm } else { Toward::Cold }),
        open: open.filter(|o| free_at + o.minutes <= until).collect(),
    })
}

fn stories(world: &World, me: PersonId) -> Vec<Story> {
    let tales = world.tales.iter();
    let known = tales.flat_map(|t| {
        t.held
            .iter()
            .filter(|h| t.knows(me, h.seat))
            .map(move |h| (t, h))
    });
    let known = known.filter_map(|(tales, held)| {
        let tale = tales.get(held.tale)?;
        Some(Story {
            tale: TaleId {
                home: world.homeland,
                nth: held.tale,
            },
            about: tales.facts(tale)?.about,
            told: tale.telling,
        })
    });
    known.collect()
}

fn housemates<'w>(world: &'w World, me: &'w Person) -> impl Iterator<Item = &'w Person> {
    let members = world.household(me.household).members.iter();
    members.map(|p| world.person(*p)).filter(|p| p.id != me.id)
}

/// Those who stand beside somebody on the evening that began then: their own house
/// first.
pub(crate) fn beside(world: &World, me: PersonId, began: Tick) -> Vec<PersonId> {
    let person = world.person(me);
    let today = began.div_euclid(DAY);
    let next_door = next_door(world, person);
    // Half the village goes out while the other half stays in, see `systems::people`.
    let out = |p: &&Person| {
        let out = (i64::from(p.id.0) + today) % 2 == 0 && p.weak.is_none();
        p.household != person.household
            && p.occupation != Occupation::Child
            && world.powers.illness(p.id).is_none()
            && (out || p.household_in(&next_door))
    };
    let others = || world.residents.iter().map(|p| world.person(*p)).filter(out);
    let mut there: Vec<PersonId> = Vec::new();
    let mut join = |mut some: Vec<(i32, PersonId)>, most: usize| {
        some.sort_unstable();
        some.retain(|(_, p)| !there.contains(p));
        there.extend(some.into_iter().take(most).map(|(_, p)| p));
    };
    if let Some(ties) = &world.ties {
        let known = others().filter_map(|p| Some((-ties.get(me, p.id)?.warmth.abs(), p.id)));
        join(known.collect(), KNOWN);
    }
    if demography::may_marry(world, person) {
        let suits = others().filter(|p| demography::may_marry(world, p));
        let suits = suits.filter(|p| demography::suits(world, person, p));
        let apart = |p: &Person| (p.age(world.tick) - person.age(world.tick)).abs();
        join(suits.map(|p| (apart(p), p.id)).collect(), MATCHES);
    }
    let needy = others().filter(|p| world.household(p.household).short.is_some());
    join(needy.map(|p| (0, p.id)).collect(), NEEDY);
    let mut dice = Dice::new(world.luck(), &format!("beside {me}"), began);
    let strangers = others().map(|p| (dice.below(1000) as i32, p.id));
    join(strangers.collect(), OTHERS);
    let mut all: Vec<PersonId> = housemates(world, person).map(|p| p.id).collect();
    all.extend(there);
    all
}

impl Person {
    fn household_in(&self, homes: &[u32]) -> bool {
        homes.contains(&self.household.0)
    }
}

/// The houses next door that are lived in.
fn next_door(world: &World, me: &Person) -> Vec<u32> {
    let plot = world.household(me.household).plot;
    let ties = world.ties.as_ref();
    let near = plot.and_then(|p| ties?.next_door.get(p as usize));
    let near = near.into_iter().flatten();
    let homes = near.filter_map(|plot| {
        let mut homes = world.resident_households();
        homes.find(|h| h.plot == Some(*plot)).map(|h| h.id.0)
    });
    homes.collect()
}

/// What is shown of one who is stood beside.
#[cfg(test)]
pub(crate) fn shown_of(world: &World, me: PersonId, other: PersonId) -> Met {
    met(world, world.person(me), world.person(other), true)
}

/// `seen`: whether they are there to be looked at.
fn met(world: &World, me: &Person, other: &Person, seen: bool) -> Met {
    let feud = world.ties.as_ref().is_some_and(|t| {
        let homes = (me.household, other.household);
        homes.0 != homes.1 && t.feud_between(world, homes.0, homes.1).is_some()
    });
    Met {
        id: other.id,
        name: other.name(),
        age: other.age(world.tick),
        trade: other.occupation,
        married: other.partner.is_some(),
        is: relation(world, me, other),
        feud,
        in_need: seen && world.household(other.household).short.is_some(),
        lately: if seen {
            lately(world, me, other)
        } else {
            Vec::new()
        },
        toward: toward(world, me, other).filter(|_| seen),
        child: of_house(world, me, other),
    }
}

fn toward(world: &World, me: &Person, other: &Person) -> Option<Toward> {
    let grown = |p: &Person| p.age(world.tick) >= ADULT_FROM;
    if me.id == other.id || !grown(me) || !grown(other) {
        return None;
    }
    let ties = world.ties.as_ref()?;
    // Whom one has had nothing to do with, one cannot read.
    ties.get(me.id, other.id)?;
    let felt = ties.get(other.id, me.id)?.warmth;
    match felt {
        _ if felt >= FELT => Some(Toward::Warm),
        _ if felt <= -FELT => Some(Toward::Cold),
        _ => None,
    }
}

fn of_house(world: &World, me: &Person, other: &Person) -> Option<OfHouse> {
    if other.age(world.tick) >= ADULT_FROM {
        return None;
    }
    let parents = [other.father, other.mother].into_iter().flatten();
    let mut parents = parents.map(|p| world.person(p));
    let parent = parents.find(|p| p.is_resident() && p.household == other.household);
    Some(OfHouse {
        parent: parent.map(|p| (p.sex, p.occupation)),
        next_door: other.household_in(&next_door(world, me)),
    })
}

fn lately(world: &World, me: &Person, other: &Person) -> Vec<Lately> {
    let home = other.household;
    if home == me.household {
        return Vec::new();
    }
    let owed = acts::owed(world, me.id, other.id).map(|(fed, _, at)| {
        if fed {
            Lately::Fed(at)
        } else {
            Lately::TurnedAway(at)
        }
    });
    let low = acts::days_of_food(world, home) < acts::LOW_DAYS;
    let all = [
        owed,
        acts::mourns(world, home).map(|_| Lately::Mourning),
        acts::newborn(world, home).map(|_| Lately::Newborn),
        low.then_some(Lately::LarderLow),
    ];
    all.into_iter().flatten().take(2).collect()
}

fn relation(world: &World, me: &Person, other: &Person) -> Relation {
    if me.partner == Some(other.id) {
        return Relation::Partner;
    }
    let felt = world.ties.as_ref().and_then(|t| t.get(me.id, other.id));
    // A grudge says more than blood.
    if felt.is_some_and(|t| t.kind == TieKind::Grudge) {
        return Relation::Grudge;
    }
    if demography::is_parent(other, me) {
        return Relation::Parent;
    }
    if demography::is_parent(me, other) {
        return Relation::Child;
    }
    if demography::are_siblings(me, other) {
        return Relation::Sibling;
    }
    match felt {
        Some(tie) if tie.kind == TieKind::Love => Relation::Love,
        Some(tie) if tie.kind == TieKind::Friend || tie.warmth >= FRIENDS_AT => Relation::Friend,
        _ if demography::kinship(world, me, other).is_some() => Relation::Kin,
        Some(tie) if tie.warmth >= FELT => Relation::Liked,
        Some(tie) if tie.warmth <= -FELT => Relation::Disliked,
        Some(_) => Relation::Known,
        None => Relation::Stranger,
    }
}

/// What somebody went through themselves. What others did unseen, such as beginning to
/// hate them, is not among it.
fn remembers(world: &World, me: &Person) -> Vec<Remembered> {
    let log = world.events.history(me.id).iter();
    let log = log.filter_map(|e| world.events.get(*e));
    let own = log.filter_map(|event| {
        let first = event.people.first() == Some(&me.id);
        let other = event.people.iter().copied().find(|p| *p != me.id);
        let what = match event.kind {
            EventKind::Born => Moment::Born,
            EventKind::Arrived { .. } | EventKind::Settled { .. } => Moment::Came,
            EventKind::CameOfAge { occupation } => Moment::Took(occupation),
            EventKind::TradeTaken { to, .. } => Moment::Took(to),
            EventKind::Married => Moment::Married(other?),
            EventKind::FoodShared { .. } if first => Moment::Fed(other?),
            EventKind::FoodShared { .. } => Moment::FedBy(other?),
            EventKind::FoodRefused if first => Moment::Refused(other?),
            EventKind::FoodRefused => Moment::RefusedBy(other?),
            EventKind::FellOut if first => Moment::FellOutWith(other?),
            EventKind::FeudBegan { .. } | EventKind::FeudTakenUp { .. } => Moment::FeudWith(other?),
            EventKind::FeudEnded { .. } => Moment::PeaceWith(other?),
            EventKind::Chosen { choice } if first => Moment::Chose(choice),
            EventKind::Answered { choice, yes, .. } if !first => Moment::Asked {
                choice,
                of: other?,
                yes,
            },
            _ => return None,
        };
        Some(Remembered {
            tick: event.tick,
            what,
        })
    });
    let mut all: Vec<Remembered> = own.collect();
    let born = world.people.iter().filter(|p| demography::is_parent(me, p));
    all.extend(born.map(|p| Remembered {
        tick: p.born,
        what: Moment::ParentOf(p.id),
    }));
    // The dead stay married.
    let close = world.people.iter().filter(|p| {
        demography::is_parent(me, p) || demography::is_parent(p, me) || p.partner == Some(me.id)
    });
    let lost = close.filter_map(|p| match p.status {
        // Who died elsewhere is not heard of.
        Status::Dead { at } if at >= me.born && !died_away(world, p.id) => Some(Remembered {
            tick: at,
            what: Moment::Lost(p.id),
        }),
        _ => None,
    });
    let lost: Vec<Remembered> = lost.collect();
    all.extend(lost);
    all.sort_by_key(|m| (m.tick, Reverse(matches!(m.what, Moment::Born))));
    all
}

fn died_away(world: &World, who: PersonId) -> bool {
    let log = world.events.history(who).iter().rev();
    let mut log = log.filter_map(|e| world.events.get(*e));
    let died = log.find(|e| matches!(e.kind, EventKind::Died { .. }));
    died.is_none_or(|e| e.approximate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::YEAR;

    #[test]
    fn there_is_one_evening_a_season_and_both_halves_of_the_village_are_met() {
        let mut now = 0;
        let mut days = Vec::new();
        for _ in 0..8 {
            let began = next_evening(now);
            assert_eq!(next_evening(began + LASTS - 1), began);
            assert_eq!(tonight(began), Some((began, began + LASTS)));
            assert_eq!(tonight(began - 1), None);
            assert_eq!(tonight(began + LASTS), None);
            days.push(began / DAY);
            now = began + LASTS;
        }
        assert!(now > YEAR && now < 3 * YEAR);
        assert!(days.windows(2).all(|d| d[0] % 2 != d[1] % 2), "{days:?}");
        let season = |d: &i64| d * DAY / SEASON;
        assert!(days.iter().map(season).eq(0..8), "{days:?}");
    }
}
