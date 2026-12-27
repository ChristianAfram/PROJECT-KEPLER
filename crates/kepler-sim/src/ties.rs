//! What people mean to each other, as data: ties, temperaments and feuds.
//!
//! A [`Tie`] goes one way: what somebody feels for somebody else, and the event
//! they lived through that made it so. How ties come about, fade and what follows
//! from them is up to `systems::ties`; what somebody decides because of them is
//! asked for by the systems that own the decision, with the questions at the end of
//! this file. In a world founded without ties every one of these answers what the
//! system would have done by itself.

use serde::{Deserialize, Serialize};

use crate::clock::Tick;
use crate::dice::Dice;
use crate::events::EventKind;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::life;
use crate::people::{Household, MAX, Occupation};
use crate::systems::demography;
use crate::valley::Valley;
use crate::world::World;

/// Whether people have ties to each other. Chosen at the founding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bonds {
    #[default]
    Off,
    On,
}

impl std::fmt::Display for Bonds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Off => "off",
            Self::On => "on",
        })
    }
}

impl std::str::FromStr for Bonds {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "off" => Ok(Self::Off),
            "on" => Ok(Self::On),
            _ => Err("expected on or off".into()),
        }
    }
}

/// Most people somebody has ties to besides kin. The weakest gives way to a new one;
/// kin are kin, however many others there are.
pub const MOST_TIES: usize = 12;

/// Warmth, both ways, that makes friends of two people.
pub(crate) const FRIENDS_AT: i32 = 500;
/// Warmth that courting alone has to gather to make lovers of two.
pub(crate) const LOVE_AT: i32 = 220;
/// Warmth from which somebody bears a grudge, and at which they are ready to
/// declare a feud: the proud sooner.
pub(crate) const GRUDGE_AT: i32 = -400;
pub(crate) const FEUD_AT: i32 = -650;
pub(crate) const PROUD_FEUD_AT: i32 = -500;
/// Friends drift apart, and a grudge is forgotten, below half of what it took.
const HELD_AT: i32 = 200;
/// Kin never mean less to each other by time alone.
const KIN_LEAST: i32 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TieKind {
    /// Parents, children, brothers and sisters, husband and wife.
    Kin,
    /// They know each other, and nothing more has come of it.
    Known,
    /// The one they call a friend, of all they are close to.
    Friend,
    Love,
    Grudge,
}

/// What `from` feels for `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tie {
    pub from: PersonId,
    pub to: PersonId,
    /// -1000 is hatred, 1000 devotion.
    pub warmth: i32,
    pub kind: TieKind,
    /// What made it what it is, and when: the event that names a friendship, love
    /// or grudge, else the latest that both lived through.
    pub why: EventId,
    pub since: Tick,
    /// How they first came to know each other.
    pub met: EventId,
}

/// What two people have gathered by courting, apart from all else they are to each
/// other. Only two grown people who are free and no close kin court, so what they
/// lived through before both were grown is never part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Courtship {
    /// The lower number first.
    pub pair: [PersonId; 2],
    pub warmth: i32,
    pub since: Tick,
    /// What first brought them together so, and what did last.
    pub began: EventId,
    pub latest: EventId,
}

/// Up to four traits that somebody is born with and passes on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nature(u8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trait {
    /// Gives to people who mean nothing to them.
    Generous,
    /// Forgets no wrong and makes no peace.
    Stubborn,
    /// The first to leave.
    Restless,
    /// Takes every slight half as hard again, and asks nobody for food who is not
    /// close.
    Proud,
}

impl Trait {
    pub const ALL: [Self; 4] = [Self::Generous, Self::Stubborn, Self::Restless, Self::Proud];

    pub fn name(self) -> &'static str {
        match self {
            Self::Generous => "generous",
            Self::Stubborn => "stubborn",
            Self::Restless => "restless",
            Self::Proud => "proud",
        }
    }
}

/// Chance of a trait that neither, one or both parents have.
const TRAIT_CHANCE: [f64; 3] = [0.22, 0.42, 0.62];

impl Nature {
    pub fn of(traits: &[Trait]) -> Self {
        Self(traits.iter().fold(0, |sum, t| sum | 1 << *t as u8))
    }

    pub fn is(self, wanted: Trait) -> bool {
        self.0 & 1 << wanted as u8 != 0
    }

    pub fn traits(self) -> impl Iterator<Item = Trait> {
        Trait::ALL.into_iter().filter(move |t| self.is(*t))
    }

