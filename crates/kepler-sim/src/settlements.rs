//! Many settlements side by side, each with its place on the land. Whoever looks at
//! one makes it a full world, and whoever looks away lets it be counted again.
//!
//! Looking changes what will happen: the luck of people simulated one by one is not
//! that of people who are counted. So it is a command like any other, given at the end
//! of a month, logged, and the same seed and commands give the same settlements. They
//! do not touch each other, so it does not matter which thread lives which.
//!
//! `approximate`: no trade, no roads and no gods between or over them yet, and none
//! founds another.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, MONTH, Tick};
use crate::coarse::Hearths;
use crate::coarse::log::{Entry, Told};
use crate::coarse::look::Unwatched;
use crate::commands::Command;
use crate::events::{Event, EventKind};
use crate::homeland::Homeland;
use crate::ids::{EventId, SettlementId};
use crate::sim::Sim;
use crate::world::StateHash;

/// A place on the land where a settlement can stand. Only the geography knows more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SiteId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    Look(SettlementId),
    LookAway(SettlementId),
    /// A power, where somebody looks.
    Give(SettlementId, Command),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedOrder {
    pub tick: Tick,
    pub order: Order,
}

/// Something that happened in a settlement, to be cited from anywhere for good. An
/// [`EventId`] will not do: that of a counted event changes when somebody looks. So
/// the settlement gives out a number, see [`Settlement::cite`], and finds the event
/// again wherever it is told by then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Cited {
    pub home: SettlementId,
    pub nth: u32,
}

impl std::fmt::Display for Cited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}#{}", self.home, self.nth)
    }
}

impl std::str::FromStr for Cited {
    type Err = String;

    /// As `Display` prints it, `v3#17`.
    fn from_str(s: &str) -> Result<Self, String> {
        let wrong = || "expected settlement#number".to_string();
        let (home, nth) = s.split_once('#').ok_or_else(wrong)?;
        Ok(Self {
            home: home.parse().map_err(|_| wrong())?,
            nth: nth.parse().map_err(|_| wrong())?,
        })
    }
}

/// Where an event of a settlement is told now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Place {
    /// In the log of the full world, where it stays.
    World(EventId),
    /// In that of the counts, until somebody looks.
    Counts(EventId),
}

/// An event, however closely it was seen.
#[derive(Clone, Copy, Debug)]
pub enum Tale<'a> {
    Full(&'a Event),
    /// `approximate`: by household and month.
    Coarse(&'a Entry),
}

impl Tale<'_> {
    pub fn tick(&self) -> Tick {
        match self {
            Self::Full(event) => event.tick,
            Self::Coarse(entry) => Tick::from(entry.day) * DAY,
        }
    }

    /// Those of the same settlement, most important first.
    fn causes(&self) -> Vec<Place> {
        match self {
            Self::Full(event) => event.causes.iter().copied().map(Place::World).collect(),
            Self::Coarse(entry) => entry.causes().map(Place::Counts).collect(),
        }
    }

    /// The one from another settlement, if any.
    pub fn elsewhere(&self) -> Option<Cited> {
        match self {
            Self::Full(event) => match event.kind {
                EventKind::Counted(told) => told.elsewhere(),
                _ => None,
            },
            Self::Coarse(entry) => entry.told.elsewhere(),
        }
    }
}

/// One line of [`Settlements::why`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub home: SettlementId,
    pub place: Place,
    /// Distance from the event asked about.
    pub depth: usize,
    /// Already told earlier, its causes are not repeated.
    pub repeated: bool,
}

/// How closely a settlement is simulated.
#[derive(Clone, Debug, PartialEq)]
pub enum Life {
    /// Person by person.
    Full(Box<Sim>),
    /// `approximate`: counted by household.
    Coarse(Box<Unwatched>),
}

impl Life {
    pub fn residents(&self) -> i64 {
        match self {
            Self::Full(sim) => sim.world().residents.len() as i64,
            Self::Coarse(far) => far.counts.heads(),
        }
    }

    pub fn audit(&self) -> Vec<String> {
        match self {
            Self::Full(sim) => sim.world().audit(),
            Self::Coarse(far) => far.counts.audit(),
        }
    }

    pub fn hash(&self) -> StateHash {
        match self {
            Self::Full(sim) => sim.hash(),
            Self::Coarse(far) => far.hash(),
        }
    }

