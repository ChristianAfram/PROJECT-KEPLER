//! One life at a time that the player lives, as data: whose it is, and what they
//! chose there.
//!
//! A choice is kept as that person's will. The systems that own a decision ask for
//! it here where they would else go by ties, and hold to it as they would to the
//! person's own mind. Where nobody has decided anything, nature does. What each choice
//! brings about is up to those systems and `systems::life`.
//!
//! Who lives a life knows what that person knows. A front end shows [`known`] and
//! [`evening`] while a life is lived, and nothing else of the village; what became of
//! a choice ([`became`]) is for afterwards.

mod became;
mod known;
#[cfg(test)]
mod leaks;

pub use became::{Became, Lasting, became, choices, reached};
pub use known::{
    Evening, Known, Larder, Lately, Met, Moment, OfHouse, Open, Relation, Remembered, Story,
    Toward, evening, known, next_evening,
};
pub(crate) use known::{beside, free_at, tonight};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::clock::{Tick, YEAR};
use crate::commands::Command;
use crate::customs::Form;
use crate::events::{EventKind, Refusal};
use crate::gods::God;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::people::{Occupation, Person};
use crate::systems::demography;
use crate::tales::{Slot, TaleId, Telling};
use crate::ties::Ties;
use crate::works::WorkKind;
use crate::world::World;

/// What somebody can decide for themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    Trade(Occupation),
    Court(PersonId),
    Refuse(PersonId),
    /// To feed a household in need, or not to.
    Give(HouseholdId),
    Deny(HouseholdId),
    Quarrel(PersonId),
    Forgive(PersonId),
    SpeakForWork(WorkKind),
    SpeakForCustom(Form),
    /// Tell a story as they know it, or with one slot changed.
    Tell {
        tale: TaleId,
        change: Option<Slot>,
    },
    Pray(God),
    TurnAway(God),
    Stay,
    Go,
    /// Lead others out to found a place of their own.
    LeadOut,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Trade(trade) => {
                f.write_str("trade ")?;
                f.write_str(trade.name())
            }
            Self::Court(who) => write!(f, "court {who}"),
            Self::Refuse(who) => write!(f, "refuse {who}"),
            Self::Give(home) => write!(f, "give {home}"),
            Self::Deny(home) => write!(f, "deny {home}"),
            Self::Quarrel(who) => write!(f, "quarrel {who}"),
            Self::Forgive(who) => write!(f, "forgive {who}"),
            Self::SpeakForWork(work) => write!(f, "speak-for {}", work.name()),
            Self::SpeakForCustom(form) => write!(f, "speak-for {}", form_name(*form)),
            Self::Tell { tale, change: None } => write!(f, "tell {tale}"),
            Self::Tell {
                tale,
                change: Some(slot),
            } => write!(f, "tell {tale} {}", slot.name()),
            Self::Pray(god) => write!(f, "pray {god}"),
            Self::TurnAway(god) => write!(f, "turn-away {god}"),
            Self::Stay => f.write_str("stay"),
            Self::Go => f.write_str("go"),
            Self::LeadOut => f.write_str("lead-out"),
        }
    }
}

impl std::str::FromStr for Choice {
    type Err = String;

