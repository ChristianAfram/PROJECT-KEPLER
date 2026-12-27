//! What a village remembers of itself for good, however long the world runs: its names,
//! how many people it had, the great events, and who left it for where, in sums.
//!
//! It is bounded: a hundred years of counts by the year, before that at most
//! [`LONG_AGO`] numbers which lie ten years apart and later twenty, forty and so on; and
//! at most [`MOST`] events, of which the least weighty are let go, never one of the last
//! [`LATEST`]. Numbers are of the last day of a year.
//!
//! Every entry says where the history of the village tells of it, and from there its
//! causes can be walked. Whoever makes that history shorter one day has to keep what
//! [`Annals::cited`] lists.
//!
//! `approximate`: of years in which nobody looked it knows what the counts know, heads
//! and months.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::clock::{Tick, YEAR};
use crate::coarse::belief::OfGod;
use crate::coarse::found::{Founding, Why};
use crate::coarse::log::Told;
use crate::events::{DeathReason, EventKind, LeaveReason};
use crate::gods::{Feeling, God};
use crate::ids::{EventId, SettlementId};
use crate::settlements::{Life, Place, Settlement};
use crate::works::WorkKind;

/// Years of which every one is there.
pub const YEARS: usize = 100;
/// Numbers from before that.
pub const LONG_AGO: usize = 200;
/// Years between two of them, at first.
const DECADE: usize = 10;
/// Events that are kept.
pub const MOST: usize = 48;
pub const LATEST: usize = 12;
/// Daughters whose sums are kept apart.
const DAUGHTERS: usize = 32;
/// One in so many people who fled within a year is worth telling.
const FEW: u32 = 20;
/// Permille of a village that hold with a god when it is called theirs, by how much
/// more than with the other, and how many must go on doing so.
const HOLD: i32 = 500;
const MORE: i32 = 100;
const HOLD_ON: i32 = 400;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub since: Tick,
    pub name: String,
    /// The founding, or what it was called anew for.
    pub because: Place,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum What {
    /// The first event of all. `why` they had left their village; those of the first
    /// ones came from beyond the land.
    Founded {
        why: Option<Why>,
        heads: u32,
    },
    /// In one year, as in all that follow with a number of heads.
    Hunger {
        dead: u32,
        fled: u32,
    },
    Fever {
        dead: u32,
    },
    Fire {
        houses: u32,
        store_kg: u32,
    },
    /// These went to found another village; after a quarrel it is split.
    Daughter {
        village: SettlementId,
        heads: u32,
        why: Why,
    },
    Finished {
        work: WorkKind,
        nth: u32,
    },
    Lost {
        work: WorkKind,
        nth: u32,
    },
    ShrineFinished {
        god: God,
    },
    ShrineLost {
        god: God,
    },
    /// Most hold with this god now, or with neither any more.
    BeliefTurned {
        to: Option<God>,
    },
    /// Nobody anywhere believes in it any more.
    GodForgotten {
        god: God,
    },
    /// `heads` were left, and gave up.
    Over {
        heads: u32,
    },
    // Whatever is added stands last: files have the number of a kind.
    /// Put itself under another village, and is under it no more.
    Knelt {
        to: SettlementId,
    },
    BrokeAway {
        from: SettlementId,
    },
    /// Of so many villages under this one only those are `left`.
    StateFell {
        had: u32,
        left: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Great {
    pub tick: Tick,
    pub what: What,
    /// Where the history tells of it. Of several in a year, of the first.
    pub place: Place,
    /// How many people there were at the last count before.
    pub of: u32,
}

impl Great {
    /// The least weighty is forgotten first.
    pub fn weight(&self) -> u32 {
        let share = |heads: u32| {
            let of = u64::from(self.of.max(1));
            (u64::from(heads) * 1_000 / of).min(1_000) as u32
        };
        match self.what {
            What::Founded { .. } | What::Over { .. } => u32::MAX,
            What::Hunger { dead, fled } => 12 + share(dead.saturating_add(fled / 4)).min(80),
            What::Fever { dead } => 10 + share(dead).min(80),
            What::Fire { houses, .. } => 10 + share(houses.saturating_mul(5)).min(60),
            What::Finished { .. } => 20,
            What::Lost { .. } => 22,
            What::ShrineFinished { .. } | What::ShrineLost { .. } => 26,
            What::Daughter { why, .. } => match why {
                Why::Quarrel => 45,
                Why::Hunger => 40,
                _ => 30,
            },
            What::BeliefTurned { .. } => 60,
            What::GodForgotten { .. } => 80,
            What::Knelt { .. } | What::BrokeAway { .. } => 35,
            What::StateFell { .. } => 90,
        }
    }

    /// The year it was told in; what is told at the turn of a year is of the old one.
    fn year(&self) -> i64 {
        year_of(self.tick)
    }

    /// Take up another event of the same kind and year.
    fn takes(&mut self, other: &Self) -> bool {
        if self.year() != other.year() {
            return false;
        }
        match (&mut self.what, other.what) {
            (What::Hunger { dead, fled }, What::Hunger { dead: d, fled: f }) => {
                *dead += d;
                *fled += f;
            }
            (What::Fever { dead }, What::Fever { dead: d }) => *dead += d,
            (
                What::Fire { houses, store_kg },
                What::Fire {
                    houses: h,
                    store_kg: s,
                },
            ) => {
                *houses += h;
                *store_kg += s;
            }
            _ => return false,
        }
        true
    }

    /// To follow the name of the village and a colon, or to stand alone. `name`: what
    /// another village is called.
    pub fn sentence(&self, name: impl Fn(SettlementId) -> String) -> String {
        let people = |n: u32| match n {
            1 => "1 person".to_string(),
            n => format!("{n} people"),
        };
        match self.what {
            What::Founded { why: None, heads } => {
                format!("{} from beyond the land settled here", people(heads))
            }
            What::Founded {
                why: Some(why),
                heads,
            } => format!(
                "{} founded the village; they had left {}",
                people(heads),
                why.because()
            ),
            What::Hunger { dead: 0, fled } => format!("{} fled from hunger", people(fled)),
            What::Hunger { dead, fled: 0 } => format!("{} died of hunger", people(dead)),
            What::Hunger { dead, fled } => {
                format!("{} died of hunger and {fled} fled from it", people(dead))
            }
            What::Fever { dead } => format!("{} died of a fever", people(dead)),
            What::Fire { houses: 0, .. } => "part of the common store burned".into(),
            What::Fire { houses: 1, .. } => "a house burned down".into(),
            What::Fire { houses, .. } => format!("{houses} houses burned down"),
            What::Daughter {
                village,
                heads,
                why,
            } => format!(
                "{} left {} and founded {}",
                people(heads),
                why.because(),
                name(village)
            ),
            What::Finished { work, .. } => format!("a {} was finished", work.title()),
            What::Lost { work, .. } => format!("a {} fell to ruin", work.title()),
            What::ShrineFinished { god } => format!("a shrine to {} was finished", god.title()),
            What::ShrineLost { god } => format!("a shrine to {} fell to ruin", god.title()),
            What::BeliefTurned { to: Some(god) } => {
                format!("most people hold with {} now", god.title())
            }
            What::BeliefTurned { to: None } => "most people hold with no god any more".into(),
            What::GodForgotten { god } => format!("nobody believes in {} any more", god.title()),
            What::Over { heads: 0 } => "nobody was left, and the village fell empty".into(),
            What::Over { heads } => {
                format!("the last {} gave up and left it empty", people(heads))
            }
            What::Knelt { to } => format!("the village put itself under {}", name(to)),
            What::BrokeAway { from } => format!("the village broke away from {}", name(from)),
            What::StateFell { had, left } => {
                format!("of {had} villages under it only {left} were left")
            }
        }
    }
}

fn year_of(tick: Tick) -> i64 {
    (tick - 1).max(0) / YEAR
}

/// Where people went who left for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Whither {
    /// Beyond what is simulated, alone or with their household.
    Beyond(LeaveReason),
    /// Into other villages, to marry there.
    Married,
    /// To found this village.
    Founded(SettlementId),
    /// To found others.
    Others,
    /// Of those who went beyond, whoever then found a place in another village.
    Moved,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Annals {
    /// The present one last. None at all where nobody keeps annals: a settlement that
    /// is on no planet.
    names: Vec<Named>,
    /// The year of the first number.
    first: i64,
    /// Every how many years there is one in `long_ago`.
    step: u32,
    long_ago: Vec<u32>,
    /// After those, one for each from the year `since` on.
    since: i64,
    years: Vec<u32>,
    great: Vec<Great>,
    left: BTreeMap<Whither, u32>,
    /// The god that most hold with.
    follows: Option<God>,
    /// How much of the present history has been read.
    read: u32,
}

impl Annals {
    pub(crate) fn begun(
        name: String,
        now: Tick,
        because: Place,
        founding: Option<&Founding>,
        people: u32,
    ) -> Self {
        let tick = founding.map_or(0, |f| f.tick);
        let named = Named {
            since: tick,
            name,
            because,
        };
        let great = Great {
            tick,
            what: What::Founded {
                why: founding.map(|f| f.why),
                heads: founding.map_or(people, |f| f.people().count() as u32),
            },
            place: because,
            of: people,
        };
        Self {
            names: vec![named],
            first: now / YEAR,
            since: now / YEAR,
            step: DECADE as u32,
            years: vec![people],
            great: vec![great],
            ..Self::default()
        }
    }

    /// Empty where nobody keeps annals.
    pub fn name(&self) -> &str {
        self.names.last().map_or("", |n| &n.name)
    }

    /// All it ever had, the present one last.
    pub fn names(&self) -> &[Named] {
        &self.names
    }

    /// What it was called then, or at first if it was not there yet.
    pub fn name_at(&self, tick: Tick) -> &str {
        let then = self.names.iter().rev().find(|n| n.since <= tick);
        then.or(self.names.first()).map_or("", |n| &n.name)
    }

    pub(crate) fn rename(&mut self, name: String, tick: Tick, because: Place) {
        self.names.push(Named {
            since: tick,
            name,
            because,
        });
    }

    /// The great events, oldest first.
    pub fn great(&self) -> &[Great] {
        &self.great
    }

    pub fn left(&self) -> &BTreeMap<Whither, u32> {
        &self.left
    }

    /// The god that most people hold with.
    pub fn follows(&self) -> Option<God> {
        self.follows
    }

    /// How many people there were at the end of which year, oldest first: of each of
    /// the last hundred, and from time to time before.
    pub fn people(&self) -> impl Iterator<Item = (i64, u32)> + '_ {
        let step = i64::from(self.step);
        let long_ago = self.long_ago.iter().zip(0..);
        let long_ago = long_ago.map(move |(n, k)| (self.first + k * step, *n));
        long_ago.chain(self.years.iter().zip(self.since..).map(|(n, y)| (y, *n)))
    }

    /// Where the history tells of what is here. If that is ever made shorter, these
    /// have to stay.
    pub fn cited(&self) -> impl Iterator<Item = Place> + '_ {
        let names = self.names.iter().map(|n| n.because);
        names.chain(self.great.iter().map(|g| g.place))
    }

    // ---- writing them ------------------------------------------------------

    fn add(&mut self, great: Great) {
        let mut same_year = self.great.iter_mut().rev();
        while let Some(last) = same_year.next().filter(|g| g.year() == great.year()) {
            if last.takes(&great) {
                return;
            }
        }
        self.great.push(great);
    }

    fn take_note(&mut self, tick: Tick, place: Place, told: Noted) {
        let of = self.years.last().copied().unwrap_or(0);
        if let Some(what) = told.what {
            self.add(Great {
                tick,
                what,
                place,
                of,
            });
        }
        if let Some((whither, heads)) = told.left.filter(|l| l.1 > 0) {
            *self.left.entry(whither).or_default() += heads;
        }
    }

    /// The history as it is told now, from where it was last read: at the turn of every
    /// year, and before it is told in another way.
    pub(crate) fn read(&mut self, life: &Life) {
        if self.names.is_empty() {
            return;
        }
        let from = self.read as usize;
        let read = match life {
            Life::Coarse(far) => {
                let entries = far.counts.log.entries();
                for (entry, n) in entries.iter().zip(0..).skip(from) {
                    let place = Place::Counts(EventId(n));
                    self.take_note(entry.tick(), place, Noted::of_told(&entry.told));
                }
                entries.len()
            }
            Life::Full(sim) => {
                let events = &sim.world().events;
                for event in events.iter().skip(from) {
                    let noted = Noted::of_event(&event.kind, event.people.len() as u32);
                    self.take_note(event.tick, Place::World(event.id), noted);
                }
                events.len()
            }
        };
        self.read = read as u32;
    }

    /// At the turn of a year.
    fn turn(&mut self, now: Tick, people: u32) {
        let last_year = year_of(now);
        self.great.retain(|g| match g.what {
            What::Hunger { dead: 0, fled } if g.year() == last_year => fled * FEW >= g.of,
            _ => true,
        });
        while self.great.len() > MOST {
            let old = &self.great[..MOST - LATEST];
            let least = old.iter().zip(0..).min_by_key(|(g, n)| (g.weight(), *n));
            let Some((_, n)) = least else { break };
            self.great.remove(n);
        }
        let of = |w: &Whither| matches!(w, Whither::Founded(_));
        while self.left.keys().filter(|w| of(w)).count() > DAUGHTERS {
            let daughters = self.left.iter().filter(|(w, _)| of(w));
            let Some((fewest, heads)) = daughters.min_by_key(|(_, h)| **h) else {
                break;
            };
            let (fewest, heads) = (*fewest, *heads);
            self.left.remove(&fewest);
            *self.left.entry(Whither::Others).or_default() += heads;
        }
        self.years.push(people);
        if self.years.len() == YEARS + DECADE {
            if (self.since - self.first) % i64::from(self.step) == 0 {
                self.long_ago.push(self.years[0]);
            }
            self.years.drain(..DECADE);
            self.since += DECADE as i64;
        }
        if self.long_ago.len() == LONG_AGO {
            let mut nth = 0;
            self.long_ago.retain(|_| {
                nth += 1;
                nth % 2 == 1
            });
            self.step *= 2;
        }
    }
}

