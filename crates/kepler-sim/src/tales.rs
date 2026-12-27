//! What a village tells of its past, as data: tellings, and what they go back to.
//!
//! A [`Telling`] is six slots and never text; `narrate` finds the words. Every
//! [`Tale`] is one telling and stays as it is: when a story changes, is heard
//! elsewhere or runs together with another, a new one is made that names the one
//! before it. So the first telling and the changes since always give the telling of
//! today, and [`Facts`] say what the first one went back to. How stories come about,
//! wander and change is up to `systems::tales`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::customs::Form;
use crate::events::{EventKind, Far};
use crate::gods::God;
use crate::homeland::Homeland;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::works::WorkKind;
use crate::world::World;

/// Whether villages tell stories, and whether the player can live among their
/// people. Chosen at the founding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WithMyths {
    #[default]
    Off,
    On,
}

impl std::fmt::Display for WithMyths {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Off => "off",
            Self::On => "on",
        })
    }
}

impl std::str::FromStr for WithMyths {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "off" => Ok(Self::Off),
            "on" => Ok(Self::On),
            _ => Err("expected on or off".into()),
        }
    }
}

/// Most stories a village holds. The least known gives way to a new one.
pub const MOST_HELD: usize = 8;

/// A telling, by the land that told it first and its number there. Each land gives
/// out its own, so that lands can live through a day side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TaleId {
    pub home: Homeland,
    pub nth: u32,
}

impl std::fmt::Display for TaleId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:t{}", self.home, self.nth)
    }
}

impl std::str::FromStr for TaleId {
    type Err = String;

    /// As `Display` prints it, `woods:t17`.
    fn from_str(s: &str) -> Result<Self, String> {
        let expected = || "expected land:t<number>".to_string();
        let (home, nth) = s.split_once(":t").ok_or_else(expected)?;
        Ok(Self {
            home: home.parse()?,
            nth: nth.parse().map_err(|_| expected())?,
        })
    }
}

/// What can change in a story.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Slot {
    Doer,
    Hero,
    Number,
    When,
    Place,
    Lesson,
}

impl Slot {
    pub const ALL: [Self; 6] = [
        Self::Doer,
        Self::Hero,
        Self::Number,
        Self::When,
        Self::Place,
        Self::Lesson,
    ];

    /// One word, as the command line takes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Doer => "doer",
            Self::Hero => "hero",
            Self::Number => "number",
            Self::When => "when",
            Self::Place => "place",
            Self::Lesson => "lesson",
        }
    }
}

impl std::str::FromStr for Slot {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let slot = Self::ALL.into_iter().find(|slot| slot.name() == s);
        slot.ok_or("expected doer, hero, number, when, place or lesson".into())
    }
}

/// Somebody of whom it is told, by their number in the register of one land.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Hero {
    pub land: Homeland,
    pub who: Named,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Named {
    Person(PersonId),
    House(HouseholdId),
}

/// Who or what a story says was behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Doer {
    God(God),
    /// A house at feud with another, or somebody great who is dead.
    Somebody(Hero),
    Luck,
    /// Those it happened to, by what they did or left undone.
    Ourselves,
}

/// How many it happened to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Crowd {
    One,
    Few,
    Many,
    Most,
    All,
}

impl Crowd {
    pub fn of(heads: usize, village: usize) -> Self {
        match heads * 100 / village.max(1) {
            _ if heads <= 1 => Self::One,
            ..=14 => Self::Few,
            15..=49 => Self::Many,
            50..=94 => Self::Most,
            _ => Self::All,
        }
    }

    /// The next smaller one.
    pub fn fewer(self) -> Option<Self> {
        match self {
            Self::One => None,
            Self::Few => Some(Self::One),
            Self::Many => Some(Self::Few),
            Self::Most => Some(Self::Many),
            Self::All => Some(Self::Most),
        }
    }