    fn born(parents: &[Self], dice: &mut Dice) -> Self {
        let mut traits = Vec::new();
        for of in Trait::ALL {
            let from = parents.iter().filter(|p| p.is(of)).count();
            if dice.chance(TRAIT_CHANCE[from.min(2)]) {
                traits.push(of);
            }
        }
        Self::of(&traits)
    }
}

/// Two houses that will have nothing to do with each other. A house is that of
/// the person who carries the feud, wherever they live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feud {
    /// Who carries it now. The first is of the side that declared it.
    pub heads: [PersonId; 2],
    /// Who began it.
    pub first: [PersonId; 2],
    pub since: Tick,
    /// The `FeudBegan`.
    pub began: EventId,
    /// The latest `FeudBegan` or `FeudTakenUp`.
    pub latest: EventId,
    /// The `FeudEnded`, once it is over.
    pub ended: Option<EventId>,
}

impl Feud {
    pub fn is_open(&self) -> bool {
        self.ended.is_none()
    }
}

/// Written by the ties system.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ties {
    /// By `from`, then `to`. No pair twice.
    list: Vec<Tie>,
    /// By pair. No pair twice.
    courting: Vec<Courtship>,
    /// In the order in which they were declared. None leaves the list.
    pub feuds: Vec<Feud>,
    /// By `PersonId`.
    pub(crate) natures: Vec<Nature>,
    /// How many people, and how many events, the system has taken in.
    pub(crate) greeted: usize,
    pub(crate) heard: usize,
    /// By home plot: the two nearest others.
    pub(crate) next_door: Vec<[u32; 2]>,
}

impl Ties {
    pub(crate) fn founded(valley: &Valley) -> Self {
        let homes = &valley.homes;
        let nearest = |from: usize| {
            let apart = |to: usize| {
                let [x, y] = homes[from];
                (homes[to][0] - x).hypot(homes[to][1] - y)
            };
            let mut others: Vec<usize> = (0..homes.len()).filter(|h| *h != from).collect();
            others.sort_by(|a, b| apart(*a).total_cmp(&apart(*b)).then(a.cmp(b)));
            let at = |n: usize| others.get(n).map_or(from, |h| *h) as u32;
            [at(0), at(1)]
        };
        Self {
            next_door: (0..homes.len()).map(nearest).collect(),
            ..Self::default()
        }
    }

    /// The same village, had everybody just met. They keep the temper they were born
    /// with, which is theirs whoever they know.
    pub(crate) fn of_strangers(&self) -> Self {
        Self {
            list: Vec::new(),
            courting: Vec::new(),
            feuds: Vec::new(),
            natures: self.natures.clone(),
            greeted: self.greeted,
            heard: self.heard,
            next_door: self.next_door.clone(),
        }
    }

    // ---- reading -----------------------------------------------------------

    pub fn all(&self) -> &[Tie] {
        &self.list
    }

    /// What this person feels for others, in the order of their numbers.
    pub fn of(&self, person: PersonId) -> &[Tie] {
        let from = self.list.partition_point(|t| t.from < person);
        let len = self.list[from..].partition_point(|t| t.from == person);
        &self.list[from..from + len]
    }

    pub fn get(&self, from: PersonId, to: PersonId) -> Option<&Tie> {
        self.place(from, to).ok().map(|at| &self.list[at])
    }

    pub fn warmth(&self, from: PersonId, to: PersonId) -> i32 {
        self.get(from, to).map_or(0, |t| t.warmth)
    }

    /// All who court, by pair.
    pub fn courting(&self) -> &[Courtship] {
        &self.courting
    }

    pub fn courtship(&self, a: PersonId, b: PersonId) -> Option<&Courtship> {
        let at = self.courts(a, b).ok()?;
        self.courting.get(at)
    }

    pub fn nature(&self, person: PersonId) -> Nature {
        self.natures
            .get(person.index())
            .copied()
            .unwrap_or_default()
    }

    /// The open feud between the houses of these two, by its place in `feuds`.
    pub fn feud_between(&self, world: &World, a: HouseholdId, b: HouseholdId) -> Option<usize> {
        let house = |p: PersonId| world.person(p).household;
        let between = |f: &Feud| {
            let sides = f.heads.map(house);
            f.is_open() && (sides == [a, b] || sides == [b, a])
        };
        self.feuds.iter().position(between)
    }

    /// The open feud that this house is in, by its place in `feuds`.
    pub fn feud_of(&self, world: &World, home: HouseholdId) -> Option<usize> {
        let of = |f: &Feud| f.heads.iter().any(|h| world.person(*h).household == home);
        self.feuds.iter().position(|f| f.is_open() && of(f))
    }