    /// As `Display` prints it.
    fn from_str(s: &str) -> Result<Self, String> {
        let words: Vec<&str> = s.split_whitespace().collect();
        let person = |given: &str| {
            let person = given.parse::<PersonId>();
            person.map_err(|_| format!("'{given}' is not a person; name one like p17"))
        };
        let home = |given: &str| {
            let home = given.parse::<HouseholdId>();
            home.map_err(|_| format!("'{given}' is not a household; name one like h17"))
        };
        let god = |given: &str| match given {
            "you" => Ok(God::You),
            "rival" => Ok(God::Rival),
            _ => Err(format!("'{given}' is no god; say you or rival")),
        };
        Ok(match words[..] {
            ["trade", trade] => {
                let found = TRADES.into_iter().find(|t| t.name() == trade);
                Self::Trade(found.ok_or_else(|| {
                    let names = TRADES.map(Occupation::name).join(", ");
                    format!("'{trade}' is not a trade; expected one of {names}")
                })?)
            }
            ["court", who] => Self::Court(person(who)?),
            ["refuse", who] => Self::Refuse(person(who)?),
            ["give", to] => Self::Give(home(to)?),
            ["deny", to] => Self::Deny(home(to)?),
            ["quarrel", who] => Self::Quarrel(person(who)?),
            ["forgive", who] => Self::Forgive(person(who)?),
            ["speak-for", what] => match FORMS.iter().find(|(_, name)| *name == what) {
                Some((form, _)) => Self::SpeakForCustom(*form),
                None => Self::SpeakForWork(what.parse().map_err(|e: String| {
                    let names = FORMS.map(|(_, name)| name).join(", ");
                    format!("'{what}' is neither a work nor a custom; {e}, or {names}")
                })?),
            },
            ["tell", tale] => Self::Tell {
                tale: tale.parse()?,
                change: None,
            },
            ["tell", tale, slot] => Self::Tell {
                tale: tale.parse()?,
                change: Some(slot.parse()?),
            },
            ["pray", to] => Self::Pray(god(to)?),
            ["turn-away", from] => Self::TurnAway(god(from)?),
            ["stay"] => Self::Stay,
            ["go"] => Self::Go,
            ["lead-out"] => Self::LeadOut,
            _ => {
                return Err(format!(
                    "'{s}' is not a choice; expected trade, court, refuse, give, deny, quarrel, \
                     forgive, speak-for, tell, pray, turn-away, stay, go or lead-out"
                ));
            }
        })
    }
}

/// What somebody can decide to work as.
const TRADES: [Occupation; 6] = [
    Occupation::Farmer,
    Occupation::Woodcutter,
    Occupation::Crafter,
    Occupation::Hunter,
    Occupation::Fisher,
    Occupation::Herder,
];

/// One word for every form of a custom, as the command line takes it.
pub const FORMS: [(Form, &str); 21] = [
    (Form::HandsFirst, "hands-first"),
    (Form::ByPurse, "by-purse"),
    (Form::PoorHelped, "poor-helped"),
    (Form::ByHead, "by-head"),
    (Form::SoldSoon, "sold-soon"),
    (Form::SomeSpare, "some-spare"),
    (Form::DeepStores, "deep-stores"),
    (Form::TwoHarvests, "two-harvests"),
    (Form::OwnHearth, "own-hearth"),
    (Form::UnderOneRoof, "under-one-roof"),
    (Form::GreatHouse, "great-house"),
    (Form::KinOnly, "kin-only"),
    (Form::Welcome, "welcome"),
    (Form::SentFor, "sent-for"),
    (Form::WeeklyDay, "weekly-day"),
    (Form::MiddayRest, "midday-rest"),
    (Form::Fireside, "fireside"),
    (Form::Feast, "feast"),
    (Form::TakesFreely, "takes-freely"),
    (Form::SparesSome, "spares-some"),
    (Form::SparesMuch, "spares-much"),
];

fn form_name(form: Form) -> &'static str {
    let named = FORMS.iter().find(|(f, _)| *f == form);
    named.map_or("custom", |(_, name)| name)
}

impl Occupation {
    /// One word, as the command line takes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Child => "child",
            Self::Farmer => "farmer",
            Self::Woodcutter => "woodcutter",
            Self::Crafter => "crafter",
            Self::Elder => "elder",
            Self::Hunter => "hunter",
            Self::Fisher => "fisher",
            Self::Herder => "herder",
        }
    }
}

impl Choice {
    /// How long somebody holds to it.
    fn holds(self) -> Tick {
        match self {
            // Asked and granted, it is done soon or not at all.
            Self::Trade(_)
            | Self::Court(_)
            | Self::SpeakForWork(_)
            | Self::SpeakForCustom(_)
            | Self::Go
            | Self::LeadOut
            | Self::Tell { .. } => YEAR,
            Self::Refuse(_)
            | Self::Give(_)
            | Self::Deny(_)
            | Self::Quarrel(_)
            | Self::Forgive(_)
            | Self::Stay => 5 * YEAR,
            Self::Pray(_) | Self::TurnAway(_) => 100 * YEAR,
        }
    }

