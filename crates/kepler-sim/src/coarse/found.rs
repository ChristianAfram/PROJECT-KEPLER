//! How a village founds another, and how one comes to an end.
//!
//! Once a year, when the harvest is in and nothing is sown, a village has people who
//! would rather live elsewhere, or it has none: [`Counts::wish`] reads that from what
//! it lived through and from who has no plot, no work or not enough to eat. No dice are
//! thrown for it. If a place is known and there is food for the way to the first
//! harvest, they go ([`Unwatched::send`]), each with a fair share of what all own in
//! common, and [`Founding`] is what the two villages both have in their books. Kin who
//! had left alone, hungry or without work, come back to go with them.
//!
//! `approximate`: they arrive on the day they leave. Tools are bought with their
//! money and not counted afterwards. Beasts are entered by weight, and only where the
//! land keeps herds.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::belief::Creed;
use super::kin::{Elders, WED_FROM};
use super::log::{MAX_CAUSES, Told};
use super::look::{Unwatched, given_name, surname_drawn};
use super::numbers::{demography as d, migration as m};
use super::{Counts, Gone, Home, NOBODY, Soul, UNSEEN};
use crate::clock::{MONTH, Tick, YEAR};
use crate::customs::{Custom, Customs, Form, Lesson, Memory, Tradition};
use crate::events::{EventKind, FoodSource};
use crate::homeland::Homeland;
use crate::ids::{EventId, PersonId, SettlementId, Who};
use crate::ledger::{Food, Money};
use crate::locale::Locale;
use crate::people::{Activity, Occupation, Person, Place, Sex, Status};
use crate::systems::livings::full_stock;
use crate::world::{BASE_PRICE, Land, StoreBand, World};

/// Fewer cannot clear, sow and build, and find nobody to marry.
const LEAST_FOUNDERS: usize = 50;
/// At most one in so many goes at once.
const ONE_IN: usize = 3;
/// So many must stay behind. As long as all know each other by name, they settle a
/// quarrel, and make room for the young.
const LEAST_LEFT: usize = 150;
/// Years looked back on, and in how many of them it must have been bad.
const YEARS_BACK: Tick = 3 * YEAR;
const BAD_YEARS: usize = 2;
/// Hands without which a village cannot go on.
const LEAST_HANDS: usize = 5;
/// An axe, a hoe and a share in a plough, pence.
const TOOLS_PENCE: i64 = 900;
/// A village's money that may go for beasts from beyond the land, percent.
const BEASTS_PERCENT: i64 = 30;
/// Days for which there must be food where something is caught, picked or
/// slaughtered all year, and where only the harvest ends the wait. Whoever flees
/// from hunger or a quarrel dares it with less.
const DAYS_STEADY: i64 = 120;
const DARING_PERCENT: i64 = 50;

/// Why people leave a village to found another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Why {
    /// Year after year the village could not feed them.
    Hunger,
    /// A custom changed, and they would rather live by the old one.
    Quarrel,
    /// No plot for a house was left for those who came of age.
    NoPlot,
    /// The land has no work for more hands.
    NoWork,
    /// Somebody knows of a better place than their own.
    BetterPlace,
}

impl Why {
    pub const ALL: [Self; 5] = [
        Self::Hunger,
        Self::Quarrel,
        Self::NoPlot,
        Self::NoWork,
        Self::BetterPlace,
    ];

    /// To follow "they left".
    pub fn because(self) -> &'static str {
        match self {
            Self::Hunger => "because the village could not feed them year after year",
            Self::Quarrel => "in a quarrel over a new custom",
            Self::NoPlot => "because no plot for a house was left",
            Self::NoWork => "because the land had no work for them",
            Self::BetterPlace => "for a better place that somebody knew of",
        }
    }
}

/// People who would go if there were a place for them.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub why: Why,
    because: Vec<EventId>,
    /// What must be told before, because no entry says it yet.
    first: Option<Told>,
    /// Whether a full world has told already that they go.
    told: bool,
    /// Young couples that wait for a house, by home and place in it: his, hers.
    pairs: Vec<[(usize, usize); 2]>,
    /// The younger families under a roof that is not theirs, by home and places in it.
    families: Vec<(usize, Vec<usize>)>,
    homes: Vec<usize>,
    /// Those who had left already.
    away: Vec<usize>,
    pub heads: usize,
}