    /// What one house feels for another: its warmest and its coldest tie taken
    /// together, and the stronger of the two.
    pub(crate) fn feeling(
        &self,
        world: &World,
        from: HouseholdId,
        to: HouseholdId,
    ) -> (i32, Option<Tie>) {
        let ties = || {
            let members = world.household(from).members.iter();
            let ties = members.flat_map(|p| self.of(*p));
            ties.filter(|t| world.person(t.to).household == to)
        };
        let warmest = ties().max_by_key(|t| t.warmth).filter(|t| t.warmth > 0);
        let coldest = ties().min_by_key(|t| t.warmth).filter(|t| t.warmth < 0);
        let of = |t: Option<&Tie>| t.map_or(0, |t| t.warmth);
        let sum = of(warmest) + of(coldest);
        let stronger = if of(warmest) + of(coldest) >= 0 {
            warmest
        } else {
            coldest
        };
        (sum, stronger.copied())
    }

    // ---- writing -----------------------------------------------------------

    fn courts(&self, a: PersonId, b: PersonId) -> Result<usize, usize> {
        let pair = [a.min(b), a.max(b)];
        self.courting.binary_search_by_key(&pair, |c| c.pair)
    }

    /// Two who may court have come closer by it.
    pub(crate) fn court(&mut self, a: PersonId, b: PersonId, by: i32, why: EventId, now: Tick) {
        match self.courts(a, b) {
            Ok(at) => {
                let known = &mut self.courting[at];
                known.warmth = (known.warmth + by).min(MAX);
                known.latest = why;
            }
            Err(at) => self.courting.insert(
                at,
                Courtship {
                    pair: [a.min(b), a.max(b)],
                    warmth: by,
                    since: now,
                    began: why,
                    latest: why,
                },
            ),
        }
    }

    /// Nobody courts any more who may not, nor loves whom they are not married to.
    pub(crate) fn part(&mut self, now: Tick, may: impl Fn(PersonId, PersonId) -> bool) {
        self.courting.retain(|c| may(c.pair[0], c.pair[1]));
        let loves = self.list.iter_mut().filter(|t| t.kind == TieKind::Love);
        for tie in loves.filter(|t| !may(t.from, t.to)) {
            (tie.kind, tie.why, tie.since) = (TieKind::Known, tie.met, now);
        }
    }

    pub(crate) fn stop_courting(&mut self, person: PersonId) {
        self.courting.retain(|c| !c.pair.contains(&person));
    }

    fn place(&self, from: PersonId, to: PersonId) -> Result<usize, usize> {
        self.list
            .binary_search_by_key(&(from, to), |t| (t.from, t.to))
    }

    pub(crate) fn get_mut(&mut self, from: PersonId, to: PersonId) -> Option<&mut Tie> {
        let at = self.place(from, to).ok()?;
        self.list.get_mut(at)
    }

    /// Add to what `from` feels for `to`, because of something both lived through.
    pub(crate) fn add(&mut self, from: PersonId, to: PersonId, by: i32, why: EventId, now: Tick) {
        match self.place(from, to) {
            Ok(at) => {
                let tie = &mut self.list[at];
                tie.warmth = (tie.warmth + by).clamp(-MAX, MAX);
                if tie.kind == TieKind::Known {
                    tie.why = why;
                    tie.since = now;
                }
                tie.settle(why, now);
            }
            Err(at) => {
                let tie = Tie {
                    from,
                    to,
                    warmth: by.clamp(-MAX, MAX),
                    kind: TieKind::Known,
                    why,
                    since: now,
                    met: why,
                };
                self.list.insert(at, tie);
                self.keep_most(from);
            }
        }
    }

    fn keep_most(&mut self, from: PersonId) {
        let others = || self.of(from).iter().filter(|t| t.kind != TieKind::Kin);
        if others().count() > MOST_TIES
            && let Some(weakest) = others().min_by_key(|t| (t.warmth.abs(), t.to))
            && let Ok(at) = self.place(from, weakest.to)
        {
            self.list.remove(at);
        }
    }

    /// `from` finds kin in `to`, unless there is a tie already.
    pub(crate) fn add_kin(
        &mut self,
        from: PersonId,
        to: PersonId,
        warmth: i32,
        why: EventId,
        now: Tick,
    ) {
        if let Err(at) = self.place(from, to) {
            let tie = Tie {
                from,
                to,
                warmth,
                kind: TieKind::Kin,
                why,
                since: now,
                met: why,
            };
            self.list.insert(at, tie);
        }
    }

