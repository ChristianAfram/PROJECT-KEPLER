//! Many settlements side by side, each with its place on the land. Whoever looks at
//! one makes it a full world, and whoever looks away lets it be counted again.
//!
//! Looking changes what will happen: the luck of people simulated one by one is not
//! that of people who are counted. So it is a command like any other, given at the end
//! of a month, logged, and the same seed and commands give the same settlements. They
//! do not touch each other, so it does not matter which thread lives which.
//!
//! How they found each other is up to [`crate::continent`].
//!
//! `approximate`: no trade, no roads and no gods between or over them yet.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, MONTH, Tick};
use crate::coarse::found::{Founding, Party, Wish};
use crate::coarse::log::Told;
use crate::coarse::look::Unwatched;
use crate::coarse::wed::Seeker;
use crate::coarse::{Counts, Hearths};
use crate::commands::Command;
use crate::events::EventKind;
use crate::homeland::Homeland;
use crate::ids::{EventId, SettlementId, Who};
use crate::ledger::{Food, Money};
use crate::locale::Locale;
use crate::narrate;
pub use crate::planet::SiteId;
use crate::sim::Sim;
use crate::world::{StateHash, World};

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
    /// Who and what came from there.
    pub founded: Option<Arc<Founding>>,
    pub life: Life,
    /// When the last ones left. Only the history goes on being there.
    pub over: Option<Tick>,
    /// How many numbers were given to people whom nobody had seen, when somebody
    /// began to look.
    numbered: u32,
    /// Who came from other settlements while nobody looked, by the id they got when
    /// somebody did.
    came: BTreeMap<u32, Who>,
}

/// What left a settlement for others: heads, grams and pence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub heads: i64,
    pub food: i64,
    pub money: i64,
}

/// Something in the history of a settlement: of the time when somebody looked, or
/// from the counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Past {
    Seen(EventId),
    Counted(EventId),
}

impl Settlement {
    fn new(id: SettlementId, site: SiteId, far: Unwatched, by: Option<Arc<Founding>>) -> Self {
        Self {
            id,
            site,
            founding: EventId(0),
            mother: by.as_ref().map(|f| f.mother),
            founded: by,
            life: Life::Coarse(Box::new(far)),
            over: None,
            numbered: 0,
            came: BTreeMap::new(),
        }
    }