/// One of those who founded a village.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Founder {
    pub who: Who,
    pub given: String,
    pub surname: String,
    pub sex: Sex,
    /// Month of birth.
    pub born: i32,
    pub trade: Occupation,
    pub mother: Option<Who>,
    pub father: Option<Who>,
    family: u8,
    pub wed: bool,
    hunger: i16,
    health: i16,
}

/// Those who go under one roof, and what is theirs alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Party {
    pub people: Vec<Founder>,
    /// Grams, pence.
    pub food: i64,
    pub money: i64,
    /// Whose children and grandchildren they are, for as long as it takes to get there.
    #[serde(skip)]
    pub(crate) elders: Vec<Elders>,
}

/// What left one village and founded another: the same in the books of both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Founding {
    pub mother: SettlementId,
    pub tick: Tick,
    pub why: Why,
    pub homes: Vec<Party>,
    /// From the common store, seed included, grams.
    pub store_g: i64,
    /// From the treasury, what the tools and beasts cost already taken off.
    pub treasury: i64,
    /// Sets of tools.
    pub tools: u32,
    /// Live weight as food, grams: of the mother's herd, and bought beyond the land.
    pub beasts: i64,
    pub beasts_bought: i64,
    /// Bought with the money of the village, pence.
    pub paid: i64,
    /// In the order of `CustomKind::ALL`.
    pub customs: [Form; 6],
    /// Where there are gods: what they hold of them.
    pub creed: Option<Creed>,
}

impl Founding {
    /// Of all people in a row.
    pub(crate) fn take_elders(&mut self) -> Vec<Elders> {
        let homes = self.homes.iter_mut();
        homes.flat_map(|h| std::mem::take(&mut h.elders)).collect()
    }

    /// In the order of their numbers in the new village.
    pub fn people(&self) -> impl Iterator<Item = &Founder> {
        self.homes.iter().flat_map(|h| &h.people)
    }

    /// Store and pantries.
    pub fn food(&self) -> i64 {
        self.store_g + self.homes.iter().map(|h| h.food).sum::<i64>()
    }

    /// Treasury and purses.
    pub fn money(&self) -> i64 {
        self.treasury + self.homes.iter().map(|h| h.money).sum::<i64>()
    }

    /// The village on its first day.
    pub(super) fn world(
        &self,
        seed: u64,
        (homeland, land): (Homeland, Land),
        locale: Option<Locale>,
    ) -> World {
        let founding = EventId(0);
        let mut world =
            World::untouched(seed, (homeland, land), locale, Tradition::Living, self.tick);
        for (custom, form) in world.customs.held.iter_mut().zip(self.customs) {
            (custom.form, custom.since) = (form, self.tick);
        }
        let numbers: BTreeMap<Who, PersonId> = self
            .people()
            .enumerate()
            .map(|(n, f)| (f.who, PersonId(n as u32)))
            .collect();
        for (plot, party) in self.homes.iter().enumerate() {
            let head = party.people.iter().find(|p| p.trade != Occupation::Child);
            let surname = head.map_or(String::new(), |p| p.surname.clone());
            let home = world.found_household(surname, Some(plot as u32), founding);
            let first = world.people.len();
            for founder in &party.people {
                let local = |who: Option<Who>| who.and_then(|w| numbers.get(&w).copied());
                let spouse = party.people.iter().position(|o| {
                    founder.wed && o.wed && o.family == founder.family && o.who != founder.who
                });
                world.enrol(Person {
                    id: PersonId(world.people.len() as u32),
                    given: founder.given.clone(),
                    surname: founder.surname.clone(),
                    sex: founder.sex,
                    born: Tick::from(founder.born) * MONTH,
                    mother: local(founder.mother),
                    father: local(founder.father),
                    partner: spouse.map(|n| PersonId((first + n) as u32)),
                    household: home,
                    occupation: founder.trade,
                    status: Status::Resident,
                    hunger: founder.hunger.into(),
                    health: founder.health.into(),
                    place: Place::Home,
                    activity: Activity::Sleeping,
                    origin: founding,
                    married: None,
                    hungry: None,
                    weak: None,
                });
            }
            let (purse, pantry) = (Money::Purse(home), Food::Pantry(home));
            world.money.transfer(Money::Founding, purse, party.money);
            world.food.transfer(Food::Founding, pantry, party.food);
        }
        let (money, food) = (&mut world.money, &mut world.food);
        money.transfer(Money::Founding, Money::Treasury, self.treasury);
        food.transfer(Food::Founding, Food::Granary, self.store_g);
        let livings = homeland.profile().livings.iter();
        for (living, stock) in livings.zip(&mut world.livings.stocks) {
            if living.source == FoodSource::Herd {
                stock.grams = (self.beasts + self.beasts_bought) as f64;
            }
        }
        world.census.founders = world.people.len() as i64;
        if let Some(creed) = &self.creed {
            world.gods_follow(creed);
        }
        world
    }
}