    /// Give a tie its name, and the event that did.
    pub(crate) fn name(
        &mut self,
        from: PersonId,
        to: PersonId,
        kind: TieKind,
        why: EventId,
        now: Tick,
    ) {
        if let Some(tie) = self.get_mut(from, to) {
            (tie.kind, tie.why, tie.since) = (kind, why, now);
        }
    }

    /// Nobody feels anything for the dead any more, nor they for anybody.
    pub(crate) fn drop_all_of(&mut self, person: PersonId) {
        self.list.retain(|t| t.from != person && t.to != person);
        self.stop_courting(person);
    }

    /// A month goes by in which nothing renews what people feel. `at_home` says
    /// whether two people live together, which keeps kin close.
    pub(crate) fn fade(&mut self, now: Tick, at_home: impl Fn(PersonId, PersonId) -> bool) {
        const A_MONTH: i32 = 2;
        let natures = std::mem::take(&mut self.natures);
        let stubborn = |p: PersonId| {
            let nature = natures.get(p.index()).copied().unwrap_or_default();
            nature.is(Trait::Stubborn)
        };
        for tie in &mut self.list {
            if tie.warmth > 0 {
                let least = if tie.kind == TieKind::Kin {
                    KIN_LEAST
                } else {
                    0
                };
                let close = matches!(tie.kind, TieKind::Kin | TieKind::Love);
                let kept = close && at_home(tie.from, tie.to);
                if !kept && tie.warmth > least {
                    tie.warmth = (tie.warmth - A_MONTH).max(least);
                }
            } else if tie.kind != TieKind::Grudge || !stubborn(tie.from) {
                tie.warmth = (tie.warmth + A_MONTH).min(0);
            }
            tie.settle(tie.met, now);
        }
        self.list
            .retain(|t| t.warmth != 0 || t.kind == TieKind::Kin);
        self.courting.retain_mut(|c| {
            c.warmth -= A_MONTH;
            c.warmth > 0
        });
        self.natures = natures;
    }

    /// For loading: whether these ties can have come about in this world.
    pub(crate) fn is_possible(&self, world: &World) -> bool {
        let person = |p: PersonId| p.index() < world.people.len();
        let past = |t: Tick| (0..=world.tick).contains(&t);
        let pairs = || self.list.iter().map(|t| (t.from, t.to));
        let mut of_one = self.list.chunk_by(|a, b| a.from == b.from);
        self.greeted <= world.people.len()
            && self.natures.len() <= world.people.len()
            && self.heard <= world.events.len()
            && self.next_door.len() == world.land.home_plots as usize
            && self
                .next_door
                .iter()
                .flatten()
                .all(|p| *p < world.land.home_plots)
            && pairs().zip(pairs().skip(1)).all(|(a, b)| a < b)
            && of_one.all(|ties| {
                let others = ties.iter().filter(|t| t.kind != TieKind::Kin);
                others.count() <= MOST_TIES
            })
            && self.list.iter().all(|t| {
                t.from != t.to
                    && [t.from, t.to].into_iter().all(person)
                    && ![t.from, t.to]
                        .iter()
                        .any(|p| self.heard_of_death(world, *p))
                    && world.events.get(t.met).is_some()
                    && self.names(world, t)
                    && past(t.since)
                    && (-MAX..=MAX).contains(&t.warmth)
            })
            && self.feuds.iter().all(|f| self.can_be(world, f))
            && self.courting.windows(2).all(|c| c[0].pair < c[1].pair)
            && self.courting.iter().all(|c| {
                c.pair[0] < c.pair[1]
                    && c.pair.into_iter().all(person)
                    && (1..=MAX).contains(&c.warmth)
                    && past(c.since)
                    && [c.began, c.latest]
                        .iter()
                        .all(|e| world.events.get(*e).is_some())
                    && demography::may_court(world, c.pair, c.since)
            })
    }

    /// Whether what a tie is called has an event that says so of these two.
    fn names(&self, world: &World, tie: &Tie) -> bool {
        let Some(why) = world.events.get(tie.why) else {
            return false;
        };
        let fits = match tie.kind {
            TieKind::Kin | TieKind::Known => return true,
            TieKind::Friend => why.kind == EventKind::Befriended,
            TieKind::Love => matches!(why.kind, EventKind::FellInLove { .. }),
            TieKind::Grudge => {
                matches!(why.kind, EventKind::FellOut | EventKind::FeudTakenUp { .. })
            }
        };
        fits && [tie.from, tie.to].iter().all(|p| why.people.contains(p))
    }