    /// Of how many people or how old they are nothing is asked here: see [`Counts`].
    /// `None` where gods are, for what people believe is not counted.
    pub(crate) fn counts(&self) -> Option<Cow<'_, Counts>> {
        match &self.life {
            Life::Coarse(far) => Some(Cow::Borrowed(&far.counts)),
            Life::Full(sim) if sim.world().gods.is_none() => {
                Some(Cow::Owned(Counts::of(sim.world())))
            }
            Life::Full(_) => None,
        }
    }

    /// Who somebody is whom this settlement knows by a number.
    pub fn who(&self, number: u32) -> Who {
        let incomer = || self.counted()?.incomer(number);
        let founder = || Some(self.founded.as_ref()?.people().nth(number as usize)?.who);
        let known = incomer().or_else(|| self.came.get(&number).copied());
        known.or_else(founder).unwrap_or(Who {
            village: self.id,
            number,
        })
    }

    /// Of all who are counted here, and of their parents.
    fn register(&self) -> BTreeMap<u32, Who> {
        let counted = self.counted().into_iter();
        let numbers = counted.flat_map(Counts::numbers_and_parents);
        numbers.map(|n| (n, self.who(n))).collect()
    }

    fn look(&mut self) -> bool {
        let Life::Coarse(far) = &self.life else {
            return false;
        };
        self.numbered = far.counts.numbers_given();
        let (sim, ids) = far.as_ref().clone().look_and_tell();
        let came = far.counts.incomers();
        let came = came.filter_map(|(n, who)| Some((ids.get(&n)?.0, who)));
        self.came.extend(came);
        self.life = Life::Full(Box::new(sim));
        true
    }

    fn look_away(&mut self) -> bool {
        let Life::Full(sim) = &self.life else {
            return false;
        };
        let mut far = Unwatched::leave(sim.as_ref().clone());
        far.counts.number_from(self.numbered);
        self.life = Life::Coarse(Box::new(far));
        true
    }

    /// They go to found `village` in such a land. Where somebody looks, the settlement
    /// is counted for the moment in which they go.
    fn send(&mut self, mut wish: Wish, village: SettlementId, land: Homeland) -> Option<Founding> {
        if let Life::Full(sim) = &mut self.life {
            sim.tell(|world| wish.tell_in(world, village));
        }
        let watched = self.look_away();
        let (me, register) = (self.id, self.register());
        let who = |number: u32| register[&number];
        let Life::Coarse(far) = &mut self.life else {
            return None;
        };
        let founding = far.send(wish, me, village, land, &who);
        if watched {
            self.look();
        }
        Some(founding)
    }

    /// All who live here, in the order in which they are counted.
    pub fn people(&self) -> Vec<Who> {
        match &self.life {
            Life::Full(sim) => {
                let here = sim.world().residents.iter();
                here.map(|p| self.who(p.0)).collect()
            }
            Life::Coarse(far) => far.counts.numbers().map(|n| self.who(n)).collect(),
        }
    }

    /// Whoever found nobody to marry at home. Nobody comes or goes while somebody looks.
    pub(crate) fn seekers(&self) -> [Vec<Seeker>; 2] {
        match &self.life {
            Life::Coarse(far) if self.over.is_none() => far.counts.seekers(),
            _ => Default::default(),
        }
    }

    pub(crate) fn wed_away(&mut self, number: u32, land: Homeland) -> Option<Party> {
        let register = self.register();
        let who = |number: u32| register[&number];
        match &mut self.life {
            Life::Coarse(far) => far.wed_away(number, land, &who),
            Life::Full(_) => None,
        }
    }

    pub(crate) fn wed_here(&mut self, party: Party, number: u32) {
        if let Life::Coarse(far) = &mut self.life {
            far.counts.wed_here(party, number);
        }
    }

    pub(crate) fn tell_weddings(&mut self, went: u16, came: u16) {
        if let Life::Coarse(far) = &mut self.life {
            far.counts.tell_weddings(went, came);
        }
    }

    // ---- its past ----------------------------------------------------------

    /// As it is, or as it was when somebody last looked.
    fn seen(&self) -> Option<&World> {
        match &self.life {
            Life::Full(sim) => Some(sim.world()),
            Life::Coarse(far) => far.left(),
        }
    }

    fn counted(&self) -> Option<&Counts> {
        match &self.life {
            Life::Full(_) => None,
            Life::Coarse(far) => Some(&far.counts),
        }
    }

    pub fn beginning(&self) -> Past {
        match self.seen() {
            Some(_) => Past::Seen(self.founding),
            None => Past::Counted(self.founding),
        }
    }

    /// When people went from here to found that village.
    pub fn sending(&self, village: SettlementId) -> Option<Past> {
        let is = |told: &Told| matches!(told, Told::Founders { village: v, .. } if *v == village);
        let counted = self.counted().and_then(|c| c.latest(is));
        counted.map(Past::Counted).or_else(|| {
            let mut events = self.seen()?.events.iter().rev();
            let sent = events.find(|e| matches!(&e.kind, EventKind::Counted(told) if is(told)));
            sent.map(|e| Past::Seen(e.id))
        })
    }

    /// When the last ones left.
    pub fn end(&self) -> Option<Past> {
        let end = |told: &Told| matches!(told, Told::Over { .. });
        let told = self.counted().and_then(|c| c.latest(end));
        told.map(Past::Counted)
    }

    /// Of something in its history, most important first.
    pub fn causes(&self, of: Past) -> Vec<Past> {
        match of {
            Past::Seen(event) => {
                let event = self.seen().and_then(|w| w.events.get(event));
                let causes = event.into_iter().flat_map(|e| &e.causes);
                causes.map(|c| Past::Seen(*c)).collect()
            }
            Past::Counted(entry) => {
                let entry = self.counted().and_then(|c| c.log.get(entry));
                let causes = entry.into_iter().flat_map(|e| e.causes());
                let first = |c: EventId| c == self.founding;
                causes
                    .map(|c| {
                        if first(c) {
                            self.beginning()
                        } else {
                            Past::Counted(c)
                        }
                    })
                    .collect()
            }
        }
    }

    /// When it was told, and what. `None` if there is no such thing.
    pub fn tell(&self, past: Past) -> Option<(Tick, String)> {
        match past {
            Past::Seen(event) => {
                let world = self.seen()?;
                let event = world.events.get(event)?;
                Some((event.tick, narrate::describe(world, event)))
            }
            Past::Counted(entry) => {
                let entry = self.counted()?.log.get(entry)?;
                Some((Tick::from(entry.day) * DAY, entry.told.sentence()))
            }
        }
    }

    /// Heads, grams and pence that founders took along, by its own books. `None` if
    /// somebody has looked: then they are in one sum with all else.
    pub(crate) fn gave_founders(&self) -> Option<[i64; 3]> {
        let counts = self.counted().filter(|_| self.seen().is_none())?;
        let (c, f, m) = (&counts.census, &counts.food, &counts.money);
        Some([c.founders, f.founders, m.founders])
    }

    /// By its own books, less what came from others.
    pub fn sent(&self) -> Sent {
        let mut sent = Sent::default();
        if let Some(world) = self.seen() {
            sent.heads -= world.crossed();
            sent.food += world.food.balance(Food::Road);
            sent.money += world.money.balance(Money::Road);
        }
        if let Some(counts) = self.counted() {
            let (c, f, m) = (&counts.census, &counts.food, &counts.money);
            sent.heads += c.founders + c.sent - c.received;
            sent.food += f.founders + f.sent - f.received;
            sent.money += m.founders + m.sent - m.received;
        }
        sent
    }

    /// Of itself and how it came to be where it is.
    pub fn hash(&self) -> StateHash {
        let who = (self.id, self.site, self.founding, self.mother);
        let since = (
            self.founded.as_deref(),
            self.over,
            self.numbered,
            &self.came,
        );
        let mut all = blake3::Hasher::new();
        all.update(&postcard::to_stdvec(&(who, since)).expect("state serialises"));
        all.update(&self.life.hash().0);
        StateHash(*all.finalize().as_bytes())
    }
}