    /// Whether nobody can want both.
    fn excludes(self, other: Self) -> bool {
        use Choice as C;
        match (self, other) {
            (C::Trade(_), C::Trade(_)) | (C::Court(_), C::Court(_)) => true,
            (C::Court(a) | C::Refuse(a), C::Court(b) | C::Refuse(b)) => a == b,
            (C::Give(a) | C::Deny(a), C::Give(b) | C::Deny(b)) => a == b,
            (C::Quarrel(a) | C::Forgive(a), C::Quarrel(b) | C::Forgive(b)) => a == b,
            (C::Pray(a) | C::TurnAway(a), C::Pray(b) | C::TurnAway(b)) => a == b,
            (C::Stay | C::Go | C::LeadOut, C::Stay | C::Go | C::LeadOut) => true,
            _ => false,
        }
    }
}

/// Something somebody has made up their mind about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Will {
    pub choice: Choice,
    pub since: Tick,
    /// What comes of it cites this: their `Chosen` or, where another had to agree,
    /// the `Answered` that did.
    pub event: EventId,
}

/// Whose life the player lives now, and what is still willed from any that was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lives {
    pub lived: Option<PersonId>,
    /// Of those who were lived in, and of who promised them something. Oldest first.
    pub wills: BTreeMap<PersonId, Vec<Will>>,
    pub(crate) course: Course,
}

/// How far the present life has come. Empty until somebody is lived in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Course {
    /// When the evening began on which something was last decided, and how long that
    /// has taken.
    pub evening: Tick,
    pub spent: Tick,
    /// Whose life was given up for good.
    pub over: Vec<PersonId>,
    pub passing: Option<Passing>,
    /// Every event that is in the log only because somebody was lived in, in order.
    pub own: Vec<EventId>,
    /// In a realm, the commands to this land since the first life in any, with how many
    /// had been given in all lands before: a power used in one land ends a life in
    /// another, so of two in the same minute it matters which came first.
    pub turns: Vec<(EventId, u32)>,
}

/// Who was lived in has died, and nobody is lived in yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Passing {
    pub dead: PersonId,
    pub died: EventId,
    pub heir: Option<Heir>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Heir {
    pub person: PersonId,
    /// What made the two what they were to each other, if that chose the heir.
    pub tie: Option<EventId>,
    pub by: HeirBy,
}

/// Why it is this one among those who stood as near to the dead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeirBy {
    /// Nobody else stood as near.
    Only,
    /// The dead were closer to this one than to any other of them.
    Closest,
    /// None was closer than this one, who is the eldest of the closest.
    Eldest,
    /// No kin: this one heard most of their stories.
    Told,
}

/// Why this one is, or was, the heir of whoever was lived in. `None` for who never was.
pub fn why_heir(world: &World, heir: PersonId) -> Option<HeirBy> {
    let waiting = world.lives.as_ref()?.course.passing.and_then(|p| p.heir);
    if let Some(waiting) = waiting.filter(|h| h.person == heir) {
        return Some(waiting.by);
    }
    let history = world.events.history(heir).iter().rev();
    let mut events = history.filter_map(|e| world.events.get(*e));
    events.find_map(|e| match e.kind {
        EventKind::LifeHandedOn { by } if e.people.first() == Some(&heir) => Some(by),
        _ => None,
    })
}

impl Lives {
    /// For loading: everybody named here and every event exists.
    pub(crate) fn is_possible(&self, world: &World) -> bool {
        let person = |p: &PersonId| p.index() < world.people.len();
        let event = |e: &EventId| e.index() < world.events.len();
        let course = &self.course;
        let passing = course.passing.iter();
        self.lived.iter().chain(&course.over).all(person)
            && self.wills.keys().all(person)
            && self.wills.values().flatten().all(|w| event(&w.event))
            && course.own.iter().all(event)
            && course.own.is_sorted()
            && course.turns.iter().all(|(e, _)| event(e))
            && passing.clone().all(|p| person(&p.dead) && event(&p.died))
            && passing
                .filter_map(|p| p.heir)
                .all(|h| person(&h.person) && h.tie.iter().all(event))
    }

    /// Somebody has made up their mind.
    pub(crate) fn will(&mut self, person: PersonId, will: Will) {
        let wills = self.wills.entry(person).or_default();
        wills.retain(|w| !w.choice.excludes(will.choice));
        wills.push(will);
    }

    /// What was wanted is done, or can no longer be.
    pub(crate) fn drop_will(&mut self, person: PersonId, done: impl Fn(Choice) -> bool) {
        if let Some(wills) = self.wills.get_mut(&person) {
            wills.retain(|w| !done(w.choice));
        }
        self.wills.retain(|_, wills| !wills.is_empty());
    }
}

