//! Many settlements side by side, each with its place on the land. Whoever looks at
//! one makes it a full world, and whoever looks away lets it be counted again.
//!
//! Looking changes what will happen: the luck of people simulated one by one is not
//! that of people who are counted. So it is a command like any other, given at the end
//! of a month, logged, and the same seed and commands give the same settlements. They
//! do not touch each other within a month, so it does not matter which thread lives
//! which.
//!
//! The gods, if there are any, know all of them. What people give to a god anywhere it
//! can spend anywhere: at the end of every month all its favour is put together and
//! shared out evenly over the villages where anybody lives. The player can spend all of
//! it in one. A god is forgotten when nobody anywhere has believed in it for a year.
//!
//! `approximate`: no trade and no roads between them yet, and none founds another.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, MONTH, Tick};
use crate::coarse::Hearths;
use crate::coarse::log::{Entry, Told};
use crate::coarse::look::{Unwatched, told_favour};
use crate::commands::Command;
use crate::events::{Event, EventKind};
use crate::gods::{God, WithGods, price};
use crate::homeland::Homeland;
use crate::ids::{EventId, SettlementId};
use crate::sim::Sim;
use crate::ties::Bonds;
use crate::world::StateHash;

/// A place on the land where a settlement can stand. Only the geography knows more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SiteId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    Look(SettlementId),
    LookAway(SettlementId),
    /// A power. Without gods it takes somebody who looks.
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

    /// What a god can spend here. `None` without gods, or if it has lost.
    pub fn hand(&self, god: God) -> Option<i64> {
        match &self.life {
            Life::Full(sim) => {
                let standing = sim.world().gods.as_ref()?.of(god);
                standing.lost.is_none().then(|| standing.held())
            }
            Life::Coarse(far) => {
                let own = far.counts.belief()?.of(god);
                (!own.is_lost()).then(|| own.hand.into())
            }
        }
    }

    fn set_hand(&mut self, god: God, favour: i64) {
        match &mut self.life {
            Life::Full(sim) => {
                if let Some(gods) = &mut sim.world_mut().gods {
                    gods.of_mut(god).hand(favour);
                }
            }
            Life::Coarse(far) => {
                if let Some(belief) = far.counts.belief_mut() {
                    belief.hand(god, favour);
                }
            }
        }
    }

    /// Whether nobody here has believed in this god for a year.
    fn is_empty_of(&self, god: God) -> bool {
        match &self.life {
            Life::Full(sim) => {
                let world = sim.world();
                let gods = world.gods.as_ref();
                gods.is_none_or(|g| {
                    let standing = g.of(god);
                    standing.lost.is_some()
                        || standing.is_forgotten(world.tick) && g.believers(god) == 0
                })
            }
            Life::Coarse(far) => far.counts.is_empty_of(god),
        }
    }

    fn forget(&mut self, god: God) {
        match &mut self.life {
            Life::Full(sim) => {
                let world = sim.world_mut();
                let gods = world.gods.as_ref();
                if gods.is_some_and(|g| g.of(god).lost.is_none()) {
                    world.forget_god(god);
                }
            }
            Life::Coarse(far) => far.counts.forget(god),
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
    /// By god: favour that is left over when it is shared out. `None` without gods.
    pot: Option<[i64; 2]>,
}

impl Settlements {
    /// The first ones, on these sites. Nobody looks at any of them yet. Those in the
    /// same kind of land have different luck.
    pub fn found(seed: u64, sites: &[(SiteId, Homeland)]) -> Self {
        Self::found_among(seed, sites, WithGods::Off)
    }

    /// The same, with or without gods who live on what people believe.
    pub fn found_among(seed: u64, sites: &[(SiteId, Homeland)], gods: WithGods) -> Self {
        let first = |(n, (site, land)): (usize, &(SiteId, Homeland))| {
            let alike = sites[..n].iter().filter(|(_, other)| other == land);
            let mut far = Unwatched::founded_among(*land, seed + alike.count() as u64, gods);
            if let Some(belief) = far.counts.belief_mut() {
                belief.one_of_many = sites.len() > 1;
            }
            let life = Life::Coarse(Box::new(far));
            Settlement::new(SettlementId(n as u32), *site, EventId(0), None, life)
        };
        Self {
            tick: 0,
            all: sites.iter().enumerate().map(first).collect(),
            orders: Vec::new(),
            pot: (gods == WithGods::On).then_some([0; 2]),
        }
    }

    /// The same founding, with or without ties between people everywhere.
    pub fn with_ties(mut self, bonds: Bonds) -> Self {
        for settlement in &mut self.all {
            if let Life::Coarse(far) = &mut settlement.life {
                **far = far.as_ref().clone().with_ties(bonds);
            }
        }
        self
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
    /// somebody looks already, or to use a power that a counted village does not feel or
    /// that costs more than there is.
    pub fn apply(&mut self, order: Order) -> bool {
        let (Order::Look(id) | Order::LookAway(id) | Order::Give(id, _)) = order;
        if let Order::Give(id, command) = order {
            self.lend(God::You, id, price(&command.bounded()));
        }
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
            (Order::Give(_, command), Life::Coarse(far)) => {
                if !far.counts.act(God::You, command, &[]) {
                    return false;
                }
            }
            _ => return false,
        }
        let tick = self.tick;
        self.orders.push(LoggedOrder { tick, order });
        true
    }

    // ---- the gods ----------------------------------------------------------

    /// All that a god can spend, wherever people gave it.
    pub fn favour(&self, god: God) -> i64 {
        let hands = self.all.iter().filter_map(|s| s.hand(god));
        self.pot.map_or(0, |p| p[god as usize]) + hands.sum::<i64>()
    }

    /// The other villages lend a god what it lacks in this one, if they can.
    fn lend(&mut self, god: God, id: SettlementId, price: i64) {
        let Some(own) = self.get(id).and_then(|s| s.hand(god)) else {
            return;
        };
        if own < price && price <= self.favour(god) {
            self.share_out(god, Some((id, price)));
        }
    }

    /// Everywhere it gets as much, but for one village that gets this much first.
    fn share_out(&mut self, god: God, first: Option<(SettlementId, i64)>) {
        let all = self.favour(god);
        let Some(pot) = &mut self.pot else { return };
        let left = all - first.map_or(0, |f| f.1);
        let is_first = |s: &Settlement| first.is_some_and(|f| f.0 == s.id);
        let lived_in = |s: &Settlement| s.hand(god).is_some() && s.life.residents() > 0;
        let shares = |s: &&Settlement| lived_in(s) && !is_first(s);
        let many = self.all.iter().filter(shares).count() as i64;
        let each = left.checked_div(many).unwrap_or(0);
        pot[god as usize] = left - each * many;
        for settlement in self.all.iter_mut().filter(|s| s.hand(god).is_some()) {
            let hand = match first {
                Some((id, much)) if id == settlement.id => much,
                _ if settlement.life.residents() > 0 => each,
                _ => 0,
            };
            settlement.set_hand(god, hand);
        }
    }

    /// At the end of every month.
    fn gods_look_round(&mut self) {
        for god in God::ALL {
            if self.all.iter().all(|s| s.is_empty_of(god)) {
                self.all.iter_mut().for_each(|s| s.forget(god));
            }
            self.share_out(god, None);
        }
    }

    /// What is wrong with the books, in every settlement and between them.
    pub fn audit(&self) -> Vec<String> {
        let of = |s: &Settlement| {
            let wrong = s.life.audit().into_iter();
            wrong.map(|w| format!("{}: {w}", s.id)).collect::<Vec<_>>()
        };
        let mut wrong: Vec<String> = self.all.iter().flat_map(of).collect();
        let Some(pot) = self.pot else { return wrong };
        for god in God::ALL {
            let held = |s: &Settlement| match &s.life {
                Life::Full(sim) => sim.world().gods.as_ref().map_or(0, |g| g.of(god).held()),
                Life::Coarse(far) => far.counts.belief().map_or(0, |b| b.of(god).hand.into()),
            };
            let told = |s: &Settlement| match &s.life {
                Life::Full(sim) => told_favour(sim.world(), god),
                Life::Coarse(far) => far.told_favour(god),
            };
            let held = pot[god as usize] + self.all.iter().map(held).sum::<i64>();
            let told: i64 = self.all.iter().map(told).sum();
            if held != told {
                wrong.push(format!("{god} holds {held} favour, the logs say {told}"));
            }
        }
        wrong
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
        let mut rooms = Vec::new();
        rooms.resize_with(threads.max(1), Hearths::default);
        if self.pot.is_none() {
            self.pass(months, &mut rooms);
        } else {
            for _ in 0..months {
                self.pass(1, &mut rooms);
                self.gods_look_round();
            }
        }
        self.tick += Tick::from(months) * MONTH;
    }

    fn pass(&mut self, months: u32, rooms: &mut [Hearths]) {
        let waiting = Mutex::new(self.all.iter_mut());
        let next = || {
            waiting
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .next()
        };
        std::thread::scope(|scope| {
            for room in rooms {
                scope.spawn(|| {
                    while let Some(settlement) = next() {
                        settlement.life.pass(months, room);
                    }
                });
            }
        });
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
        if let Some(pot) = &self.pot {
            all.update(&postcard::to_stdvec(pot).expect("state serialises"));
        }
        for settlement in &self.all {
            all.update(&settlement.hash().0);
        }
        StateHash(*all.finalize().as_bytes())
    }
}