// ---- who would go ----------------------------------------------------------

impl Counts {
    /// At the turn of the year: who would go, and why. `None` while all have a place.
    pub fn who_would_go(&self) -> Option<Wish> {
        let heads = self.heads() as usize;
        let most = (heads / ONE_IN).min(heads.saturating_sub(LEAST_LEFT));
        let grown = |g: &&usize| {
            let mut souls = self.away[**g].souls.iter();
            souls.any(|s| s.age(self.months()) >= m::ADULT_AGE)
                && self.away[**g]
                    .souls
                    .iter()
                    .all(|s| s.may_settle(self.months()))
        };
        let away: Vec<usize> = (0..self.away.len()).collect();
        let away: Vec<usize> = away.iter().filter(grown).copied().collect();
        let of_them: usize = away.iter().map(|g| self.away[*g].souls.len()).sum();
        if most + of_them < LEAST_FOUNDERS {
            return None;
        }
        Why::ALL.into_iter().find_map(|why| {
            let (because, first) = self.grounds(why)?;
            let mut wish = Wish {
                why,
                because,
                first,
                told: false,
                pairs: Vec::new(),
                families: Vec::new(),
                homes: Vec::new(),
                away: away.clone(),
                heads: 0,
            };
            self.muster(&mut wish, most);
            wish.heads += of_them;
            (wish.heads >= LEAST_FOUNDERS).then_some(wish)
        })
    }

    /// What in the history speaks for it, latest first, and what it amounts to if
    /// that is still to be told.
    fn grounds(&self, why: Why) -> Option<(Vec<EventId>, Option<Told>)> {
        let lately = |lessons: &[Lesson]| {
            let lived = remembered(&self.customs, lessons, self.tick);
            let mut years: Vec<Tick> = lived.iter().map(|m| (m.tick - 1) / YEAR).collect();
            years.dedup();
            (years.len() >= BAD_YEARS).then(|| lived.iter().map(|m| m.event).collect())
        };
        match why {
            Why::Hunger | Why::NoWork => Some((lately(lessons_of(why))?, None)),
            Why::Quarrel => Some((vec![new_customs(&self.customs, self.tick).max()?], None)),
            Why::NoPlot => {
                if self.free_plots() > 0 {
                    return None;
                }
                let homes = self.homes.len() as u32;
                Some((vec![self.last_born()], Some(Told::NoPlotLeft { homes })))
            }
            Why::BetterPlace => {
                let content = self.market.band == StoreBand::Ample && self.idle_land() < 0.25;
                content.then(|| (vec![self.market.haul], None))
            }
        }
    }

    pub(super) fn free_plots(&self) -> usize {
        let taken = self.homes.len() + self.works.burnt.len();
        (self.land.home_plots as usize).saturating_sub(taken)
    }

    /// The last year in which children were born, or whatever began it all.
    fn last_born(&self) -> EventId {
        self.latest(|told| matches!(told, Told::Born { .. }))
            .unwrap_or(self.origin)
    }