fn next_of<I: Iterator>(waiting: &Mutex<I>) -> Option<I::Item> {
    let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
    waiting.next()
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
            Settlement::new(SettlementId(n as u32), *site, far, None)
        };
        Self {
            tick: 0,
            all: sites.iter().enumerate().map(first).collect(),
            orders: Vec::new(),
        }
    }

    /// The first villages of a land where nobody else lives.
    pub(crate) fn first(seed: u64, sites: &[(SiteId, Homeland, Locale)]) -> Self {
        let first = sites.iter().zip(0..).map(|((site, land, locale), n)| {
            let far = Unwatched::first(*land, seed, *locale);
            Settlement::new(SettlementId(n), *site, far, None)
        });
        Self {
            tick: 0,
            all: first.collect(),
            orders: Vec::new(),
        }
    }

    /// Somebody goes from `mother` to found a village, which gets the next number.
    pub(crate) fn send(
        &mut self,
        mother: SettlementId,
        wish: Wish,
        village: SettlementId,
        land: Homeland,
    ) -> Option<Founding> {
        self.all.get_mut(mother.index())?.send(wish, village, land)
    }

    /// Those who were sent settle down, each village on the site and in the land and
    /// under the seed of its place.
    pub(crate) fn settle(
        &mut self,
        new: Vec<(SiteId, Homeland, u64, Locale, Founding)>,
        threads: usize,
    ) {
        let mut done: Vec<(usize, Unwatched, SiteId, Arc<Founding>)> = Vec::new();
        let waiting = Mutex::new(new.into_iter().enumerate());
        let ready = Mutex::new(&mut done);
        std::thread::scope(|scope| {
            for _ in 0..threads.max(1) {
                scope.spawn(|| {
                    while let Some((n, (site, land, seed, locale, founding))) = next_of(&waiting) {
                        let founding = Arc::new(founding);
                        let far = Unwatched::founded_by(land, seed, locale, Arc::clone(&founding));
                        let mut ready = ready.lock().unwrap_or_else(PoisonError::into_inner);
                        ready.push((n, far, site, founding));
                    }
                });
            }
        });
        done.sort_by_key(|(n, ..)| *n);
        for (_, far, site, founding) in done {
            let id = SettlementId(self.all.len() as u32);
            self.all
                .push(Settlement::new(id, site, far, Some(founding)));
        }
    }

    pub(crate) fn get_mut(&mut self, id: SettlementId) -> Option<&mut Settlement> {
        self.all.get_mut(id.index())
    }

    /// A village where nobody looks comes to its end.
    pub(crate) fn end(&mut self, id: SettlementId) {
        if let Some(settlement) = self.all.get_mut(id.index())
            && let Life::Coarse(far) = &mut settlement.life
        {
            far.counts.end();
            settlement.over = Some(self.tick);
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
    /// somebody looks already or nobody lives, or to use a power where nobody looks.
    pub fn apply(&mut self, order: Order) -> bool {
        let (Order::Look(id) | Order::LookAway(id) | Order::Give(id, _)) = order;
        let Some(settlement) = self.all.get_mut(id.index()) else {
            return false;
        };
        let done = match (order, &mut settlement.life) {
            (Order::Look(_), _) => settlement.over.is_none() && settlement.look(),
            (Order::LookAway(_), _) => settlement.look_away(),
            (Order::Give(_, command), Life::Full(sim)) => {
                sim.apply(command);
                true
            }
            (Order::Give(..), Life::Coarse(_)) => false,
        };
        if !done {
            return false;
        }
        let tick = self.tick;
        self.orders.push(LoggedOrder { tick, order });
        true
    }

    /// Let so many months pass, on so many threads. Each takes the next settlement
    /// that nobody has lived yet, and has its own room to work in.
    pub fn advance_months(&mut self, months: u32, threads: usize) {
        let waiting = Mutex::new(self.all.iter_mut().filter(|s| s.over.is_none()));
        std::thread::scope(|scope| {
            for _ in 0..threads.max(1) {
                scope.spawn(|| {
                    let mut room = Hearths::default();
                    while let Some(settlement) = next_of(&waiting) {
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