/// What an event is to the annals.
#[derive(Default)]
struct Noted {
    what: Option<What>,
    left: Option<(Whither, u32)>,
}

impl Noted {
    /// Every kind is named here: who adds one has to say whether it is to be
    /// remembered, and whether anybody left with it.
    fn of_told(told: &Told) -> Self {
        let what = match *told {
            Told::Starved { heads } => What::Hunger {
                dead: heads.into(),
                fled: 0,
            },
            Told::Left { heads, reason } => {
                return Self::leaving(reason, heads.into());
            }
            Told::Fever { died, .. } if died > 0 => What::Fever { dead: died.into() },
            Told::HouseBurned => What::Fire {
                houses: 1,
                store_kg: 0,
            },
            Told::StoreBurned { kg } => What::Fire {
                houses: 0,
                store_kg: kg,
            },
            Told::Founders {
                village,
                heads,
                why,
            } => {
                let heads = heads.into();
                return Self {
                    what: Some(What::Daughter {
                        village,
                        heads,
                        why,
                    }),
                    left: Some((Whither::Founded(village), heads)),
                };
            }
            Told::WedAway { heads } => {
                return Self {
                    what: None,
                    left: Some((Whither::Married, heads.into())),
                };
            }
            Told::WentTo { heads, .. } => {
                return Self {
                    what: None,
                    left: Some((Whither::Moved, heads)),
                };
            }
            Told::Finished { work, nth } => What::Finished {
                work,
                nth: nth.into(),
            },
            Told::Ruined { work, nth } => What::Lost {
                work,
                nth: nth.into(),
            },
            Told::ShrineFinished { god, .. } => What::ShrineFinished { god },
            Told::ShrineRuined { god, .. } => What::ShrineLost { god },
            Told::Forgotten { god } => What::GodForgotten { god },
            Told::Over { heads } => What::Over {
                heads: heads.into(),
            },
            Told::Knelt { deed, .. } => What::Knelt { to: deed.home },
            Told::BrokeAway { deed, .. } => What::BrokeAway { from: deed.home },
            Told::StateFell { had, left, .. } => What::StateFell { had, left },
            Told::Land
            | Told::TakenOver { .. }
            | Told::Weather { .. }
            | Told::Harvest { .. }
            | Told::Won { .. }
            | Told::Scarce { .. }
            | Told::Recovered { .. }
            | Told::Traders { .. }
            | Told::StoreLow { .. }
            | Told::StoreEmpty
            | Told::StoreFilled { .. }
            | Told::PriceRose { .. }
            | Told::PriceFell { .. }
            | Told::Kept { .. }
            | Told::Born { .. }
            | Told::Wed { .. }
            | Told::Died { .. }
            | Told::Came { .. }
            | Told::TakenIn { .. }
            | Told::Custom { .. }
            | Told::Idea { .. }
            | Told::Begun { .. }
            | Told::Worn { .. }
            | Told::Mended { .. }
            | Told::NoPlotLeft { .. }
            | Told::WedHere { .. }
            | Told::CameFrom { .. }
            | Told::CameBack { .. }
            | Told::ShopOpened { .. }
            | Told::ShopClosed { .. }
            | Told::GoodsSold { .. }
            | Told::GoodsBought { .. }
            | Told::LoadsSent { .. }
            | Told::LoadsCame { .. }
            | Told::Bridge { .. }
            | Told::Lived { .. }
            | Told::Looked { .. }
            | Told::Deed { .. }
            | Told::Credited { .. }
            | Told::Gave { .. }
            | Told::Fever { .. }
            | Told::ShrineBegun { .. }
            | Told::ShrineWorn { .. }
            | Told::DuesPaid { .. }
            | Told::DuesMissed { .. }
            | Told::DuesCame { .. }
            | Told::SilverDug { .. }
            | Told::TookToTheLand { .. } => return Self::default(),
        };
        what.into()
    }