    /// The next larger one.
    pub fn more(self) -> Option<Self> {
        match self {
            Self::One => Some(Self::Few),
            Self::Few => Some(Self::Many),
            Self::Many => Some(Self::Most),
            Self::Most => Some(Self::All),
            Self::All => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum When {
    Year(i32),
    /// Since nobody is left who was born before it.
    Grandparents,
    LongAgo,
}

/// Where it happened: a spot such as many villages have, and whose it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Scene {
    pub land: Homeland,
    pub spot: Spot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Spot {
    Village,
    Houses,
    Store,
    Fields,
    River,
    Work(WorkKind),
    Ruin(WorkKind),
    Shrine,
}

/// What a story says one should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Moral {
    Nothing,
    Keep(Form),
    /// Not to build one.
    Shun(WorkKind),
}

/// A story as it is told: six slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Telling {
    /// Who is said to be behind it, or nobody.
    pub doer: Option<Doer>,
    pub hero: Option<Hero>,
    pub number: Crowd,
    pub when: When,
    pub place: Scene,
    pub lesson: Moral,
}

impl Telling {
    /// The god who is said to be behind it, if it was one.
    pub fn god(&self) -> Option<God> {
        match self.doer {
            Some(Doer::God(god)) => Some(god),
            _ => None,
        }
    }

    /// Everybody who has a name in it.
    pub fn names(&self) -> impl Iterator<Item = Hero> {
        let blamed = match self.doer {
            Some(Doer::Somebody(who)) => Some(who),
            _ => None,
        };
        [self.hero, blamed].into_iter().flatten()
    }

    /// This one with one slot as `other` has it.
    pub fn with(self, slot: Slot, other: &Self) -> Self {
        let mut new = self;
        match slot {
            Slot::Doer => new.doer = other.doer,
            Slot::Hero => new.hero = other.hero,
            Slot::Number => new.number = other.number,
            Slot::When => new.when = other.when,
            Slot::Place => new.place = other.place,
            Slot::Lesson => new.lesson = other.lesson,
        }
        new
    }

    /// Both as one story, told as this one is, for more people knew it: with whoever
    /// is named, blamed and learnt from in the other where this one has nobody and
    /// nothing, the larger number and the longer ago.
    pub fn merged(&self, other: &Self) -> Self {
        Self {
            doer: self.doer.or(other.doer),
            hero: self.hero.or(other.hero),
            number: self.number.max(other.number),
            when: match (self.when, other.when) {
                (When::Year(a), When::Year(b)) => When::Year(a.min(b)),
                (a, b) => a.max(b),
            },
            place: self.place,
            lesson: match self.lesson {
                Moral::Nothing => other.lesson,
                lesson => lesson,
            },
        }
    }

    /// The slots in which the two are not the same.
    pub fn differs(&self, other: &Self) -> impl Iterator<Item = Slot> {
        let (this, other) = (*self, *other);
        Slot::ALL
            .into_iter()
            .filter(move |s| this.with(*s, &other) != this)
    }
}

/// What a story is about. This never changes, or it would be another story.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum About {
    Founding,
    Hunger,
    Fever,
    Fire,
    /// Help that no neighbour gave: grain, silver, an open store.
    Gift,
    Newcomers,
    Leaving,
    /// The first day of a work, and its last.
    Raised(WorkKind),
    Lost(WorkKind),
    /// The first day of a shrine, and its last.
    ShrineRaised(God),
    ShrineLost(God),
    /// How people came to do as they do, when it was somebody's doing more than that
    /// of the times.
    Way(Form),
}

/// What kind of thing a story goes back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Root {
    /// An event that people of a village lived through.
    Lived,
    /// A ruin whose end is in the log.
    Found,
    /// Nothing. It was made up to explain what `Facts::at` names.
    MadeUp,
}

/// Where a story comes from, for telling it apart from what it became.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    pub root: Root,
    pub about: About,
    /// The event it goes back to, or what it was made up to explain.
    pub at: Far,
    pub tick: Tick,
    /// The god who truly had a hand in it, by the log. No person knows this.
    pub truly: Option<God>,
    /// As it was first told, by what people saw.
    pub first: Telling,
}

