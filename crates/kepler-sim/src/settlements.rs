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
//! How they found each other and trade is up to [`crate::continent`]; how one may be
//! ahead of the others within a month is in [`ahead`].

pub mod ahead;
mod keep;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::ages::crafts::Crafts;
use crate::annals::Annals;
use crate::clock::{DAY, MONTH, Tick};
use crate::coarse::belief::Creed;
use crate::coarse::found::{Founding, Party, Wish};
use crate::coarse::goods::Stall;
use crate::coarse::log::{Entry, Told};
use crate::coarse::look::{Unwatched, told_favour};
use crate::coarse::moves::{Draw, Prospect, Reason};
use crate::coarse::wed::Seeker;
use crate::coarse::{Counts, Hearths};
use crate::commands::Command;
use crate::continent::trade::Deal;
use crate::events::{Event, EventKind};
use crate::gods::{God, WithGods, price};
use crate::homeland::Homeland;
use crate::ids::{EventId, SettlementId, Who};
use crate::ledger::{Food, Money};
use crate::locale::Locale;
use crate::narrate;
pub use crate::planet::SiteId;
use crate::rules::Rules;
use crate::sim::Sim;
use crate::systems::economy::{self, Outlook};
use crate::ties::Bonds;
use crate::works::{Work, WorkKind};
use crate::world::{StateHash, World};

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
    pub fn homeland(&self) -> Homeland {
        match self {
            Self::Full(sim) => sim.world().homeland,
            Self::Coarse(far) => far.counts.homeland,
        }
    }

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
            Self::Full(sim) => {
                let ahead = sim.world().tick.rem_euclid(MONTH);
                sim.advance(Tick::from(months) * MONTH - ahead);
            }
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
    /// What its history says of their going.
    pub sent_by: Option<Cited>,
    pub life: Life,
    /// When the last ones left. Only the history goes on being there.
    pub over: Option<Tick>,
    /// How many numbers were given to people whom nobody had seen, when somebody
    /// began to look.
    numbered: u32,
    /// Who came from other settlements while nobody looked, by the id they got when
    /// somebody did.
    came: BTreeMap<u32, Who>,
    /// Of its events that are cited from elsewhere: where each is told now, by the
    /// number it was given.
    cited: Vec<Place>,
    /// The numbers, by where it is told.
    numbers: BTreeMap<Place, u32>,
    /// Not in its hash but in that of the continent, which begins them.
    pub(crate) annals: Annals,
    /// While somebody looks: what the four lands do not know, see [`Aside`].
    aside: Option<Box<Aside>>,
}

/// `approximate`: works that only a planet has, and what its people know, stand still
/// while somebody looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Aside {
    crafts: Crafts,
    works: Vec<Work>,
}

/// What left a settlement for others: heads, grams and pence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub heads: i64,
    pub food: i64,
    pub money: i64,
}

/// What a year makes of a settlement.
pub(crate) enum Turn {
    /// Too few are left.
    Fails,
    /// These would go, and could take food enough for lands of these kinds, in the
    /// order of [`Homeland::ALL`].
    Wishes(Wish, [bool; 4]),
}

/// Of all but those who came while it was counted.
fn named(
    home: SettlementId,
    came: &BTreeMap<u32, Who>,
    founded: Option<&Founding>,
    number: u32,
) -> Who {
    let founder = || Some(founded?.people().nth(number as usize)?.who);
    let known = came.get(&number).copied().or_else(founder);
    known.unwrap_or(Who {
        village: home,
        number,
    })
}

/// As [`Settlement::who`], for while its life is changed.
fn names<'a>(
    home: SettlementId,
    came: &'a BTreeMap<u32, Who>,
    founded: Option<&'a Founding>,
) -> impl Fn(&Counts, u32) -> Who + use<'a> {
    move |counts, number| {
        let incomer = counts.incomer(number);
        incomer.unwrap_or_else(|| named(home, came, founded, number))
    }
}