    /// `heads`: how many people it names.
    fn of_event(kind: &EventKind, heads: u32) -> Self {
        let what = match *kind {
            EventKind::Counted(ref told) => return Self::of_told(told),
            EventKind::Left { reason } => return Self::leaving(reason, heads),
            EventKind::Died { reason, .. } => match reason {
                DeathReason::Starvation | DeathReason::Weakness => What::Hunger {
                    dead: heads,
                    fled: 0,
                },
                DeathReason::Fever => What::Fever { dead: heads },
                DeathReason::OldAge | DeathReason::Misfortune => return Self::default(),
            },
            EventKind::HouseBurned => What::Fire {
                houses: 1,
                store_kg: 0,
            },
            EventKind::StoreBurned { grams } => What::Fire {
                houses: 0,
                store_kg: (grams / 1_000) as u32,
            },
            EventKind::WorkFinished { work, nth, .. } => What::Finished { work, nth },
            EventKind::WorkRuined { work, nth } => What::Lost { work, nth },
            EventKind::ShrineFinished { god, .. } => What::ShrineFinished { god },
            EventKind::ShrineRuined { god, .. } => What::ShrineLost { god },
            EventKind::GodForgotten { god } => What::GodForgotten { god },
            _ => return Self::default(),
        };
        what.into()
    }