/// One telling of a story.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tale {
    /// The event that made it.
    pub event: EventId,
    /// The tellings before it: none for the first, two where two ran together, of
    /// which the first was the better known.
    pub from: [Option<TaleId>; 2],
    /// The first telling of this story, which has the [`Facts`].
    pub first: TaleId,
    pub telling: Telling,
}

/// A story a village tells today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    /// Its place in [`Tales::made`].
    pub tale: u32,
    /// Its bit in [`Tales::known`].
    pub seat: u8,
    /// When it last changed here, or was first told here.
    pub changed: Tick,
    /// When it was first told here, or the like of it last happened.
    pub fresh: Tick,
    /// The `TaleTaught`, `TeachingSplit` or `TeachingRenewed` that keeps it a
    /// teaching.
    pub taught: Option<EventId>,
    /// How many the like of it befell when it last happened here, and that event.
    pub like: Option<(Crowd, EventId)>,
}

/// What each person knows, a bit for each seat, from the first who knows anything to
/// the last. Everybody is asked every year, so this is one row of bytes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Known {
    from: u32,
    row: Vec<u8>,
}

impl Known {
    pub fn of(&self, person: PersonId) -> u8 {
        let at = person.index().checked_sub(self.from as usize);
        at.and_then(|at| self.row.get(at)).copied().unwrap_or(0)
    }

    pub(crate) fn set(&mut self, person: PersonId, known: u8) {
        if self.row.is_empty() {
            self.from = person.0;
        }
        if person.0 < self.from {
            let more = (self.from - person.0) as usize;
            self.row.splice(0..0, std::iter::repeat_n(0, more));
            self.from = person.0;
        }
        let at = (person.0 - self.from) as usize;
        if at >= self.row.len() {
            self.row.resize(at + 1, 0);
        }
        self.row[at] = known;
    }

    pub(crate) fn learn(&mut self, person: PersonId, seat: u8) {
        self.set(person, self.of(person) | 1 << seat);
    }

    fn clear(&mut self, seat: u8) {
        self.row.iter_mut().for_each(|k| *k &= !(1 << seat));
    }

    fn join(&mut self, one: u8, other: u8) {
        self.row
            .iter_mut()
            .for_each(|k| *k |= (*k >> one & 1) << other);
    }

    /// Leave out those before the first and after the last who know anything.
    pub(crate) fn trim(&mut self) {
        let first = self.row.iter().position(|k| *k != 0);
        let last = self.row.iter().rposition(|k| *k != 0);
        let (Some(first), Some(last)) = (first, last) else {
            *self = Self::default();
            return;
        };
        self.row.truncate(last + 1);
        self.row.drain(..first);
        self.from += first as u32;
    }

    fn is_within(&self, people: usize) -> bool {
        self.row.len() <= people && self.from as usize <= people - self.row.len()
    }

    pub fn people(&self) -> impl Iterator<Item = (PersonId, u8)> {
        let known = self.row.iter().zip(self.from..);
        known
            .filter(|(k, _)| **k != 0)
            .map(|(k, p)| (PersonId(p), *k))
    }

    /// Counted in bytes, so many people at once. A byte holds 255.
    fn with(&self, seat: u8) -> usize {
        let some = |row: &[u8]| {
            let count = row.iter().fold(0_u8, |n, k| n.wrapping_add(k >> seat & 1));
            usize::from(count)
        };
        self.row.chunks(255).map(some).sum()
    }
}

/// The stories of one village. Written by the tales system.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tales {
    /// Every telling there ever was here, in the order they were made.
    pub made: Vec<Tale>,
    /// What is told today, at most [`MOST_HELD`], in the order they were first told.
    pub held: Vec<Held>,
    /// By first telling, of every story told here, from elsewhere too.
    pub facts: BTreeMap<TaleId, Facts>,
    /// What people from other lands are called of whom stories are told here.
    pub names: BTreeMap<Hero, String>,
    /// Which of the stories held each resident knows. Whoever has died or left since
    /// the last year end is still in it.
    pub known: Known,
    /// The same of those who left lately and may tell them elsewhere.
    pub(crate) away: BTreeMap<PersonId, u8>,
    /// Events of the log already looked at.
    pub(crate) heard: usize,
}