impl Settlement {
    fn new(id: SettlementId, site: SiteId, far: Unwatched) -> Self {
        Self {
            id,
            site,
            founding: EventId(0),
            mother: None,
            founded: None,
            sent_by: None,
            life: Life::Coarse(Box::new(far)),
            over: None,
            numbered: 0,
            came: BTreeMap::new(),
            cited: Vec::new(),
            numbers: BTreeMap::new(),
            annals: Annals::default(),
            aside: None,
        }
    }

    /// The event by which others see that it uses a craft.
    pub(crate) fn shows(&mut self, craft: WorkKind) -> Option<Cited> {
        let works = self.counted()?.works.built.iter();
        let event = works.rev().find(|w| w.kind == craft && w.stands())?.event;
        let beginning = self.beginning();
        self.cite(event).or_else(|| Some(self.number(beginning)))
    }

    /// As it would be counted if nobody looked.
    pub(crate) fn counts(&self) -> Cow<'_, Counts> {
        match &self.life {
            Life::Coarse(far) => Cow::Borrowed(&far.counts),
            Life::Full(sim) => Cow::Owned(Counts::of(sim.world())),
        }
    }

    /// Who somebody is whom this settlement knows by a number.
    pub fn who(&self, number: u32) -> Who {
        let incomer = self.counted().and_then(|c| c.incomer(number));
        incomer.unwrap_or_else(|| named(self.id, &self.came, self.founded.as_deref(), number))
    }

    /// Somebody looks: what was counted is now told by the log of the world.
    fn look(&mut self) -> bool {
        let Life::Coarse(far) = &self.life else {
            return false;
        };
        self.annals.read(&self.life);
        self.numbered = far.counts.numbers_given();
        let mut still = far.as_ref().clone();
        self.aside = still.counts.lay_aside().map(|(crafts, works)| {
            let aside = Aside { crafts, works };
            Box::new(aside)
        });
        let found = still.look_and_find();
        let came = far.counts.incomers();
        let came = came.filter_map(|(n, who)| Some((found.people.get(&n)?.0, who)));
        self.came.extend(came);
        for place in &mut self.cited {
            if let Place::Counts(entry) = *place {
                *place = Place::World(found.events[entry.index()]);
            }
        }
        // Two entries can be one event from now on. Either number finds it.
        let cited = self.cited.iter().copied();
        self.numbers = cited.zip(0..).collect();
        self.life = Life::Full(Box::new(found.sim));
        self.told_anew(&found.events);
        true
    }

    fn look_away(&mut self) -> bool {
        let Life::Full(sim) = &self.life else {
            return false;
        };
        // People are counted by the month: the one begun is lived to its end first.
        if self.ahead() > 0 {
            return false;
        }
        self.annals.read(&self.life);
        let mut far = Unwatched::leave(sim.as_ref().clone());
        far.counts.number_from(self.numbered);
        if let Some(aside) = self.aside.take() {
            far.counts.take_back(aside.crafts, aside.works);
        }
        self.life = Life::Coarse(Box::new(far));
        self.told_anew(&[]);
        true
    }

    /// They go to found `village` in such a land. Where somebody looks, the settlement
    /// is counted for the moment in which they go.
    /// Also returns what tells of it here.
    fn send(
        &mut self,
        mut wish: Wish,
        village: SettlementId,
        land: Homeland,
    ) -> Option<(Founding, Cited)> {
        if let Life::Full(sim) = &mut self.life {
            sim.tell(|world| wish.tell_in(world, village));
        }
        let watched = self.look_away();
        let me = self.id;
        let who = names(me, &self.came, self.founded.as_deref());
        let Life::Coarse(far) = &mut self.life else {
            return None;
        };
        let founding = far.send(wish, me, village, land, &who);
        drop(who);
        if watched {
            self.look();
        }
        let is = |told: &Told| matches!(told, Told::Founders { village: v, .. } if *v == village);
        let told = match &self.life {
            Life::Coarse(far) => far.counts.latest(is),
            Life::Full(sim) => {
                let mut events = sim.world().events.iter().rev();
                let sent = events.find(|e| matches!(&e.kind, EventKind::Counted(t) if is(t)));
                sent.map(|e| e.id)
            }
        };
        Some((founding, self.cite(told?)?))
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

    /// What it comes to at the turn of a year: `None` if it is over.
    pub(crate) fn turn(&self) -> Option<Turn> {
        if self.over.is_some() {
            return None;
        }
        let counts = self.counts();
        if counts.is_failing() {
            return Some(Turn::Fails);
        }
        let wish = counts.who_would_go()?;
        let provided = Homeland::ALL.map(|land| counts.can_provide(&wish, land));
        Some(Turn::Wishes(wish, provided))
    }

    /// Whoever found nobody to marry at home. Nobody comes or goes while somebody looks.
    pub(crate) fn seekers(&self) -> [Vec<Seeker>; 2] {
        match &self.life {
            Life::Coarse(far) if self.over.is_none() => far.counts.seekers(),
            _ => Default::default(),
        }
    }

    pub(crate) fn wed_away(
        &mut self,
        number: u32,
        land: Homeland,
    ) -> Option<(Party, Option<Creed>)> {
        let who = names(self.id, &self.came, self.founded.as_deref());
        match &mut self.life {
            Life::Coarse(far) => far.wed_away(number, land, &who),
            Life::Full(_) => None,
        }
    }

    /// Whether anybody who left is still on the road. Nobody is while somebody looks.
    pub(crate) fn has_travellers(&self) -> bool {
        self.counted().is_some_and(Counts::has_travellers)
    }

    pub(crate) fn travellers(&self) -> Vec<usize> {
        self.counted().map_or(Vec::new(), Counts::travellers)
    }

    /// `None` where nobody can go now.
    pub(crate) fn prospect(&self) -> Option<Prospect> {
        let counts = self.counted().filter(|_| self.over.is_none())?;
        Some(counts.prospect())
    }

    pub(crate) fn come_back(&mut self) {
        if let Life::Coarse(far) = &mut self.life {
            far.counts.come_back();
        }
    }

    /// The one thing here that speaks for coming, if there is one.
    pub(crate) fn why_come(&mut self, draw: Draw) -> Option<Cited> {
        let why = self.counted()?.why_come(draw)?;
        self.cite(why)
    }

    /// Homes that go short now, of a thousand. `None` where nobody lives.
    pub(crate) fn short_permille(&self) -> Option<i64> {
        if self.over.is_some() {
            return None;
        }
        match &self.life {
            Life::Coarse(far) => Some(far.counts.short_permille()),
            Life::Full(sim) => {
                let homes = || sim.world().resident_households();
                let short = homes().filter(|h| h.short.is_some()).count();
                Some((short * 1000 / homes().count().max(1)) as i64)
            }
        }
    }

    /// One of those on the road goes to live in another village. Also returns what tells
    /// of it here.
    pub(crate) fn send_on(
        &mut self,
        band: usize,
        to: (SettlementId, Homeland),
        why: &Reason,
    ) -> Option<(Party, Option<Creed>, Cited)> {
        let who = names(self.id, &self.came, self.founded.as_deref());
        let Life::Coarse(far) = &mut self.life else {
            return None;
        };
        let (party, creed, event) = far.send_on(band, to, why, &who);
        drop(who);
        Some((party, creed, self.cite(event)?))
    }

    pub(crate) fn take_in_band(
        &mut self,
        party: Party,
        creed: Option<&Creed>,
        sent: Cited,
        draw: Draw,
    ) -> Option<Cited> {
        let Life::Coarse(far) = &mut self.life else {
            return None;
        };
        let event = far.counts.take_in_band(party, creed, sent, draw);
        self.cite(event)
    }

    pub(crate) fn wed_here(&mut self, party: Party, creed: Option<&Creed>, number: u32) {
        if let Life::Coarse(far) = &mut self.life {
            far.counts.wed_here(party, creed, number);
        }
    }

    pub(crate) fn tell_weddings(&mut self, went: u16, came: u16) {
        if let Life::Coarse(far) = &mut self.life {
            far.counts.tell_weddings(went, came);
        }
    }

    // ---- loads -------------------------------------------------------------

    pub(crate) fn treasury(&self) -> i64 {
        match &self.life {
            Life::Full(sim) => sim.world().money.balance(Money::Treasury),
            Life::Coarse(far) => far.counts.treasury(),
        }
    }

    /// What it can count on this month, and so what food is worth here.
    pub(crate) fn outlook(&self) -> Outlook {
        match &self.life {
            Life::Full(sim) => economy::outlook_of(sim.world()),
            Life::Coarse(far) => far.counts.outlook(),
        }
    }

    /// Why it buys food. Who has nothing to tell yet has only just come there.
    pub(crate) fn why_buy(&mut self) -> Cited {
        let why = match &self.life {
            Life::Full(sim) => sim.world().why_buy(),
            Life::Coarse(far) => far.counts.why_buy(),
        };
        let beginning = self.beginning();
        self.cite(why).unwrap_or_else(|| self.number(beginning))
    }

    pub(crate) fn sell(&mut self, deal: &Deal, called_by: Cited) -> Option<Cited> {
        let event = match &mut self.life {
            Life::Full(sim) => sim.tell(|world| world.sell_loads(deal, called_by)),
            Life::Coarse(far) => far.counts.sell(deal, called_by),
        };
        self.cite(event)
    }

    pub(crate) fn buy(&mut self, deal: &Deal, sent: Cited) {
        match &mut self.life {
            Life::Full(sim) => sim.tell(|world| world.buy_loads(deal, sent)),
            Life::Coarse(far) => far.counts.buy(deal, sent),
        };
    }

    pub(crate) fn pay_bridge(&mut self, pence: i64) -> Option<Cited> {
        let event = match &mut self.life {
            Life::Full(sim) => sim.tell(|world| world.pay_bridge(pence)),
            Life::Coarse(far) => far.counts.pay_bridge(pence),
        };
        self.cite(event)
    }

    /// Loads that a driver takes along where a cart can go.
    pub(crate) fn carts(&self) -> i64 {
        let counts = self.counted().filter(|c| c.crafts().is_some());
        counts.map_or(1, |c| c.works.gains().carts)
    }

    /// Grams and pence of loads sent, then of those that came, by its own books. `None`
    /// if somebody has looked: then they are in one sum with all else.
    pub(crate) fn loads(&self) -> Option<[i64; 4]> {
        let counts = self.counted().filter(|_| self.seen().is_none())?;
        let l = &counts.loads;
        Some([l.out_g, l.out_pence, l.in_g, l.in_pence])
    }

    // ---- its past ----------------------------------------------------------

    /// As it is, or as it was when somebody last looked.
    fn seen(&self) -> Option<&World> {
        match &self.life {
            Life::Full(sim) => Some(sim.world()),
            Life::Coarse(far) => far.left(),
        }
    }

    pub(crate) fn counted(&self) -> Option<&Counts> {
        match &self.life {
            Life::Full(_) => None,
            Life::Coarse(far) => Some(&far.counts),
        }
    }

    /// `None` while somebody looks.
    pub(crate) fn counted_mut(&mut self) -> Option<&mut Counts> {
        match &mut self.life {
            Life::Full(_) => None,
            Life::Coarse(far) => Some(&mut far.counts),
        }
    }

    /// What it brings to a fair. `None` if nobody comes from there.
    pub(crate) fn stall(&self) -> Option<Stall> {
        let counts = self.counted().filter(|_| self.over.is_none())?;
        Some(counts.stall())
    }

    pub(crate) fn bonds(&self) -> Bonds {
        match &self.life {
            Life::Full(sim) => sim.world().bonds(),
            Life::Coarse(far) => far.bonds,
        }
    }

    pub fn beginning(&self) -> Place {
        match self.seen() {
            Some(_) => Place::World(self.founding),
            None => Place::Counts(self.founding),
        }
    }

    /// The one cause from another settlement, if any.
    pub fn elsewhere(&self, place: Place) -> Option<Cited> {
        let sent = self.sent_by.filter(|_| place == self.beginning());
        sent.or_else(|| self.tale(place)?.elsewhere())
    }

    /// When the last ones left.
    pub fn end(&self) -> Option<Place> {
        let end = |told: &Told| matches!(told, Told::Over { .. });
        let told = self.counted().and_then(|c| c.latest(end));
        told.map(Place::Counts)
    }

    /// Of something in its history, most important first.
    pub fn causes(&self, of: Place) -> Vec<Place> {
        let causes = self.tale(of).map_or(Vec::new(), |tale| tale.causes());
        // The counts say no more of the founding than that it was.
        let first = |c| c == Place::Counts(self.founding);
        let known = |c| if first(c) { self.beginning() } else { c };
        causes.into_iter().map(known).collect()
    }

    /// When it was told, and what. `None` if there is no such thing.
    pub fn tell(&self, place: Place) -> Option<(Tick, String)> {
        let tale = self.tale(place)?;
        let words = match tale {
            Tale::Full(event) => narrate::describe(self.seen()?, event),
            Tale::Coarse(entry) => entry.told.sentence(),
        };
        Some((tale.tick(), words))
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

    // ---- its gods ----------------------------------------------------------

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
        Some(self.number(place))
    }

    fn number(&mut self, place: Place) -> Cited {
        let nth = *self.numbers.entry(place).or_insert_with(|| {
            self.cited.push(place);
            self.cited.len() as u32 - 1
        });
        Cited { home: self.id, nth }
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

    /// Of itself and how it came to be where it is.
    pub fn hash(&self) -> StateHash {
        let who = (self.id, self.site, self.founding, self.mother);
        let since = (
            self.founded.as_deref(),
            self.sent_by,
            self.over,
            self.numbered,
            &self.came,
            &self.cited,
        );
        let mut all = blake3::Hasher::new();
        all.update(&postcard::to_stdvec(&(who, since)).expect("state serialises"));
        if !self.cited.is_empty() {
            all.update(&postcard::to_stdvec(&self.cited).expect("state serialises"));
        }
        if let Some(aside) = &self.aside {
            all.update(&postcard::to_stdvec(aside).expect("state serialises"));
        }
        all.update(&self.life.hash().0);
        StateHash(*all.finalize().as_bytes())
    }
}

/// Pairs for which somebody more is called.
const PAIRS_EACH: usize = 6;

/// Those who do the work, each with room of their own.
pub(crate) type Crew = Vec<Hearths>;

pub(crate) fn crew(threads: usize) -> Crew {
    let mut crew = Vec::new();
    crew.resize_with(threads.max(1), Hearths::default);
    crew
}

/// Each of the crew takes the next that nobody has taken yet until all are done. What
/// came of them is in their order, whoever did it.
pub(crate) fn work_through<T: Send, R: Send>(
    crew: &mut [Hearths],
    all: impl Iterator<Item = T> + Send,
    does: impl Fn(T, &mut Hearths) -> R + Sync,
) -> Vec<R> {
    let waiting = Mutex::new(all.enumerate());
    let next = || {
        let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.next()
    };
    let work = |room: &mut Hearths| {
        let mut done = Vec::new();
        while let Some((n, one)) = next() {
            done.push((n, does(one, room)));
        }
        done
    };
    let Some((me, others)) = crew.split_first_mut() else {
        return Vec::new();
    };
    let mut done = std::thread::scope(|scope| {
        let work = &work;
        let others: Vec<_> = others.iter_mut().map(|r| scope.spawn(|| work(r))).collect();
        let mut done = work(me);
        for other in others {
            match other.join() {
                Ok(theirs) => done.extend(theirs),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });
    done.sort_unstable_by_key(|(n, _)| *n);
    done.into_iter().map(|(_, r)| r).collect()
}

/// People on the way to a place where nobody lives.
pub(crate) struct Settling {
    pub site: SiteId,
    pub land: Homeland,
    pub seed: u64,
    pub locale: Locale,
    pub founding: Arc<Founding>,
    pub sent_by: Cited,
    /// Whether they mean something to each other, as in the village they leave.
    pub bonds: Bonds,
    /// What the place will be called. Empty where nobody keeps annals.
    pub name: String,
    /// What they know and will find there, by the rule of crafts.
    pub crafts: Option<Box<Crafts>>,
    pub luck: u64,
}

impl Settling {
    fn settle(self, id: SettlementId, threads: usize) -> Settlement {
        let by = Arc::clone(&self.founding);
        let mut far =
            Unwatched::founded_by(self.land, self.seed, self.locale, by, self.bonds, threads);
        if self.luck != 0 {
            far.counts.set_luck(self.luck);
        }
        if let Some(crafts) = self.crafts {
            far.counts.begin_crafts(*crafts);
        }
        let now = self.founding.tick;
        let mut new = Settlement {
            mother: Some(self.founding.mother),
            founded: Some(self.founding),
            sent_by: Some(self.sent_by),
            ..Settlement::new(id, self.site, far)
        };
        if !self.name.is_empty() {
            new.begin_annals(self.name, now);
        }
        new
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
    /// Rules on trial that whoever is counted lives by.
    pub(crate) rules: Rules,
}

impl Settlements {
    /// The first ones, on these sites. Nobody looks at any of them yet. Those in the
    /// same kind of land have different luck.
    pub fn found(seed: u64, sites: &[(SiteId, Homeland)]) -> Self {
        Self::found_among(seed, sites, WithGods::Off)
    }

    /// The same, with or without gods who live on what people believe.
    pub fn found_among(seed: u64, sites: &[(SiteId, Homeland)], gods: WithGods) -> Self {
        Self::found_by(seed, sites, gods, 1)
    }

    /// The same on so many threads.
    pub fn found_by(
        seed: u64,
        sites: &[(SiteId, Homeland)],
        gods: WithGods,
        threads: usize,
    ) -> Self {
        let first = |(n, (site, land)): (usize, &(SiteId, Homeland)), _: &mut Hearths| {
            let alike = sites[..n].iter().filter(|(_, other)| other == land);
            let mut far = Unwatched::founded_among(*land, seed + alike.count() as u64, gods);
            if let Some(belief) = far.counts.belief_mut() {
                belief.one_of_many = sites.len() > 1;
            }
            Settlement::new(SettlementId(n as u32), *site, far)
        };
        Self {
            tick: 0,
            all: work_through(&mut crew(threads), sites.iter().enumerate(), first),
            orders: Vec::new(),
            pot: (gods == WithGods::On).then_some([0; 2]),
            rules: Rules::default(),
        }
    }

    /// The first villages of a land where nobody else lives.
    pub(crate) fn first(seed: u64, sites: &[(SiteId, Homeland, Locale)], gods: WithGods) -> Self {
        let first = sites.iter().zip(0..).map(|((site, land, locale), n)| {
            let far = Unwatched::first(*land, seed, *locale, gods);
            Settlement::new(SettlementId(n), *site, far)
        });
        Self {
            tick: 0,
            all: first.collect(),
            orders: Vec::new(),
            pot: (gods == WithGods::On).then_some([0; 2]),
            rules: Rules::default(),
        }
    }

    /// Somebody goes from `mother` to found a village, which gets the next number.
    pub(crate) fn send(
        &mut self,
        mother: SettlementId,
        wish: Wish,
        village: SettlementId,
        land: Homeland,
    ) -> Option<(Founding, Cited)> {
        self.all.get_mut(mother.index())?.send(wish, village, land)
    }

    /// Those who were sent settle down, in the order in which they are given.
    pub(crate) fn settle(&mut self, new: Vec<Settling>, crew: &mut Crew) {
        // Mostly they are so few that some have nothing to do but to help.
        let threads = crew.len() / new.len().max(1);
        let new = self.numbered(new);
        let done = work_through(crew, new, |(id, new), _| new.settle(id, threads));
        self.all.extend(done);
    }

    fn numbered(
        &self,
        new: Vec<Settling>,
    ) -> impl Iterator<Item = (SettlementId, Settling)> + use<> {
        let first = self.all.len() as u32;
        (first..).map(SettlementId).zip(new)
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

    /// The same founding, with or without ties between people everywhere.
    pub fn with_ties(mut self, bonds: Bonds) -> Self {
        for settlement in &mut self.all {
            if let Life::Coarse(far) = &mut settlement.life {
                **far = far.as_ref().clone().with_ties(bonds);
            }
        }
        self
    }

    /// Whether people have ties, which they have everywhere or nowhere.
    pub fn bonds(&self) -> Bonds {
        self.all.first().map_or(Bonds::Off, Settlement::bonds)
    }

    pub fn all(&self) -> &[Settlement] {
        &self.all
    }

    pub fn get(&self, id: SettlementId) -> Option<&Settlement> {
        self.all.get(id.index())
    }

    pub fn has_gods(&self) -> bool {
        self.pot.is_some()
    }

    pub fn orders(&self) -> &[LoggedOrder] {
        &self.orders
    }

    pub fn tick(&self) -> Tick {
        self.tick
    }

    /// `false`, and nothing is logged, for an order that has no effect: to look where
    /// somebody looks already or nobody lives, to look away within a month, or to use a
    /// power that a counted village does not feel or that costs more than there is.
    pub fn apply(&mut self, order: Order) -> bool {
        let (Order::Look(id) | Order::LookAway(id) | Order::Give(id, _)) = order;
        if let Order::Give(id, command) = order {
            self.lend(God::You, id, price(&command.bounded()));
        }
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
            (Order::Give(_, command), Life::Coarse(far)) => {
                settlement.over.is_none() && far.counts.act(God::You, command, &[])
            }
        };
        if !done {
            return false;
        }
        let tick = self.tick + settlement.ahead();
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
            let lived_in = |s: &&Settlement| s.over.is_none();
            if self.all.iter().filter(lived_in).all(|s| s.is_empty_of(god)) {
                let living = self.all.iter_mut().filter(|s| s.over.is_none());
                living.for_each(|s| s.forget(god));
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
            let Some(village) = self.get(home).filter(|s| s.tale(place).is_some()) else {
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
                let here = village.causes(place).into_iter().rev().map(|c| (home, c));
                let far = village.elsewhere(place).and_then(find);
                stack.extend(here.chain(far).map(|c| (c, depth + 1)));
            }
        }
        steps
    }

    /// Let so many months pass, on so many threads. Each takes the next settlement
    /// that nobody has lived yet, and has its own room to work in.
    pub fn advance_months(&mut self, months: u32, threads: usize) {
        let mut crew = crew(threads);
        if self.pot.is_none() {
            self.pass(months, &mut crew, Vec::new(), |_| ());
        } else {
            for _ in 0..months {
                self.pass(1, &mut crew, Vec::new(), |_| ());
                self.gods_look_round();
            }
        }
        self.tick += Tick::from(months) * MONTH;
    }

    /// The same for a month, in which those who were sent settle down first. Returns
    /// what is to be `seen` at its end of each where anybody lives, by number.
    pub(crate) fn advance_and_see<R: Send>(
        &mut self,
        crew: &mut Crew,
        new: Vec<Settling>,
        seen: impl Fn(&Settlement) -> R + Sync,
    ) -> Vec<Option<R>> {
        self.tick += MONTH;
        let seen = |s: &Settlement| s.over.is_none().then(|| seen(s));
        if self.pot.is_none() {
            return self.pass(1, crew, new, seen);
        }
        self.pass(1, crew, new, |_| ());
        self.gods_look_round();
        self.see(crew, seen)
    }

    fn pass<R: Send>(
        &mut self,
        months: u32,
        crew: &mut Crew,
        new: Vec<Settling>,
        seen: impl Fn(&Settlement) -> R + Sync,
    ) -> Vec<R> {
        enum Task<'a> {
            Settle(SettlementId, Settling),
            Live(&'a mut Settlement),
        }
        let rules = self.rules;
        let live = |s: &mut Settlement, room: &mut Hearths| {
            if s.over.is_none() {
                if let Life::Coarse(far) = &mut s.life {
                    far.counts.rules = rules;
                }
                s.life.pass(months, room);
            }
            seen(s)
        };
        // A new land takes longer than the month of any, so they come first.
        let new = self.numbered(new).map(|(id, new)| Task::Settle(id, new));
        let tasks = new.chain(self.all.iter_mut().map(Task::Live));
        let done = work_through(crew, tasks, |task, room| match task {
            Task::Settle(id, new) => {
                let mut settlement = new.settle(id, 1);
                let seen = live(&mut settlement, room);
                (Some(settlement), seen)
            }
            Task::Live(settlement) => (None, live(settlement, room)),
        });
        let (mut all, mut last) = (Vec::with_capacity(done.len()), Vec::new());
        for (settled, seen) in done {
            if let Some(settlement) = settled {
                self.all.push(settlement);
                last.push(seen);
            } else {
                all.push(seen);
            }
        }
        all.append(&mut last);
        all
    }

    /// Something that each does by itself, with what is there for it, by number.
    pub(crate) fn each<T: Send>(
        &mut self,
        crew: &mut Crew,
        with: Vec<T>,
        does: impl Fn(&mut Settlement, T) + Sync,
    ) {
        let all = self.all.iter_mut().zip(with);
        work_through(crew, all, |(s, with), _| does(s, with));
    }

    /// Something between two at a time, in the order in which the pairs are given as far
    /// as anybody can tell: whoever is in several pairs takes part in one after the
    /// other, and pairs that have nobody in common do not know of each other. Returns
    /// what came of each; of one village with itself nothing does.
    pub(crate) fn pairwise<R: Send>(
        &mut self,
        crew: &mut Crew,
        pairs: Vec<(SettlementId, SettlementId)>,
        does: impl Fn(usize, &mut Settlement, &mut Settlement) -> R + Sync,
    ) -> Vec<Option<R>> {
        // By village the first round in which it is free.
        let mut free = vec![0; self.all.len()];
        let mut rounds: Vec<Vec<usize>> = Vec::new();
        for (n, (a, b)) in pairs.iter().enumerate() {
            let round = free[a.index()].max(free[b.index()]);
            (free[a.index()], free[b.index()]) = (round + 1, round + 1);
            if round == rounds.len() {
                rounds.push(Vec::new());
            }
            rounds[round].push(n);
        }
        let mut done: Vec<Option<R>> = Vec::new();
        done.resize_with(pairs.len(), || None);
        for round in rounds {
            let mut all: Vec<_> = self.all.iter_mut().map(Some).collect();
            let tasks = round.iter().filter_map(|n| {
                let (a, b) = pairs[*n];
                Some((*n, all[a.index()].take()?, all[b.index()].take()?))
            });
            let tasks: Vec<_> = tasks.collect();
            // For a few it is not worth calling the others.
            let hands = (tasks.len() / PAIRS_EACH).clamp(1, crew.len());
            let came = work_through(&mut crew[..hands], tasks.into_iter(), |(n, a, b), _| {
                (n, does(n, a, b))
            });
            for (n, came) in came {
                done[n] = Some(came);
            }
        }
        done
    }

    /// Look at each, by number.
    pub(crate) fn see<R: Send>(
        &self,
        crew: &mut Crew,
        seen: impl Fn(&Settlement) -> R + Sync,
    ) -> Vec<R> {
        work_through(crew, self.all.iter(), |s, _| seen(s))
    }

    /// What these orders made of settlements just founded, at the end of the month of
    /// `until`.
    pub fn replay(mut self, orders: &[LoggedOrder], until: Tick, threads: usize) -> Self {
        for logged in orders {
            self.advance_to(logged.tick, threads);
            self.run_to(logged);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_is_in_several_pairs_takes_part_in_one_after_the_other() {
        let sites = [0, 1, 2, 3, 4, 5].map(|n| (SiteId(n), Homeland::Valley));
        let pairs: Vec<_> = (0..90u32)
            .map(|n| (n * n % 6, (n * n + 1 + n % 5) % 6))
            .map(|(a, b)| (SettlementId(a), SettlementId(b)))
            .collect();
        for threads in [1, 4] {
            let mut world = Settlements::found_by(1, &sites, WithGods::Off, threads);
            let met = Mutex::new(vec![Vec::new(); sites.len()]);
            let came = world.pairwise(&mut crew(threads), pairs.clone(), |n, a, b| {
                assert_eq!((a.id, b.id), pairs[n]);
                let mut met = met.lock().unwrap_or_else(PoisonError::into_inner);
                met[a.id.index()].push(n);
                met[b.id.index()].push(n);
                n
            });
            assert!(came.into_iter().eq((0..pairs.len()).map(Some)));
            let met = met.into_inner().unwrap_or_else(PoisonError::into_inner);
            assert!(met.iter().all(|in_turn| in_turn.is_sorted()));
        }
    }
}