    fn leaving(reason: LeaveReason, heads: u32) -> Self {
        let hungry = reason == LeaveReason::Hunger;
        let what = hungry.then_some(What::Hunger {
            dead: 0,
            fled: heads,
        });
        Self {
            what,
            left: Some((Whither::Beyond(reason), heads)),
        }
    }
}

impl From<What> for Noted {
    fn from(what: What) -> Self {
        Self {
            what: Some(what),
            left: None,
        }
    }
}

impl Settlement {
    /// What this village remembers of itself. Empty for one that is on no planet.
    pub fn annals(&self) -> &Annals {
        &self.annals
    }

    /// From now on it has a name, and annals.
    pub(crate) fn begin_annals(&mut self, name: String, now: Tick) {
        let people = self.life.residents().max(0) as u32;
        let (because, founding) = (self.beginning(), self.founded.as_deref());
        let mut annals = Annals::begun(name, now, because, founding, people);
        annals.follows = self.leading(None);
        annals.read(&self.life);
        self.annals = annals;
    }

    /// Somebody looks, or looks away: nothing of the history that is told anew is news.
    /// `events`: what the entries of the counts are in the log of the world.
    pub(crate) fn told_anew(&mut self, events: &[EventId]) {
        let annals = &mut self.annals;
        if annals.names.is_empty() {
            return;
        }
        let names = annals.names.iter_mut().map(|n| &mut n.because);
        for place in names.chain(annals.great.iter_mut().map(|g| &mut g.place)) {
            if let Place::Counts(entry) = *place
                && let Some(event) = events.get(entry.index())
            {
                *place = Place::World(*event);
            }
        }
        annals.read = match &self.life {
            Life::Full(sim) => sim.world().events.len() as u32,
            Life::Coarse(far) => far.counts.log.entries().len() as u32,
        };
    }