impl World {
    /// The number this event would have, had nobody ever been lived in. For streams
    /// of dice that are named after an event: to live a life and do nothing in it
    /// must not change anybody's luck.
    pub(crate) fn unlived(&self, event: EventId) -> EventId {
        let own = self.lives.as_ref().map_or(&[][..], |l| &l.course.own);
        EventId(event.0 - own.partition_point(|e| *e < event) as u32)
    }
}

/// Where the player is in their life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// They live no life here.
    God,
    Lives(PersonId),
    /// This one has left the village, and their life goes on without the player.
    Away(PersonId),
    /// The first has died, and the second is still a child.
    Waits {
        dead: PersonId,
        heir: PersonId,
    },
}

pub fn standing(world: &World) -> Standing {
    let Some(lives) = &world.lives else {
        return Standing::God;
    };
    let heir = lives.course.passing.and_then(|p| Some((p.dead, p.heir?)));
    match (lives.lived, heir) {
        (Some(p), _) if world.person(p).is_resident() => Standing::Lives(p),
        // Whoever died today is not away.
        (Some(p), None) if !world.person(p).is_dead() => Standing::Away(p),
        (_, Some((dead, heir))) => Standing::Waits {
            dead,
            heir: heir.person,
        },
        _ => Standing::God,
    }
}

/// Why this person's life cannot be taken up now, `None` if it can. For a front end
/// to offer it only where the command would be obeyed.
pub fn refusal_to_live(world: &World, person: PersonId) -> Option<Refusal> {
    let command = Command::Live { person };
    crate::systems::life::refusal(world, command)
}

/// A story as the one lived in would tell it by [`Choice::Tell`], for a front end
/// to say what they would be saying. `None` where nobody is lived in or the story
/// could not be told so.
pub fn would_tell(world: &World, tale: TaleId, change: Option<Slot>) -> Option<Telling> {
    let Standing::Lives(who) = standing(world) else {
        return None;
    };
    crate::systems::tales::as_told(world, who, tale, change)
}

/// What this person has made up their mind about, oldest first. Nothing for whoever
/// was never lived in and promised nothing to who was, and in a world without lives.
pub fn will_of(world: &World, person: PersonId) -> &[Will] {
    let lives = world.lives.as_ref();
    let will = lives.and_then(|l| l.wills.get(&person));
    will.map_or(&[], Vec::as_slice)
}

// ---- what a will decides ---------------------------------------------------

/// The latest of what this person still holds to that `asked` is about.
fn decided<T>(
    world: &World,
    person: PersonId,
    asked: impl Fn(Choice) -> Option<T>,
) -> Option<(T, EventId)> {
    let wills = will_of(world, person).iter().rev();
    let mut held = wills.filter(|w| world.tick - w.since < w.choice.holds());
    held.find_map(|w| Some((asked(w.choice)?, w.event)))
}

/// Whether somebody has decided just this and holds to it.
pub(crate) fn holds_to(world: &World, person: PersonId, choice: Choice) -> bool {
    decided(world, person, |c| (c == choice).then_some(())).is_some()
}

/// The trade somebody wants, and why.
pub(crate) fn trade(world: &World, person: PersonId) -> Option<(Occupation, EventId)> {
    decided(world, person, |c| match c {
        Choice::Trade(trade) => Some(trade),
        _ => None,
    })
}

/// To whom somebody is promised who could still marry them.
pub(crate) fn promised(world: &World, person: PersonId) -> Option<(PersonId, EventId)> {
    decided(world, person, |c| match c {
        Choice::Court(who) => {
            let other = world.person(who);
            (other.is_resident() && other.partner.is_none()).then_some(who)
        }
        _ => None,
    })
}

/// The decision because of which [`will_not_have`] is so, whether it is a refusal
/// rather than a promise to somebody else.
pub(crate) fn why_will_not_have(
    world: &World,
    a: PersonId,
    b: PersonId,
) -> Option<(bool, EventId)> {
    [(a, b), (b, a)].into_iter().find_map(|(one, other)| {
        let refused = decided(world, one, |c| (c == Choice::Refuse(other)).then_some(()));
        let promised = promised(world, one).filter(|(to, _)| *to != other);
        let refused = refused.map(|(_, event)| (true, event));
        refused.or_else(|| promised.map(|(_, event)| (false, event)))
    })
}