    pub(crate) fn latest(&self, is: impl Fn(&Told) -> bool) -> Option<EventId> {
        let entries = self.log.entries();
        let at = entries.iter().rposition(|e| is(&e.told))?;
        Some(EventId(at as u32))
    }

    /// Whom it concerns, the hardest pressed first, until `most` would go.
    fn muster(&self, wish: &mut Wish, most: usize) {
        let now = self.months();
        let mut parted = vec![false; self.homes.len()];
        if matches!(wish.why, Why::NoPlot | Why::NoWork | Why::BetterPlace) {
            for pair in self.waiting_pairs() {
                let movers = pair.map(|(h, n)| self.homes[h].movers(n).len());
                let heads: usize = movers.iter().sum();
                if wish.heads + heads <= most {
                    wish.heads += heads;
                    pair.iter().for_each(|(h, _)| parted[*h] = true);
                    wish.pairs.push(pair);
                }
            }
            for (h, home) in self.homes.iter().enumerate() {
                let Some(family) = home.younger_family().filter(|_| !parted[h]) else {
                    continue;
                };
                let fit = |n: &usize| !home.souls[*n].weak && home.souls[*n].may_settle(now);
                let fit = family.iter().all(fit);
                if fit && home.may_travel(&family, now) && wish.heads + family.len() <= most {
                    wish.heads += family.len();
                    parted[h] = true;
                    wish.families.push((h, family));
                }
            }
        }
        let mut homes: Vec<usize> = (0..self.homes.len())
            .filter(|h| {
                let home = &self.homes[*h];
                let all: Vec<usize> = (0..home.souls.len()).collect();
                !parted[*h]
                    && home.souls.iter().all(|s| !s.weak && s.may_settle(now))
                    && home.works()
                    && home.may_travel(&all, now)
                    && self.is_driven(home, wish.why)
            })
            .collect();
        // The poorest have least to lose.
        homes.sort_by_key(|h| {
            let home = &self.homes[*h];
            let owns = home.purse + home.pantry * self.market.price / 1000;
            (owns / home.souls.len() as i64, *h)
        });
        for h in homes {
            let heads = self.homes[h].souls.len();
            if wish.heads + heads <= most {
                wish.heads += heads;
                wish.homes.push(h);
            }
        }
    }

    /// Whether what is behind the wish touches this home.
    fn is_driven(&self, home: &Home, why: Why) -> bool {
        let days = |grams: i64| grams / home.need.max(1);
        let month = 30 * home.need * self.market.price / 1000;
        match why {
            // Cannot pay for food until the next harvest.
            Why::Hunger => home.short || days(home.pantry) < 30 && home.purse < 2 * month,
            Why::NoWork => home.workless || home.purse < month,
            Why::Quarrel => {
                let mut held = self.customs.held.iter();
                held.any(|c| is_new(c, self.tick) && minds(home, c.form, month))
            }
            // The young who have no house of their own go, not those who have one.
            Why::NoPlot => false,
            Why::BetterPlace => home.purse < 2 * month,
        }
    }

    /// Men and women old enough to marry whom no house waits for, the eldest first.
    fn waiting_pairs(&self) -> Vec<[(usize, usize); 2]> {
        let now = self.months();
        let single = |sex: Sex| {
            let mut all: Vec<(i32, usize, usize)> = Vec::new();
            for (h, home) in self.homes.iter().enumerate() {
                for (n, soul) in home.souls.iter().enumerate() {
                    let age = soul.age(now);
                    let free = !soul.wed && !soul.weak && soul.sex == sex;
                    if free && (WED_FROM..=m::LONE_LEAVER_MAX_AGE).contains(&age) {
                        all.push((soul.born, h, n));
                    }
                }
            }
            all.sort_unstable();
            all
        };
        let mut women = single(Sex::Female);
        let mut pairs: Vec<[(usize, usize); 2]> = Vec::new();
        for (born, h, n) in single(Sex::Male) {
            // One a home: whom the first leaves behind is not thought of twice.
            let taken = |home: usize| pairs.iter().flatten().any(|(other, _)| *other == home);
            let suits = |(b, home, her): &(i32, usize, usize)| {
                *home != h
                    && !taken(*home)
                    && (b - born).abs() <= 12 * d::MARRIAGE_AGE_GAP
                    && !self.are_kin([(h, n), (*home, *her)])
            };
            if taken(h) || !self.homes[h].may_travel(&self.homes[h].movers(n), now) {
                continue;
            }
            let Some(at) = women.iter().position(suits) else {
                continue;
            };
            let (_, other, her) = women.remove(at);
            if self.homes[other].may_travel(&self.homes[other].movers(her), now) {
                pairs.push([(h, n), (other, her)]);
            }
        }
        pairs
    }