    pub(crate) fn turn_annals(&mut self, now: Tick) {
        let closed = self.over.is_some() && self.annals.years.last() == Some(&0);
        if self.annals.names.is_empty() || closed {
            return;
        }
        self.annals.read(&self.life);
        let follows = self.annals.follows;
        let leading = self.leading(follows);
        if self.over.is_none() && leading != follows {
            let place = self.why_belief(leading.or(follows).unwrap_or(God::You), leading.is_some());
            self.annals.follows = leading;
            self.annals
                .take_note(now, place, What::BeliefTurned { to: leading }.into());
        }
        let people = self.life.residents().max(0) as u32;
        self.annals.turn(now, people);
    }

    /// For loading: nothing in them points nowhere or has a size it cannot have.
    pub(crate) fn has_possible_annals(&self) -> bool {
        let a = &self.annals;
        if a.names.is_empty() {
            return *a == Annals::default();
        }
        let (tick, told) = match &self.life {
            Life::Full(sim) => (sim.world().tick, sim.world().events.len()),
            Life::Coarse(far) => (far.counts.tick, far.counts.log.entries().len()),
        };
        let long_ago = a.since.saturating_sub(a.first).max(0) as u64;
        a.step > 0
            && a.step.is_multiple_of(DECADE as u32)
            && (0..=tick / YEAR).contains(&a.first)
            && (a.first..=tick / YEAR).contains(&a.since)
            && long_ago.is_multiple_of(DECADE as u64)
            && a.long_ago.len() as u64 == long_ago.div_ceil(a.step.into())
            && a.long_ago.len() < LONG_AGO
            && (1..YEARS + DECADE).contains(&a.years.len())
            && a.since + a.years.len() as i64 - 1 <= tick / YEAR
            && a.read as usize <= told
            && matches!(a.great.first().map(|g| g.what), Some(What::Founded { .. }))
            && a.great.is_sorted_by_key(|g| g.tick)
            && a.great.iter().all(|g| (0..=tick).contains(&g.tick))
            && a.names.is_sorted_by_key(|n| n.since)
            && a.cited().all(|place| self.tale(place).is_some())
    }