/// The decision that keeps this house where it is.
pub(crate) fn why_house_stays(world: &World, home: HouseholdId) -> Option<EventId> {
    let members = world.household(home).members.iter();
    let mut stay = members.filter(|p| stays(world, **p));
    stay.find_map(|p| moves(world, *p).map(|(_, why)| why))
}

/// Whether one of these two will not have the other, or is promised elsewhere.
pub(crate) fn will_not_have(world: &World, a: PersonId, b: PersonId) -> bool {
    [(a, b), (b, a)].into_iter().any(|(one, other)| {
        let refused = decided(world, one, |c| (c == Choice::Refuse(other)).then_some(()));
        refused.is_some() || promised(world, one).is_some_and(|(to, _)| to != other)
    })
}

/// Who of this house has decided whether it feeds another, how, and why.
pub(crate) fn feeds(
    world: &World,
    home: HouseholdId,
    other: HouseholdId,
) -> Option<(PersonId, bool, EventId)> {
    let mut members = world.household(home).members.iter();
    members.find_map(|p| {
        let (gives, why) = decided(world, *p, |c| match c {
            Choice::Give(to) if to == other => Some(true),
            Choice::Deny(to) if to == other => Some(false),
            _ => None,
        })?;
        Some((*p, gives, why))
    })
}

fn moves(world: &World, person: PersonId) -> Option<(bool, EventId)> {
    decided(world, person, |c| match c {
        Choice::Stay => Some(false),
        Choice::Go | Choice::LeadOut => Some(true),
        _ => None,
    })
}

/// Whether somebody has decided to stay.
pub(crate) fn stays(world: &World, person: PersonId) -> bool {
    moves(world, person).is_some_and(|(goes, _)| !goes)
}

/// Whether somebody here has decided that they all stay.
pub(crate) fn house_stays(world: &World, home: HouseholdId) -> bool {
    let mut members = world.household(home).members.iter();
    members.any(|p| stays(world, *p))
}

/// Who has decided to go, and why.
pub(crate) fn goes(world: &World) -> Vec<(PersonId, EventId)> {
    let willed = world.lives.iter().flat_map(|l| l.wills.keys());
    let goes = willed.filter_map(|p| {
        let (goes, why) = moves(world, *p)?;
        (goes && world.person(*p).is_resident()).then_some((*p, why))
    });
    goes.collect()
}

/// Who has spoken for a work and was listened to, and why.
pub(crate) fn spoken_for(world: &World) -> Option<(PersonId, WorkKind, EventId)> {
    let mut willed = world.lives.iter().flat_map(|l| l.wills.keys());
    willed.find_map(|p| {
        let (work, why) = decided(world, *p, |c| match c {
            Choice::SpeakForWork(work) => Some(work),
            _ => None,
        })?;
        world.person(*p).is_resident().then_some((*p, work, why))
    })
}

/// Whether somebody has decided to pray to this god, or never to.
pub(crate) fn prays(world: &World, person: PersonId, god: God) -> Option<bool> {
    let decided = decided(world, person, |c| match c {
        Choice::Pray(to) if to == god => Some(true),
        Choice::TurnAway(from) if from == god => Some(false),
        _ => None,
    });
    decided.map(|(prays, _)| prays)
}

// ---- who comes after -------------------------------------------------------

/// From this age on a life can be lived.
pub const LIVED_FROM: i32 = 14;

/// From this age on somebody is asked to stand behind something, and may be courted.
pub const ADULT_FROM: i32 = 18;