    /// Days for which those who go would have food, all sharing alike.
    fn days_in_hand(&self, wish: &Wish) -> i64 {
        let back = wish.away.iter().map(|g| self.away[*g].souls.len() as i64);
        let (heads, back) = (self.heads().max(1), back.sum::<i64>());
        self.food_here() / self.need.max(1) * heads / (heads + back)
    }

    /// Whether what they could take feeds them there until the land does.
    pub fn can_provide(&self, wish: &Wish, land: Homeland) -> bool {
        let profile = land.profile();
        let steady = profile.livings.iter().any(|l| l.months == (1, 12));
        let wait = if steady {
            DAYS_STEADY
        } else {
            profile.haul.expected
        };
        let needed = match wish.why {
            Why::Hunger | Why::Quarrel => wait * DARING_PERCENT / 100,
            _ => wait,
        };
        self.days_in_hand(wish) >= needed
    }
}

/// What teaches people that a village cannot keep them all.
fn lessons_of(why: Why) -> &'static [Lesson] {
    match why {
        Why::Hunger => &[Lesson::HungerKilled, Lesson::LeftHungry],
        Why::NoWork => &[Lesson::LeftWorkless],
        Why::Quarrel | Why::NoPlot | Why::BetterPlace => &[],
    }
}

/// Of the last years, latest first.
fn remembered<'a>(customs: &'a Customs, of: &[Lesson], now: Tick) -> Vec<&'a Memory> {
    let memories = customs.memories.iter().rev();
    let lately = memories.filter(|m| now - m.tick < YEARS_BACK);
    lately.filter(|m| of.contains(&m.lesson)).collect()
}

/// Whether it became the custom in the year that ends, and not at the founding.
fn is_new(custom: &Custom, now: Tick) -> bool {
    now - custom.since < YEAR && custom.event != EventId(0)
}

fn new_customs(customs: &Customs, now: Tick) -> impl Iterator<Item = EventId> {
    let new = customs.held.iter().filter(move |c| is_new(c, now));
    new.map(|c| c.event)
}

impl Wish {
    /// Where somebody looks, the full world says why they go.
    pub(crate) fn tell_in(&mut self, world: &mut World, village: SettlementId) {
        let now = world.tick;
        let latest = |is: &dyn Fn(&EventKind) -> bool| {
            let mut events = world.events.iter().rev();
            events.find(|e| is(&e.kind)).map(|e| e.id)
        };
        let mut because: Vec<EventId> = match self.why {
            Why::Hunger | Why::NoWork => {
                let lived = remembered(&world.customs, lessons_of(self.why), now);
                lived.iter().map(|m| m.event).collect()
            }
            Why::Quarrel => new_customs(&world.customs, now).max().into_iter().collect(),
            Why::NoPlot => latest(&|k| matches!(k, EventKind::Born))
                .into_iter()
                .collect(),
            Why::BetterPlace => {
                let haul = |k: &EventKind| {
                    matches!(k, EventKind::HarvestDone { .. } | EventKind::FoodWon { .. })
                };
                latest(&haul).into_iter().collect()
            }
        };
        because.truncate(MAX_CAUSES);
        if because.is_empty() {
            because.push(EventId(0));
        }
        let mut tell = |told: Told, because: &[EventId]| {
            let kind = EventKind::Counted(told);
            world.events.push(now, kind, because, &[], None, true)
        };
        if let Some(told) = self.first.take() {
            because = vec![tell(told, &because)];
        }
        tell(self.goodbye(village), &because);
        self.told = true;
    }