    fn can_be(&self, world: &World, feud: &Feud) -> bool {
        let person = |p: PersonId| p.index() < world.people.len();
        let kind = |e: EventId| world.events.get(e).map(|e| &e.kind);
        let begun = |e| matches!(kind(e), Some(EventKind::FeudBegan { .. }));
        let taken_up = |e| matches!(kind(e), Some(EventKind::FeudTakenUp { .. }));
        let goes = |k: &EventKind| is_death(k) || matches!(k, EventKind::Left { .. });
        // Whoever has left or died is still in it until the ties hear of that.
        let here =
            |p: PersonId| world.person(p).is_resident() || gone_since(world, p, self.heard, goes);
        feud.heads.into_iter().chain(feud.first).all(person)
            && feud.heads[0] != feud.heads[1]
            && feud.first[0] != feud.first[1]
            && (!feud.is_open() || feud.heads.into_iter().all(here))
            && begun(feud.began)
            && (begun(feud.latest) || taken_up(feud.latest))
            && feud
                .ended
                .is_none_or(|e| matches!(kind(e), Some(EventKind::FeudEnded { .. })))
            && (0..=world.tick).contains(&feud.since)
    }

    /// Whether the ties have heard that somebody died here, and so let go of them.
    fn heard_of_death(&self, world: &World, p: PersonId) -> bool {
        let log = world.events.history(p).iter().rev();
        let log = log.filter(|e| e.index() < self.heard);
        let mut log = log.filter_map(|e| world.events.get(*e));
        log.any(|e| is_death(&e.kind))
    }

    /// The temperament of whoever was not known yet, from the seed and the parents.
    pub(crate) fn draw_natures(&mut self, world: &World) {
        for n in self.natures.len()..world.people.len() {
            let id = PersonId(n as u32);
            let person = world.person(id);
            let parents = [person.mother, person.father].into_iter().flatten();
            let parents: Vec<Nature> = parents.map(|p| self.nature(p)).collect();
            let mut dice = Dice::new(world.luck(), &format!("nature {id}"), 0);
            self.natures.push(Nature::born(&parents, &mut dice));
        }
    }

    /// Somebody who came over a road is the same person here.
    pub(crate) fn bring_nature(&mut self, id: PersonId, nature: Nature) {
        if id.index() == self.natures.len() {
            self.natures.push(nature);
        } else if let Some(known) = self.natures.get_mut(id.index()) {
            *known = nature;
        }
    }
}

fn is_death(kind: &EventKind) -> bool {
    matches!(kind, EventKind::Died { .. })
}

/// Whether an event that the ties have not `heard` yet took somebody from the village.
fn gone_since(world: &World, p: PersonId, heard: usize, gone: impl Fn(&EventKind) -> bool) -> bool {
    let log = world.events.history(p).iter().rev();
    let log = log.take_while(|e| e.index() >= heard);
    let mut log = log.filter_map(|e| world.events.get(*e));
    log.any(|e| gone(&e.kind))
}

impl Tie {
    /// Let go of a name that no longer fits.
    fn settle(&mut self, why: EventId, now: Tick) {
        let lost = match self.kind {
            TieKind::Friend | TieKind::Love => self.warmth < HELD_AT,
            TieKind::Grudge => self.warmth > -HELD_AT,
            TieKind::Kin | TieKind::Known => false,
        };
        if lost {
            (self.kind, self.why, self.since) = (TieKind::Known, why, now);
        }
    }
}

// ---- what a tie decides ----------------------------------------------------

/// Warmth of courting from which a bride looks at nobody else.
const COURTED: i32 = 75;
/// What love counts for beyond its warmth.
const FOR_LOVE: i32 = 400;
/// Coldness, both ways together, from which two do not marry.
const REPELLED: i32 = -300;