/// In whom the life of somebody who has died goes on: the grown child they were
/// closest to, else husband or wife, else the nearest kin, and of these whom they were
/// closest to. If only children are left, the closest of them, who has to grow up
/// first. Who leaves no kin goes on in the grown villager they told most stories to.
/// `ties` as they were before the dead were let go.
pub(crate) fn heir(world: &World, ties: Option<&Ties>, dead: PersonId) -> Option<Heir> {
    let gone = world.person(dead);
    let grown = |p: PersonId| world.person(p).age(world.tick) >= LIVED_FROM;
    let close = |p: PersonId| ties.map_or(0, |t| t.warmth(p, dead) + t.warmth(dead, p));
    let closest = |of: Vec<PersonId>| {
        // Of equals the eldest.
        let first = |p: &PersonId| (close(*p), std::cmp::Reverse((world.person(*p).born, *p)));
        let best = of.iter().map(|p| close(*p)).max()?;
        let as_close = of.iter().filter(|p| close(**p) == best).count();
        let by = match (of.len(), as_close) {
            (1, _) => HeirBy::Only,
            (_, 1) => HeirBy::Closest,
            _ => HeirBy::Eldest,
        };
        let person = of.into_iter().max_by_key(first)?;
        let tie = ties.and_then(|t| t.get(person, dead)).map(|t| t.why);
        Some(Heir { person, tie, by })
    };
    let others = || world.residents.iter().copied().filter(|p| *p != dead);
    let children = || others().filter(|p| demography::is_parent(gone, world.person(*p)));
    let kin = |age: &dyn Fn(PersonId) -> bool| {
        let kin = others().filter(|p| age(*p));
        let kin = kin.filter_map(|p| Some((demography::kinship(world, gone, world.person(p))?, p)));
        let kin: Vec<(u8, PersonId)> = kin.collect();
        let nearest = kin.iter().map(|k| k.0).min();
        let nearest = kin.iter().filter(|k| Some(k.0) == nearest);
        nearest.map(|k| k.1).collect::<Vec<_>>()
    };
    closest(children().filter(|p| grown(*p)).collect())
        .or_else(|| closest(partner(world, dead).into_iter().collect()))
        .or_else(|| closest(kin(&grown)))
        .or_else(|| closest(children().collect()))
        .or_else(|| closest(kin(&|p| !grown(p))))
        .or_else(|| told_most(world, dead))
}

/// The grown villager somebody told most stories to, and the last time they did. Of
/// equals whom they told last.
fn told_most(world: &World, dead: PersonId) -> Option<Heir> {
    let mut told: BTreeMap<PersonId, (usize, EventId)> = BTreeMap::new();
    let log = world.events.history(dead).iter();
    for event in log.filter_map(|e| world.events.get(*e)) {
        let choice = match event.kind {
            EventKind::Chosen { choice } => choice,
            _ => continue,
        };
        if let (Choice::Tell { .. }, [teller, hearer]) = (choice, &event.people[..])
            && *teller == dead
        {
            let so_far = told.entry(*hearer).or_insert((0, event.id));
            *so_far = (so_far.0 + 1, event.id);
        }
    }
    let grown = |p: &Person| p.is_resident() && p.age(world.tick) >= LIVED_FROM;
    let told = told.into_iter().filter(|(p, _)| grown(world.person(*p)));
    let (person, (_, last)) = told.max_by_key(|(_, so_far)| *so_far)?;
    Some(Heir {
        person,
        tie: Some(last),
        by: HeirBy::Told,
    })
}

/// Whom somebody who has died was married to, if they still live here. The dead stay
/// married.
fn partner(world: &World, dead: PersonId) -> Option<PersonId> {
    let partner = world.person(dead).partner?;
    world.person(partner).is_resident().then_some(partner)
}