    fn goodbye(&self, village: SettlementId) -> Told {
        Told::Founders {
            village,
            heads: self.heads as u16,
            why: self.why,
        }
    }
}

impl Home {
    /// Of two or more couples under this roof, the one that married last with its
    /// children: the house will not be theirs.
    fn younger_family(&self) -> Option<Vec<usize>> {
        let wed = |s: &&Soul| s.wed && s.family != 0;
        let mut elder = self.souls.iter().filter(wed).map(|s| (s.born, s.family));
        let first = elder.clone().min()?;
        let (_, last) = elder.by_ref().filter(|(_, f)| *f != first.1).max()?;
        let of_it = |n: &usize| {
            let soul = &self.souls[*n];
            soul.family == last && (soul.wed || soul.trade == Occupation::Child)
        };
        Some((0..self.souls.len()).filter(of_it).collect())
    }
}

/// Whether a home is worse off since this became the custom.
fn minds(home: &Home, form: Form, month: i64) -> bool {
    let young = || {
        let mut souls = home.souls.iter();
        souls.any(|s| !s.wed && s.trade.works())
    };
    match form {
        // Those who have give more to those who have not.
        Form::ByHead | Form::PoorHelped => home.purse > 4 * month,
        Form::ByPurse | Form::HandsFirst => home.purse < month,
        // The young stay under a roof that is not theirs, or must leave it.
        Form::UnderOneRoof | Form::GreatHouse => young(),
        Form::OwnHearth => home.souls.len() > 6,
        // Whose kin could not come any more, or who has to share with strangers.
        Form::KinOnly => home.souls.len() < 3,
        Form::Welcome | Form::SentFor => home.purse < month,
        // Nobody leaves home over these.
        _ => false,
    }
}

// ---- they go ---------------------------------------------------------------