impl Tales {
    pub fn get(&self, nth: u32) -> Option<&Tale> {
        self.made.get(nth as usize)
    }

    /// The facts a telling made here goes back to.
    pub fn facts(&self, tale: &Tale) -> Option<&Facts> {
        self.facts.get(&tale.first)
    }

    /// How many knew the story in this seat when the year's stories were told. Who left
    /// since is still among them; [`Tales::known_to`] has those who are here.
    pub(crate) fn knowing(&self, seat: u8) -> usize {
        self.known.with(seat)
    }

    /// How many of those who live here today know it, at any time of the year.
    pub fn known_to(&self, world: &World, seat: u8) -> usize {
        let here = world.residents.iter();
        here.filter(|p| self.knows(**p, seat)).count()
    }

    /// Whether they know it, or did when they left.
    pub(crate) fn knew(&self, person: PersonId, seat: u8) -> bool {
        let away = self.away.get(&person).copied().unwrap_or(0);
        (self.known.of(person) | away) >> seat & 1 != 0
    }

    /// Nobody knows what was in this seat any more.
    pub(crate) fn clear(&mut self, seat: u8) {
        self.known.clear(seat);
        self.away.values_mut().for_each(|k| *k &= !(1 << seat));
    }

    /// Whoever knows one story knows the other too.
    pub(crate) fn join(&mut self, one: u8, other: u8) {
        self.known.join(one, other);
        let away = self.away.values_mut();
        away.for_each(|k| *k |= (*k >> one & 1) << other);
    }

    pub fn knows(&self, person: PersonId, seat: u8) -> bool {
        self.known.of(person) >> seat & 1 != 0
    }

    /// For loading: whether all that is told here can be looked up. What lies in other
    /// lands is up to [`crate::Realm`].
    pub(crate) fn is_possible(&self, world: &World) -> bool {
        let here = world.homeland;
        let event = |e: EventId| e.index() < world.events.len();
        let person = |p: PersonId| p.index() < world.people.len();
        let named = |t: &Telling| {
            t.names().all(|h| match h.who {
                _ if h.land != here => self.names.contains_key(&h),
                Named::Person(p) => person(p),
                Named::House(h) => h.index() < world.households.len(),
            })
        };
        let made = self.made.iter().enumerate().all(|(nth, tale)| {
            let id = TaleId {
                home: here,
                nth: nth as u32,
            };
            let earlier = |t: &TaleId| t.home != here || *t < id;
            world
                .events
                .get(tale.event)
                .is_some_and(|e| tells(&e.kind) == Some(id.nth))
                && tale.from.iter().flatten().all(earlier)
                && (tale.first == id || earlier(&tale.first))
                && self.facts.contains_key(&tale.first)
                && named(&tale.telling)
        });
        let mut seats = 0_u8;
        let held = self.held.iter().all(|h| {
            let bit = 1_u8.checked_shl(u32::from(h.seat)).unwrap_or(0);
            let free = bit != 0 && seats & bit == 0;
            seats |= bit;
            free && self.get(h.tale).is_some()
                && [h.changed, h.fresh]
                    .iter()
                    .all(|t| (0..=world.tick).contains(t))
                && h.taught.is_none_or(event)
                && h.like.is_none_or(|l| event(l.1))
        });
        let facts = self.facts.values();
        made && held
            && facts.into_iter().all(|f| {
                named(&f.first) && f.tick <= world.tick && (f.at.land != here || event(f.at.event))
            })
            && self.known.is_within(world.people.len())
            && self
                .known
                .people()
                .chain(self.away.iter().map(|(p, k)| (*p, *k)))
                .all(|(p, k)| person(p) && k & !seats == 0)
            && self.heard <= world.events.len()
    }
}