/// Whom she marries of those who could, and what decided it: what she and he are to
/// each other, or what kept her from `drawn`, whom chance would have given her.
/// `None` if she will have none of them.
pub(crate) fn suitor(
    world: &World,
    bride: PersonId,
    suitors: &[PersonId],
    drawn: PersonId,
) -> Option<(PersonId, Option<EventId>)> {
    if let Some((groom, why)) = life::promised(world, bride)
        && suitors.contains(&groom)
    {
        return Some((groom, Some(why)));
    }
    let Some(ties) = &world.ties else {
        return Some((drawn, None));
    };
    let between = |m: PersonId| {
        [ties.get(bride, m), ties.get(m, bride)]
            .into_iter()
            .flatten()
    };
    let in_love = |m: PersonId| between(m).any(|t| t.kind == TieKind::Love);
    // Friendship, however old, makes nobody a suitor. Only courting does.
    let courted = |m: PersonId| ties.courtship(bride, m).map_or(0, |c| c.warmth);
    let drawn_to = |m: PersonId| {
        let cold: i32 = between(m).map(|t| t.warmth.min(0)).sum();
        cold + 2 * courted(m) + if in_love(m) { FOR_LOVE } else { 0 }
    };
    let home = |p: PersonId| world.person(p).household;
    let barred = |m: PersonId| {
        drawn_to(m) <= REPELLED
            || !in_love(m) && ties.feud_between(world, home(bride), home(m)).is_some()
    };
    let open = || suitors.iter().copied().filter(|m| !barred(*m));
    let dearest = open().max_by_key(|m| (drawn_to(*m), std::cmp::Reverse(*m)))?;
    if drawn_to(dearest) >= 2 * COURTED {
        let love = between(dearest).find(|t| t.kind == TieKind::Love);
        let courtship = ties.courtship(bride, dearest);
        let why = love.map(|t| t.why).or(courtship.map(|c| c.latest));
        return Some((dearest, why));
    }
    if !barred(drawn) {
        return Some((drawn, None));
    }
    let coldest = between(drawn).min_by_key(|t| t.warmth);
    let coldest = coldest.filter(|t| t.warmth < 0).map(|t| t.why);
    let feud = ties.feud_between(world, home(bride), home(drawn));
    let feud = feud.map(|n| ties.feuds[n].latest);
    let kept_apart = if drawn_to(drawn) <= REPELLED {
        coldest
    } else {
        feud
    };
    Some((dearest, kept_apart))
}

/// Whose idea the village follows of those who could speak for it: the one with
/// most people behind them. With it come the ties that decided it: the warmest behind
/// that one, and the coldest against the first if they would have been followed but
/// for those who dislike them. Without ties it is the first, whom it touched most.
pub(crate) fn spokesman(world: &World, could: &[PersonId]) -> Option<(PersonId, Vec<EventId>)> {
    let first = *could.first()?;
    let Some(ties) = &world.ties else {
        return Some((first, Vec::new()));
    };
    let behind = |p: PersonId| {
        let ties = ties.all().iter().filter(move |t| t.to == p);
        ties.filter(|t| {
            let who = world.person(t.from);
            who.is_resident() && who.occupation != Occupation::Child
        })
    };
    let weight = |p: PersonId| behind(p).map(|t| t.warmth).sum::<i32>();
    // Of equals the one it touched most.
    let better = |a: PersonId, b: PersonId| if weight(b) > weight(a) { b } else { a };
    let followed = could.iter().copied().fold(first, better);
    if followed == first {
        return Some((first, Vec::new()));
    }
    let liked: i32 = behind(first).map(|t| t.warmth.max(0)).sum();
    let warmest = behind(followed).filter(|_| weight(followed) > 0);
    let warmest = warmest.max_by_key(|t| (t.warmth, std::cmp::Reverse(t.from)));
    let coldest = behind(first).filter(|_| weight(followed) <= liked);
    let coldest = coldest.min_by_key(|t| (t.warmth, t.from));
    let decided = warmest.into_iter().chain(coldest).map(|t| t.why);
    Some((followed, decided.collect()))
}

/// Who leaves the village alone, of those who could: a restless one if there is
/// one, else whom chance has drawn.
pub(crate) fn goer(world: &World, could: &[PersonId], drawn: PersonId) -> PersonId {
    let Some(ties) = &world.ties else {
        return drawn;
    };
    let restless = |p: &PersonId| ties.nature(*p).is(Trait::Restless);
    if restless(&drawn) {
        return drawn;
    }
    could.iter().copied().find(restless).unwrap_or(drawn)
}

/// Warmth from which somebody goes along with those who leave: friends and lovers,
/// and kin who still are close.
const FOLLOWS: i32 = 450;
/// What it takes a restless one.
const RESTLESS_FOLLOWS: i32 = 250;

/// The tie for which this household would go along with those who have `gone`.
pub(crate) fn follows(world: &World, home: &Household, gone: &[PersonId]) -> Option<Tie> {
    let ties = world.ties.as_ref()?;
    if life::house_stays(world, home.id) {
        return None;
    }
    let grown = |p: &&PersonId| world.person(**p).occupation != Occupation::Child;
    let of = |p: &PersonId| {
        let restless = ties.nature(*p).is(Trait::Restless);
        let least = if restless { RESTLESS_FOLLOWS } else { FOLLOWS };
        let ties = ties.of(*p).iter();
        ties.filter(move |t| t.warmth >= least && gone.contains(&t.to))
    };
    let ties = home.members.iter().filter(grown).flat_map(of);
    ties.max_by_key(|t| (t.warmth, std::cmp::Reverse((t.from, t.to))))
        .copied()
}