impl Unwatched {
    /// They go to found `village`, in a land of this kind. `me` is this village, and
    /// `who` tells who somebody is whom it has under a number.
    pub(crate) fn send(
        &mut self,
        wish: Wish,
        me: SettlementId,
        village: SettlementId,
        land: Homeland,
        who: &dyn Fn(&Counts, u32) -> Who,
    ) -> Founding {
        let names = self.names_of(&wish.souls(&self.counts));
        let goodbye = wish.goodbye(village);
        let counts = &mut self.counts;
        let mut because = wish.because;
        if let Some(told) = wish.first {
            because = vec![counts.tell(told, &because)];
        }
        let mut back: Vec<Home> = Vec::with_capacity(wish.away.len());
        for g in wish.away.iter().rev() {
            let Gone {
                house,
                mut souls,
                purse,
                ..
            } = counts.away.remove(*g);
            for soul in &mut souls {
                soul.come_home();
            }
            counts.census.returned += souls.len() as i64;
            back.push(Home {
                house,
                souls,
                purse,
                ..Home::default()
            });
        }
        let returned: i64 = back.iter().map(|h| h.souls.len() as i64).sum();
        let heads = counts.heads() + returned;
        let first_new = counts.homes.len();
        for [his, hers] in &wish.pairs {
            counts.marry(*his, *hers, None);
        }
        counts.year.wed += wish.pairs.len() as u16;
        for (h, family) in &wish.families {
            let party = counts.homes[*h].split(family);
            counts.homes.push(party);
        }
        counts.homes.extend(back);
        let going = wish
            .homes
            .iter()
            .copied()
            .chain(first_new..counts.homes.len());
        let going: Vec<usize> = going.collect();

        let mut homes = Vec::with_capacity(going.len());
        let (mut gone, mut hands) = (0i64, 0usize);
        for h in going {
            let home = std::mem::take(&mut counts.homes[h]);
            counts.fates.end(home.house, counts.tick);
            gone += home.souls.len() as i64;
            let mut people = Vec::with_capacity(home.souls.len());
            let elders = home.souls.iter().map(|s| counts.elders(s, who)).collect();
            for soul in &home.souls {
                if soul.id < UNSEEN {
                    counts.fates.moved.push((soul.id, counts.tick, land));
                }
                let mut founder = Founder::of(soul, &names, &|n| who(counts, n));
                if founder.trade.works() {
                    founder.trade = trade_in(land, founder.trade, hands);
                    hands += 1;
                }
                people.push(founder);
            }
            let (food, money) = (home.pantry, home.purse);
            homes.push(Party {
                people,
                elders,
                food,
                money,
            });
        }

        let store_g = counts.market.store_g * gone / heads;
        let mut treasury = counts.market.treasury * gone / heads;
        counts.market.store_g -= store_g;
        counts.market.treasury -= treasury;
        let tools = (treasury / TOOLS_PENCE).min(hands as i64);
        let mut paid = tools * TOOLS_PENCE;
        let beasts = if keeps_herds(land) {
            counts.give_beasts(gone, heads)
        } else {
            0
        };
        let mut beasts_bought = 0;
        let mut herds = land.profile().livings.iter();
        if let Some(living) = herds.find(|l| l.source == FoodSource::Herd) {
            // As many for each as the first villages of such a land began with.
            let firsts = land.profile().founding.households as i64 * 4;
            let wanted =
                full_stock(living, &counts.land, counts.locale.as_ref()) as i64 * gone / firsts;
            let purse = (treasury - paid) * BEASTS_PERCENT / 100;
            beasts_bought = (wanted - beasts).clamp(0, purse.max(0) * 1000 / BASE_PRICE);
            paid += beasts_bought * BASE_PRICE / 1000;
        }
        treasury -= paid;

        let founding = Founding {
            mother: me,
            tick: counts.tick,
            why: wish.why,
            homes,
            store_g,
            treasury,
            tools: tools as u32,
            beasts,
            beasts_bought,
            paid,
            customs: counts.customs.forms(),
            creed: counts.creed(),
        };
        counts.food.founders += founding.food();
        counts.money.founders += founding.money();
        counts.money.spent += paid;
        counts.census.founders += gone;
        counts.moves.gone(gone - returned);
        assert_eq!(gone, wish.heads as i64, "whoever wished to go went");
        if !wish.told {
            counts.tell(goodbye, &because);
        }
        counts.homes.retain(|h| !h.souls.is_empty());
        counts.recount(true);
        founding
    }

    /// Given name and surname of these, by number.
    pub(super) fn names_of(&self, souls: &[&Soul]) -> BTreeMap<u32, (String, String)> {
        let counts = &self.counts;
        let known = |number: u32| {
            let gone = counts.away.iter().chain(&counts.fates.lost);
            let away = gone.flat_map(|g| &g.souls);
            let here = counts.homes.iter().flat_map(|h| &h.souls);
            here.chain(away).find(|s| s.id == number)
        };
        // Making the first day again takes a while, so only if nothing else tells.
        let mut before = None;
        let mut on_record = |id: u32| {
            if let Some(incomer) = counts.incomers.get(&id) {
                return Some((incomer.given.clone(), incomer.surname.clone()));
            }
            if id >= UNSEEN {
                return None;
            }
            let founder = self.founding().and_then(|f| f.people().nth(id as usize));
            if let Some(founder) = founder {
                return Some((founder.given.clone(), founder.surname.clone()));
            }
            let world = before.get_or_insert_with(|| self.before());
            let person = world.people.get(id as usize)?;
            Some((person.given.clone(), person.surname.clone()))
        };
        let mut names = BTreeMap::new();
        for soul in souls {
            if let Some(name) = on_record(soul.id) {
                names.insert(soul.id, name);
                continue;
            }
            let mut elder = *soul;
            let surname = loop {
                let from = elder.elder();
                if let Some((_, surname)) = on_record(from) {
                    break surname;
                }
                match known(from) {
                    Some(parent) if parent.id != elder.id => elder = parent,
                    _ => break surname_drawn(counts, from),
                }
            };
            names.insert(soul.id, (given_name(counts, soul), surname));
        }
        names
    }
}