/// A telling and those before it, the latest first, each by the better known of the
/// two where two ran together. It ends early if a land it came through is not among
/// `lands`.
pub fn descent(lands: &[World], id: TaleId) -> Vec<(TaleId, &Tale)> {
    let look_up = |id: TaleId| {
        let land = lands.iter().find(|w| w.homeland == id.home)?;
        land.tales.as_ref()?.get(id.nth)
    };
    let mut line = Vec::new();
    let mut next = Some(id);
    while let Some((id, tale)) = next.and_then(|id| Some((id, look_up(id)?))) {
        line.push((id, tale));
        next = tale.from[0];
    }
    line
}

/// The telling that this event made.
fn tells(kind: &EventKind) -> Option<u32> {
    match kind {
        EventKind::TaleBorn { tale }
        | EventKind::TaleMadeUp { tale }
        | EventKind::TaleHeard { tale, .. }
        | EventKind::TaleChanged { tale, .. }
        | EventKind::TalesMerged { tale } => Some(tale.nth),
        _ => None,
    }
}

impl World {
    /// Whether stories are told here. Only for a world in which no time has passed.
    pub(crate) fn tell(&mut self, myths: WithMyths) {
        let on = myths == WithMyths::On;
        self.tales = on.then(Tales::default);
        self.lives = on.then(Default::default);
    }

    pub(crate) fn myths(&self) -> WithMyths {
        match self.tales {
            None => WithMyths::Off,
            Some(_) => WithMyths::On,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_story_differs_only_where_it_was_changed() {
        let land = Homeland::Woods;
        let told = Telling {
            doer: None,
            hero: None,
            number: Crowd::Few,
            when: When::Year(12),
            place: Scene {
                land,
                spot: Spot::River,
            },
            lesson: Moral::Nothing,
        };
        let mut other = told;
        assert_eq!(told.differs(&other).count(), 0);
        other.doer = Some(Doer::God(God::Rival));
        other.when = When::LongAgo;
        assert!(told.differs(&other).eq([Slot::Doer, Slot::When]));
        let halfway = told.with(Slot::Doer, &other);
        assert!(halfway.differs(&other).eq([Slot::When]));
        assert_eq!(halfway.with(Slot::When, &other), other);
    }

    #[test]
    fn who_knows_what_is_kept_whatever_the_order() {
        let mut known = Known::default();
        for p in [40, 12, 90] {
            known.learn(PersonId(p), 3);
        }
        known.learn(PersonId(12), 0);
        known.set(PersonId(90), 0);
        known.trim();
        let people: Vec<_> = known.people().collect();
        assert_eq!(people, [(PersonId(12), 0b1001), (PersonId(40), 0b1000)]);
        assert_eq!((known.from, known.row.len()), (12, 29));
        assert_eq!((known.with(3), known.with(0)), (2, 1));
        known.join(0, 5);
        assert_eq!(known.of(PersonId(12)), 0b10_1001);
        known.clear(3);
        known.clear(0);
        known.clear(5);
        known.trim();
        assert_eq!(known, Known::default());
        assert_eq!(known.of(PersonId(7)), 0);
    }

    #[test]
    fn numbers_go_up_and_down_a_step_at_a_time() {
        assert_eq!(Crowd::of(1, 200), Crowd::One);
        assert_eq!(Crowd::of(20, 200), Crowd::Few);
        assert_eq!(Crowd::of(200, 200), Crowd::All);
        let mut number = Crowd::One;
        while let Some(more) = number.more() {
            assert!(more > number && more.fewer() == Some(number));
            number = more;
        }
        assert_eq!(number, Crowd::All);
    }

    #[test]
    fn ids_and_slots_read_back() {
        let id = TaleId {
            home: Homeland::Woods,
            nth: 17,
        };
        assert_eq!(id.to_string().parse(), Ok(id));
        assert!("woods:17".parse::<TaleId>().is_err());
        for slot in Slot::ALL {
            assert_eq!(slot.name().parse(), Ok(slot));
        }
    }
}