    fn pass(&mut self, months: u32, room: &mut Hearths) {
        match self {
            Self::Full(sim) => sim.advance(Tick::from(months) * MONTH),
            Self::Coarse(far) => far.counts.step_months(i64::from(months), room),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settlement {
    pub id: SettlementId,
    pub site: SiteId,
    /// In its own history, where it is the same event however closely one looks.
    pub founding: EventId,
    /// Where its founders came from. The first ones came from beyond the land.
    pub mother: Option<SettlementId>,
    pub life: Life,
    /// Of its events that are cited from elsewhere: where each is told now, by the
    /// number it was given.
    cited: Vec<Place>,
}

impl Settlement {
    pub fn new(
        id: SettlementId,
        site: SiteId,
        founding: EventId,
        mother: Option<SettlementId>,
        life: Life,
    ) -> Self {
        Self {
            id,
            site,
            founding,
            mother,
            life,
            cited: Vec::new(),
        }
    }

    /// Give an event a number under which it can be cited for good. `event` is its
    /// number today, in the log of the counts if the settlement is counted and else
    /// in that of the world. The same event keeps the number it has. `None` if there
    /// is no such event, or if it says no more than that the counting began.
    pub fn cite(&mut self, event: EventId) -> Option<Cited> {
        let place = match &self.life {
            Life::Full(_) => Place::World(event),
            Life::Coarse(_) => Place::Counts(event),
        };
        if let Tale::Coarse(entry) = self.tale(place)?
            && matches!(entry.told, Told::TakenOver { .. })
        {
            return None;
        }
        let known = self.cited.iter().rposition(|p| *p == place);
        let nth = known.unwrap_or_else(|| {
            self.cited.push(place);
            self.cited.len() - 1
        });
        let (home, nth) = (self.id, nth as u32);
        Some(Cited { home, nth })
    }

    /// Where the event with this number is told now.
    pub fn place(&self, nth: u32) -> Option<Place> {
        self.cited.get(nth as usize).copied()
    }

    pub fn tale(&self, place: Place) -> Option<Tale<'_>> {
        match (&self.life, place) {
            (Life::Full(sim), Place::World(e)) => sim.world().events.get(e).map(Tale::Full),
            (Life::Coarse(far), Place::World(e)) => far.known(e).map(Tale::Full),
            (Life::Coarse(far), Place::Counts(e)) => far.counts.log.get(e).map(Tale::Coarse),
            (Life::Full(_), Place::Counts(_)) => None,
        }
    }

    /// Somebody looks: what was counted is now told by the log of the world.
    fn look(&mut self, far: Unwatched) {
        let (sim, events) = far.look_and_find();
        for place in &mut self.cited {
            if let Place::Counts(entry) = *place {
                *place = Place::World(events[entry.index()]);
            }
        }
        self.life = Life::Full(Box::new(sim));
    }

    /// Of itself and how it came to be where it is.
    pub fn hash(&self) -> StateHash {
        let who = (self.id, self.site, self.founding, self.mother);
        let mut all = blake3::Hasher::new();
        all.update(&postcard::to_stdvec(&who).expect("state serialises"));
        if !self.cited.is_empty() {
            all.update(&postcard::to_stdvec(&self.cited).expect("state serialises"));
        }
        all.update(&self.life.hash().0);
        StateHash(*all.finalize().as_bytes())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settlements {
    tick: Tick,
    /// By id.
    all: Vec<Settlement>,
    orders: Vec<LoggedOrder>,
}

impl Settlements {
    /// The first ones, on these sites. Nobody looks at any of them yet. Those in the
    /// same kind of land have different luck.
    pub fn found(seed: u64, sites: &[(SiteId, Homeland)]) -> Self {
        let first = |(n, (site, land)): (usize, &(SiteId, Homeland))| {
            let alike = sites[..n].iter().filter(|(_, other)| other == land);
            let far = Unwatched::founded(*land, seed + alike.count() as u64);
            let life = Life::Coarse(Box::new(far));
            Settlement::new(SettlementId(n as u32), *site, EventId(0), None, life)
        };
        Self {
            tick: 0,
            all: sites.iter().enumerate().map(first).collect(),
            orders: Vec::new(),
        }
    }

    pub fn all(&self) -> &[Settlement] {
        &self.all
    }

    pub fn get(&self, id: SettlementId) -> Option<&Settlement> {
        self.all.get(id.index())
    }

    pub fn orders(&self) -> &[LoggedOrder] {
        &self.orders
    }

    pub fn tick(&self) -> Tick {
        self.tick
    }

    /// `false`, and nothing is logged, for an order that has no effect: to look where
    /// somebody looks already, or to use a power where nobody does.
    pub fn apply(&mut self, order: Order) -> bool {
        let (Order::Look(id) | Order::LookAway(id) | Order::Give(id, _)) = order;
        let Some(settlement) = self.all.get_mut(id.index()) else {
            return false;
        };
        match (order, &mut settlement.life) {
            (Order::Look(_), Life::Coarse(far)) => {
                let far = far.as_ref().clone();
                settlement.look(far);
            }
            (Order::LookAway(_), Life::Full(sim)) => {
                let far = Unwatched::leave(sim.as_ref().clone());
                settlement.life = Life::Coarse(Box::new(far));
            }
            (Order::Give(_, command), Life::Full(sim)) => {
                sim.apply(command);
            }
            _ => return false,
        }
        let tick = self.tick;
        self.orders.push(LoggedOrder { tick, order });
        true
    }

    /// See [`Settlement::cite`].
    pub fn cite(&mut self, home: SettlementId, event: EventId) -> Option<Cited> {
        self.all.get_mut(home.index())?.cite(event)
    }

    /// The event that was cited.
    pub fn told(&self, cited: Cited) -> Option<Tale<'_>> {
        let home = self.get(cited.home)?;
        home.tale(home.place(cited.nth)?)
    }

    /// Why did this happen? The full cause graph through all settlements, depth
    /// first, effect first. Every event is expanded once. What lay in another
    /// settlement comes before what lay here.
    pub fn why(&self, cited: Cited) -> Vec<Step> {
        let find = |cited: Cited| Some((cited.home, self.get(cited.home)?.place(cited.nth)?));
        let mut steps = Vec::new();
        let mut seen = BTreeSet::new();
        let mut stack: Vec<_> = find(cited).into_iter().map(|at| (at, 0)).collect();
        while let Some(((home, place), depth)) = stack.pop() {
            let Some(tale) = self.get(home).and_then(|s| s.tale(place)) else {
                continue;
            };
            let repeated = !seen.insert((home, place));
            steps.push(Step {
                home,
                place,
                depth,
                repeated,
            });
            if !repeated {
                let here = tale.causes().into_iter().rev().map(|c| (home, c));
                let far = tale.elsewhere().and_then(find);
                stack.extend(here.chain(far).map(|c| (c, depth + 1)));
            }
        }
        steps
    }

    /// Let so many months pass, on so many threads. Each takes the next settlement
    /// that nobody has lived yet, and has its own room to work in.
    pub fn advance_months(&mut self, months: u32, threads: usize) {
        let waiting = Mutex::new(self.all.iter_mut());
        let next = || {
            waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .next()
        };
        std::thread::scope(|scope| {
            for _ in 0..threads.max(1) {
                scope.spawn(|| {
                    let mut room = Hearths::default();
                    while let Some(settlement) = next() {
                        settlement.life.pass(months, &mut room);
                    }
                });
            }
        });
        self.tick += Tick::from(months) * MONTH;
    }

    /// What these orders made of settlements just founded, at the end of the month of
    /// `until`.
    pub fn replay(mut self, orders: &[LoggedOrder], until: Tick, threads: usize) -> Self {
        for logged in orders {
            self.advance_to(logged.tick, threads);
            self.apply(logged.order);
        }
        self.advance_to(until, threads);
        self
    }

    fn advance_to(&mut self, tick: Tick, threads: usize) {
        let months = (tick - self.tick).max(0) / MONTH;
        if months > 0 {
            self.advance_months(months as u32, threads);
        }
    }

    /// Hash of the complete state, history and orders included.
    pub fn hash(&self) -> StateHash {
        let head = (self.tick, &self.orders);
        let bytes = postcard::to_stdvec(&head).expect("state serialises");
        let mut all = blake3::Hasher::new();
        all.update(&bytes);
        for settlement in &self.all {
            all.update(&settlement.hash().0);
        }
        StateHash(*all.finalize().as_bytes())
    }
}