impl Wish {
    fn souls<'a>(&self, counts: &'a Counts) -> Vec<&'a Soul> {
        let mut souls: Vec<&Soul> = Vec::with_capacity(self.heads);
        for h in &self.homes {
            souls.extend(&counts.homes[*h].souls);
        }
        let pairs = self.pairs.iter().flatten();
        let movers = pairs.map(|(h, n)| (*h, counts.homes[*h].movers(*n)));
        for g in &self.away {
            souls.extend(&counts.away[*g].souls);
        }
        for (h, who) in movers.chain(self.families.iter().cloned()) {
            souls.extend(who.into_iter().map(|n| &counts.homes[h].souls[n]));
        }
        souls
    }
}

impl Founder {
    pub(super) fn of(
        soul: &Soul,
        names: &BTreeMap<u32, (String, String)>,
        who: &dyn Fn(u32) -> Who,
    ) -> Self {
        let parent = |number: u32| (number != NOBODY).then(|| who(number));
        let (given, surname) = names.get(&soul.id).cloned().unwrap_or_default();
        Self {
            who: who(soul.id),
            given,
            surname,
            sex: soul.sex,
            born: soul.born,
            trade: soul.trade,
            mother: parent(soul.mother),
            father: parent(soul.father),
            family: soul.family,
            wed: soul.wed,
            hunger: soul.hunger,
            health: soul.health,
        }
    }

    /// In a village where neither parent is known: see `super::kin`.
    pub(super) fn soul(&self, id: u32, land: Homeland) -> Soul {
        let trade = trade_in(land, self.trade, id as usize);
        let mut soul = Soul::new(id, self.born, self.sex, trade, self.family);
        (soul.wed, soul.hunger, soul.health) = (self.wed, self.hunger, self.health);
        soul
    }
}

/// What somebody of this trade does in such a land, the `nth` who has to choose.
fn trade_in(land: Homeland, trade: Occupation, nth: usize) -> Occupation {
    let profile = land.profile();
    if profile.has_trade(trade) {
        trade
    } else {
        // Seven has no factor in common with ten, so all trades get their share.
        profile.trades.nth(nth % 10 * 7 % 10)
    }
}

fn keeps_herds(land: Homeland) -> bool {
    let mut livings = land.profile().livings.iter();
    livings.any(|l| l.source == FoodSource::Herd)
}

impl Counts {
    /// Their share of the village's herd, by weight.
    fn give_beasts(&mut self, gone: i64, heads: i64) -> i64 {
        let livings = self.homeland.profile().livings.iter();
        let mut given = 0;
        for (living, stock) in livings.zip(&mut self.stocks) {
            if living.source == FoodSource::Herd {
                let share = stock.grams * gone / heads;
                stock.grams -= share;
                given += share;
            }
        }
        given
    }

    // ---- the end -----------------------------------------------------------

    /// Whether so few are left that they give up.
    pub(crate) fn is_failing(&self) -> bool {
        let hands = self.homes.iter().flat_map(|h| &h.souls);
        hands.filter(|s| s.trade.works()).count() < LEAST_HANDS
    }

    /// The last ones leave, and nobody will come back. What they cannot carry is left
    /// to rot, and the books are closed.
    pub(crate) fn end(&mut self) {
        let now = self.months();
        let mut because: Vec<EventId> = Vec::new();
        because.extend(self.latest(|told| {
            matches!(
                told,
                Told::Starved { .. }
                    | Told::Left { .. }
                    | Told::Died { .. }
                    | Told::Founders { .. }
            )
        }));
        because.push(self.market.band_event);
        let heads = self.heads() as u16;
        for h in 0..self.homes.len() {
            let all: Vec<usize> = (0..self.homes[h].souls.len()).collect();
            self.depart(h, &all, now);
        }
        self.homes.clear();
        let store = std::mem::take(&mut self.market.store_g);
        self.food.spoiled += store;
        let wares = std::mem::take(&mut self.wares);
        self.money.spent += std::mem::take(&mut self.market.treasury) + wares.orders + wares.till;
        for gone in std::mem::take(&mut self.away) {
            self.lose_sight(gone);
        }
        self.recount(true);
        self.tell(Told::Over { heads }, &because);
    }
}