#[cfg(test)]
pub(crate) use known::shown_of;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::customs::Tradition;
    use crate::gods::WithGods;
    use crate::homeland::Homeland;
    use crate::people::Status;
    use crate::sim::Sim;
    use crate::tales::WithMyths;
    use crate::ties::Bonds;

    #[test]
    fn every_choice_is_read_back_as_it_is_printed() {
        let (who, home) = (PersonId(3), HouseholdId(2));
        let tale = TaleId {
            home: Homeland::Woods,
            nth: 4,
        };
        let mut all = vec![
            Choice::Court(who),
            Choice::Refuse(who),
            Choice::Give(home),
            Choice::Deny(home),
            Choice::Quarrel(who),
            Choice::Forgive(who),
            Choice::Tell { tale, change: None },
            Choice::Tell {
                tale,
                change: Some(Slot::Doer),
            },
            Choice::Stay,
            Choice::Go,
            Choice::LeadOut,
        ];
        all.extend(TRADES.map(Choice::Trade));
        all.extend(FORMS.map(|(form, _)| Choice::SpeakForCustom(form)));
        all.extend(WorkKind::ALL.map(Choice::SpeakForWork));
        all.extend(God::ALL.map(Choice::Pray));
        all.extend(God::ALL.map(Choice::TurnAway));
        for choice in all {
            assert_eq!(choice.to_string().parse(), Ok(choice));
        }
        assert!("court".parse::<Choice>().is_err());
        assert!("speak-for peace".parse::<Choice>().is_err());
    }

    fn village(seed: u64) -> World {
        let sim = Sim::found_among(Homeland::Woods, seed, Tradition::Living, WithGods::On);
        let mut sim = sim.with_ties(Bonds::On).with_myths(WithMyths::On);
        sim.advance_years(12);
        sim.into_world()
    }

    /// Whom the heir is to the dead, in the order of the rule.
    #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Whom {
        GrownChild,
        Spouse,
        GrownKin,
        Child,
        YoungKin,
    }

    fn whom(world: &World, dead: PersonId, other: PersonId) -> Option<Whom> {
        let (a, b) = (world.person(dead), world.person(other));
        let grown = b.age(world.tick) >= LIVED_FROM;
        let kin = demography::kinship(world, a, b).is_some();
        if demography::is_parent(a, b) {
            Some(if grown { Whom::GrownChild } else { Whom::Child })
        } else if a.partner == Some(other) {
            Some(Whom::Spouse)
        } else {
            kin.then_some(if grown {
                Whom::GrownKin
            } else {
                Whom::YoungKin
            })
        }
    }

    #[test]
    fn a_life_is_offered_where_the_command_is_obeyed() {
        let mut sim = Sim::from_world(village(3));
        let world = sim.world();
        let ages = |p: &PersonId| world.person(*p).age(world.tick);
        let grown = world.residents.iter().copied();
        let grown = grown.filter(|p| ages(p) >= LIVED_FROM).min();
        let young = world.residents.iter().copied();
        let young = young.filter(|p| ages(p) < LIVED_FROM).min();
        let (grown, young) = (grown.expect("grown"), young.expect("young"));
        assert_eq!(refusal_to_live(world, grown), None);
        assert_eq!(refusal_to_live(world, young), Some(Refusal::NobodyToLive));
        sim.apply(Command::Live { person: grown });
        assert_eq!(standing(sim.world()), Standing::Lives(grown));
        assert_eq!(refusal_to_live(sim.world(), grown), Some(Refusal::Living));
    }

    #[test]
    fn the_heir_is_a_grown_child_then_the_spouse_then_kin() {
        let mut world = village(3);
        let ties = world.ties.clone().expect("ties");
        let mut seen = std::collections::BTreeMap::new();
        for dead in world.residents.clone() {
            // One after the other they leave, and the next in line takes their place.
            let all = (world.residents.clone(), world.people.clone());
            loop {
                let mut others = world.residents.iter().filter(|p| **p != dead);
                let best = others.by_ref().filter_map(|p| whom(&world, dead, *p)).min();
                let Some(heir) = heir(&world, Some(&ties), dead) else {
                    assert_eq!(best, None, "{dead} has nobody");
                    break;
                };
                let is = whom(&world, dead, heir.person);
                assert_eq!(is, best, "{} for {dead}", heir.person);
                let close = |p: PersonId| ties.warmth(p, dead) + ties.warmth(dead, p);
                if is == Some(Whom::GrownChild) {
                    let others = world.residents.iter().copied();
                    let others = others.filter(|p| whom(&world, dead, *p) == is);
                    let others: Vec<PersonId> = others.collect();
                    assert!(others.iter().all(|p| close(*p) <= close(heir.person)));
                    let as_close = others.iter().filter(|p| close(**p) == close(heir.person));
                    let born = |p: PersonId| (world.person(p).born, p);
                    match (heir.by, as_close.clone().count()) {
                        (HeirBy::Only, n) => assert_eq!((others.len(), n), (1, 1)),
                        (HeirBy::Closest, n) => assert_eq!(n, 1),
                        (HeirBy::Eldest, n) => {
                            assert!(n > 1);
                            assert!(as_close.clone().all(|p| born(heir.person) <= born(*p)));
                        }
                        (HeirBy::Told, _) => panic!("a child is kin"),
                    }
                }
                *seen.entry(is).or_insert(0) += 1;
                world.residents.retain(|p| *p != heir.person);
                world.people[heir.person.index()].status = Status::Dead { at: world.tick };
            }
            (world.residents, world.people) = all;
        }
        assert_eq!(seen.len(), 5, "{seen:?}");
    }
}