    /// The god that most people here hold with, if they held with this one before.
    fn leading(&self, before: Option<God>) -> Option<God> {
        let share = |god: God| match &self.life {
            Life::Full(sim) => {
                let world = sim.world();
                let gods = world.gods.as_ref();
                let believers = gods.map_or(0, |g| g.believers(god));
                (believers * 1_000 / world.residents.len().max(1)) as i32
            }
            Life::Coarse(far) => {
                let of = far.counts.belief().map(|b| b.of(god));
                let of = of.filter(|g| !g.is_lost());
                of.map_or(0, |g| (g.believing() * 1_000.0) as i32)
            }
        };
        let leads = |god: &God| share(*god) >= HOLD && share(*god) >= share(god.other()) + MORE;
        let stays = before.filter(|god| share(*god) >= HOLD_ON);
        God::ALL.into_iter().find(leads).or(stays)
    }

    /// What last moved most here to hold with a god, or no longer to.
    fn why_belief(&self, god: God, rose: bool) -> Place {
        let of_mood = |of: &OfGod| {
            let [trust, fear] = Feeling::ALL.map(|f| of.mood(f));
            let mood = if trust.mean() >= fear.mean() {
                trust
            } else {
                fear
            };
            if rose { mood.raised } else { mood.lowered }
        };
        let told = |world: &crate::world::World| {
            let gods = world.gods.as_ref()?;
            Some(Place::World(gods.of(god).told.2))
        };
        let why = match &self.life {
            Life::Full(sim) => told(sim.world()),
            Life::Coarse(far) => {
                let why = far.counts.belief().map(|b| of_mood(b.of(god)));
                // It says no more than that the counting began.
                let why = why.filter(|e| {
                    let told = far.counts.log.get(*e).map(|e| e.told);
                    !matches!(told, None | Some(Told::TakenOver { .. }))
                });
                why.map(Place::Counts).or_else(|| far.left().and_then(told))
            }
        };
        why.unwrap_or_else(|| self.beginning())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::DAY;

    const HERE: Place = Place::Counts(EventId(0));

    fn annals() -> Annals {
        Annals::begun("Holm".into(), 7 * YEAR, HERE, None, 7)
    }

    /// The most it can ever be: a village where something of every kind happens in
    /// every one of 30,000 years.
    #[test]
    fn annals_stay_small_however_long_a_village_lives() {
        let mut annals = annals();
        let mut most = 0;
        for year in 8..30_000u32 {
            let tick = i64::from(year) * YEAR;
            let mut happens = |noted| annals.take_note(tick, HERE, noted);
            happens(What::Fever { dead: year % 9 }.into());
            happens(Noted::leaving(LeaveReason::Hunger, 200));
            happens(Noted::of_told(&Told::Founders {
                village: SettlementId(year),
                heads: 50,
                why: Why::Quarrel,
            }));
            annals.turn(tick, year);
            most = most.max(postcard::to_stdvec(&annals).unwrap().len());
        }
        assert!(annals.great.len() <= MOST && annals.long_ago.len() < LONG_AGO);
        assert!(matches!(annals.great[0].what, What::Founded { .. }));
        let hungry = Whither::Beyond(LeaveReason::Hunger);
        assert_eq!(annals.left[&hungry], 200 * 29_992);
        let others = 29_992 - DAUGHTERS as u32;
        assert_eq!(annals.left[&Whither::Others], 50 * others);
        assert!(most < 2_500, "{most} bytes");

        let kept: Vec<(i64, u32)> = annals.people().collect();
        assert_eq!(kept[0], (7, 7));
        assert!(kept.iter().all(|(year, heads)| *year == i64::from(*heads)));
        assert!(kept[kept.len() - YEARS..].is_sorted_by(|a, b| a.0 + 1 == b.0));
        assert_eq!(kept.last(), Some(&(29_999, 29_999)));
        assert!(kept.is_sorted_by(|a, b| a.0 < b.0 && b.0 - a.0 <= 170));
    }

    #[test]
    fn what_happens_in_one_year_is_told_once_and_little_things_are_let_go_first() {
        let mut annals = annals();
        annals.years = vec![300];
        let mut happens = |year: i64, day: i64, what: What| {
            annals.take_note(year * YEAR + day * DAY, HERE, what.into());
        };
        let hunger = |dead, fled| What::Hunger { dead, fled };
        happens(8, 3, hunger(2, 0));
        happens(8, 40, What::GodForgotten { god: God::You });
        happens(8, 60, hunger(0, 5));
        happens(9, 2, hunger(0, 3));
        annals.turn(10 * YEAR, 300);
        let what: Vec<What> = annals.great[1..].iter().map(|g| g.what).collect();
        // Three of three hundred who left are no great event.
        assert_eq!(what, [hunger(2, 5), What::GodForgotten { god: God::You }]);
        for nth in 10..200 {
            let work = WorkKind::Mill;
            let year = i64::from(nth);
            let what = What::Finished { work, nth };
            annals.take_note(year * YEAR + 1, HERE, what.into());
            annals.turn((year + 1) * YEAR, 300);
        }
        assert_eq!(annals.great.len(), MOST);
        assert!((annals.great.iter()).any(|g| g.what == What::GodForgotten { god: God::You }));
        assert_eq!(annals.great[MOST - 1].tick, 199 * YEAR + 1);
    }

    #[test]
    fn a_name_is_what_it_was_then() {
        let mut annals = annals();
        annals.rename("Gretas Rest".into(), 20 * YEAR, HERE);
        assert_eq!(annals.name(), "Gretas Rest");
        for (year, name) in [(0, "Holm"), (19, "Holm"), (20, "Gretas Rest")] {
            assert_eq!(annals.name_at(year * YEAR), name);
        }
    }
}