/// Warmth from which somebody who went away wants to come home: what kin keep for
/// each other however long they are apart.
const CALLS_HOME: i32 = KIN_LEAST;

/// The tie for which this household, which is away, would come home.
pub(crate) fn calls_home(world: &World, home: &Household) -> Option<Tie> {
    let ties = world.ties.as_ref()?;
    let close = |t: &&Tie| {
        let named = matches!(t.kind, TieKind::Kin | TieKind::Friend | TieKind::Love);
        named && t.warmth >= CALLS_HOME && world.person(t.to).is_resident()
    };
    let ties = home.members.iter().flat_map(|p| ties.of(*p)).filter(close);
    ties.max_by_key(|t| (t.warmth, std::cmp::Reverse((t.from, t.to))))
        .copied()
}

/// Food that others gave this house in the last days, for the economy to name
/// among what ended a shortage.
pub(crate) fn given_lately(world: &World, home: HouseholdId, opened: EventId) -> Vec<EventId> {
    if world.ties.is_none() {
        return Vec::new();
    }
    let members = world.household(home).members.iter();
    let lately = world.tick - 7 * crate::clock::DAY;
    let since = |p: &PersonId| {
        let log = world.events.history(*p).iter().rev();
        let log = log.filter_map(|e| world.events.get(*e));
        log.take_while(move |e| e.id > opened && e.tick > lately)
    };
    let given = members
        .flat_map(since)
        .filter(|e| e.household == Some(home) && matches!(e.kind, EventKind::FoodShared { .. }));
    let mut given: Vec<EventId> = given.map(|e| e.id).collect();
    given.sort_unstable();
    given.dedup();
    given
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Homeland;
    use crate::customs::Tradition;

    /// A village on its first day, in which nobody feels anything yet, and four
    /// events for ties to cite.
    fn village() -> (World, [EventId; 4]) {
        let valley = Valley::generate_in(Homeland::Valley, 1);
        let mut world = World::found(1, &valley, Tradition::Living);
        world.bind(Bonds::On);
        let whys = [0; 4].map(|_| world.emit(EventKind::Befriended, &[EventId(0)]));
        (world, whys)
    }

    fn feel(world: &mut World, from: PersonId, to: PersonId, warmth: i32, why: EventId) {
        let ties = world.ties.as_mut().expect("bound");
        ties.add(from, to, warmth, why, 0);
    }

    /// Grown people of different houses.
    fn four(world: &World) -> [PersonId; 4] {
        let homes: Vec<&Household> = world.resident_households().collect();
        [0, 1, 2, 3].map(|n| homes[n].members[0])
    }

    #[test]
    fn a_bride_names_whom_she_is_close_to_or_what_kept_her_from_another() {
        let (world, [warm, cold, worse, _]) = village();
        let [bride, one, other, _] = four(&world);
        let choose = |world: &World| suitor(world, bride, &[one, other], one);
        assert_eq!(choose(&world), Some((one, None)));

        let mut close = world.clone();
        let ties = close.ties.as_mut().expect("bound");
        ties.court(other, bride, 100, warm, 0);
        feel(&mut close, bride, one, -100, cold);
        assert_eq!(choose(&close), Some((other, Some(warm))));

        // A friend is no suitor.
        let mut friends = world.clone();
        feel(&mut friends, other, bride, 900, warm);
        feel(&mut friends, bride, other, 900, warm);
        assert_eq!(choose(&friends), Some((one, None)));

        let mut wronged = world.clone();
        feel(&mut wronged, bride, one, 50, warm);
        feel(&mut wronged, one, bride, -350, worse);
        assert_eq!(choose(&wronged), Some((other, Some(worse))));

        let mut at_feud = world;
        let feud = Feud {
            heads: [one, bride],
            first: [one, bride],
            since: 0,
            began: cold,
            latest: worse,
            ended: None,
        };
        at_feud.ties.as_mut().expect("bound").feuds.push(feud);
        assert_eq!(choose(&at_feud), Some((other, Some(worse))));
    }

    #[test]
    fn whoever_is_passed_over_out_of_dislike_is_told_so() {
        let (world, [warm, cold, worse, _]) = village();
        let [first, second, a, b] = four(&world);
        let follow = |world: &World| spokesman(world, &[first, second]).expect("two could");
        assert_eq!(follow(&world), (first, vec![]));

        // Nobody has anything against the first.
        let mut liked = world.clone();
        feel(&mut liked, a, second, 300, warm);
        assert_eq!(follow(&liked), (second, vec![warm]));

        // Nobody is behind the second.
        let mut disliked = world.clone();
        feel(&mut disliked, a, first, -200, cold);
        feel(&mut disliked, b, first, -400, worse);
        feel(&mut disliked, a, second, -100, warm);
        assert_eq!(follow(&disliked), (second, vec![worse]));

        // Only together they decide it.
        let mut both = world;
        feel(&mut both, a, second, 300, warm);
        feel(&mut both, a, first, 350, cold);
        feel(&mut both, b, first, -400, worse);
        assert_eq!(follow(&both), (second, vec![warm, worse]));
    }

    #[test]
    fn whoever_knows_many_still_finds_kin() {
        let (mut world, _) = village();
        let [a, b, c, _] = four(&world);
        let mut ties = world.ties.take().expect("bound");
        ties.list.retain(|t| t.from != a);
        for to in (100..).map(PersonId).take(MOST_TIES) {
            ties.add(a, to, 900, EventId(0), 0);
        }
        ties.add_kin(a, b, 200, EventId(0), 0);
        assert_eq!(ties.get(a, b).map(|t| t.kind), Some(TieKind::Kin));
        assert_eq!(ties.of(a).len(), MOST_TIES + 1, "nobody gave way to kin");
        assert!(ties.is_possible(&world));
        ties.add(a, c, 100, EventId(0), 0);
        assert!(
            ties.get(a, c).is_none(),
            "the coldest of the others gives way"
        );
        assert!(ties.get(a, b).is_some());
    }

    /// What is wrong, and how it comes to be so.
    type Change<'a> = (&'a str, &'a dyn Fn(&mut Ties));

    /// What loads has to be able to come about.
    #[test]
    fn impossible_ties_do_not_load() {
        let (mut world, _) = village();
        let [a, b, c, dead] = four(&world);
        let log = |world: &mut World, kind: EventKind, who: &[PersonId]| {
            let home = Some(world.person(who[0]).household);
            world.events.push(0, kind, &[EventId(0)], who, home, false)
        };
        let friends = log(&mut world, EventKind::Befriended, &[a, b]);
        let with = world.person(b).household;
        let began = log(&mut world, EventKind::FeudBegan { with }, &[a, b]);
        let feud = Feud {
            heads: [a, b],
            first: [a, b],
            since: 0,
            began,
            latest: began,
            ended: None,
        };
        feel(&mut world, a, b, 600, friends);
        let died = EventKind::Died {
            reason: crate::events::DeathReason::Misfortune,
            age: 40,
        };
        log(&mut world, died, &[dead]);
        let heard = world.events.len();
        let ties = world.ties.as_mut().expect("bound");
        ties.name(a, b, TieKind::Friend, friends, 0);
        ties.feuds.push(feud);
        ties.heard = heard;

        let possible = |change: &dyn Fn(&mut Ties)| {
            let mut ties = world.ties.clone().expect("bound");
            change(&mut ties);
            ties.is_possible(&world)
        };
        assert!(possible(&|_| ()));
        let changes: [Change; 7] = [
            ("a feud with oneself", &|t| t.feuds[0].heads = [a, a]),
            ("a feud nobody began", &|t| t.feuds[0].began = friends),
            ("an end that was none", &|t| t.feuds[0].ended = Some(began)),
            ("a friendship of others", &|t| {
                t.name(a, b, TieKind::Friend, EventId(0), 0);
            }),
            ("love by another name", &|t| {
                t.name(a, b, TieKind::Love, friends, 0)
            }),
            ("a tie to the dead", &|t| t.add(a, dead, 100, friends, 0)),
            ("more ties than one has", &|t| {
                let others = (0..=MOST_TIES as u32).map(|n| PersonId(100 + n));
                t.list = others
                    .map(|to| Tie {
                        from: c,
                        to,
                        ..t.list[0]
                    })
                    .collect();
                for tie in &mut t.list {
                    tie.kind = TieKind::Known;
                }
            }),
        ];
        for (what, change) in changes {
            assert!(!possible(change), "{what}");
        }
        // Until they hear of a death they may still feel for the dead.
        assert!(possible(&|t| {
            t.heard -= 1;
            t.add(a, dead, 100, friends, 0);
        }));
        let mut left = world.clone();
        left.people[a.index()].status = crate::people::Status::Away { since: 0 };
        let ties = left.ties.clone().expect("bound");
        assert!(!ties.is_possible(&left), "a feud of somebody who has left");
    }
}
