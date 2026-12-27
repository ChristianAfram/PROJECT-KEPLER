//! Turning the eyes away from a settlement, and back to it.
//!
//! A full world that nobody watches is counted, and kept as it was left. When
//! somebody looks again it goes on from there: whoever is still alive has the same
//! id, name, parents and past as before, and what they ate, earned and built in the
//! meantime is entered in its books and its log, so that all sums are what they were
//! in the counts.
//!
//! Counting leaves out who did what. So whoever was born or came unseen gets a name
//! now, drawn by their number alone, and goes on with it. A parent who died before
//! anybody saw them is on no record, and neither is when people married, moved or
//! took up their trade: those fields stay empty, and the log says so. All that was
//! counted is told `approximate`. What people believe is dealt out again so that as
//! many believe as were counted.
//!
//! Ties and feuds rest in the world as it was left. When somebody looks they fade and
//! grow by what is told of the years between: see `systems::ties::catch_up`.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::folk::{MAX_AWAY, of_age_or_mishap, yearly_risk};
use super::found::Founding;
use super::log::{Entry, Told};
use super::numbers::faith::CLEAR;
use super::sky::HERE;
use super::{Counts, Death, Gone, Home, Lived, NOBODY, Soul, UNSEEN};
use crate::clock::{DAY, MONTH, Tick, YEAR};
use crate::commands::{Command, Mark, OpenStores, PENCE_PER_POUND, Recent};
use crate::customs::{CustomKind, Tradition};
use crate::dice::Dice;
use crate::events::{Event, EventKind, Far, StockBand};
use crate::gods::{FIRST_FAVOUR, Faith, Feeling, God, WithGods, price};
use crate::homeland::Homeland;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Favour, Food, Money, Water};
use crate::locale::Locale;
use crate::names::Names;
use crate::people::{Activity, HouseholdStatus, MAX, Occupation, Person, Place, Sex, Status};
use crate::sim::Sim;
use crate::systems::ties;
use crate::ties::Bonds;
use crate::valley::Valley;
use crate::works::Idea;
use crate::world::{FieldStage, Regime, RegimeStay, StateHash, Swing, WaterMark, World};

/// A settlement that nobody looks at.
#[derive(Clone, Debug, PartialEq)]
pub struct Unwatched {
    pub counts: Counts,
    /// As it was left. `None` if nobody ever looked: then its beginning tells.
    /// Ties and feuds rest in it: counting neither needs nor changes them.
    pub(super) left: Option<Box<World>>,
    pub(super) began: Began,
    /// Whether its people have ties.
    pub(crate) bonds: Bonds,
}

/// How a settlement began. Its first day can be made again from this and its seed.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Began {
    /// By people from the wide world, from where others go on coming.
    InTheWorld,
    /// As one of the first villages of a land where nobody else lives.
    First,
    /// By people of another village.
    Founded(Arc<Founding>),
}

/// What somebody finds who looks again.
pub(crate) struct Found {
    pub sim: Sim,
    /// Of those who had only a number: who it is.
    pub people: BTreeMap<u32, PersonId>,
    /// By entry of the counted history: the event that it is from now on.
    pub events: Vec<EventId>,
}

impl Unwatched {
    pub fn founded(land: Homeland, seed: u64) -> Self {
        Self::founded_among(land, seed, WithGods::Off)
    }

    /// The same, with or without gods who live on what people believe.
    pub fn founded_among(land: Homeland, seed: u64, gods: WithGods) -> Self {
        Self::begun(land, seed, None, Began::InTheWorld, gods)
    }

    /// One of the first villages of a land where nobody else lives.
    pub(crate) fn first(land: Homeland, seed: u64, locale: Locale, gods: WithGods) -> Self {
        Self::begun(land, seed, Some(locale), Began::First, gods)
    }

    pub(crate) fn founded_by(
        land: Homeland,
        seed: u64,
        locale: Locale,
        founding: Arc<Founding>,
        bonds: Bonds,
        threads: usize,
    ) -> Self {
        let ground = Valley::land_in(land, seed, threads);
        Self {
            counts: Counts::of(&founding.world(seed, (land, ground), Some(locale))),
            left: None,
            began: Began::Founded(founding),
            bonds,
        }
    }

    fn begun(
        land: Homeland,
        seed: u64,
        locale: Option<Locale>,
        began: Began,
        gods: WithGods,
    ) -> Self {
        Self {
            counts: Counts::of(&began.world(land, seed, locale, gods)),
            left: None,
            began,
            bonds: Bonds::Off,
        }
    }

    /// The same founding, with or without ties between people.
    pub fn with_ties(mut self, bonds: Bonds) -> Self {
        assert!(
            self.left.is_none() && self.counts.tick == 0,
            "ties are chosen at the founding"
        );
        self.bonds = bonds;
        self
    }

    /// Stop watching, at the end of a day. Not for a world with roads: who is on the
    /// way is not counted.
    pub fn leave(sim: Sim) -> Self {
        let world = sim.into_world();
        Self {
            counts: Counts::of(&world),
            bonds: world.bonds(),
            left: Some(Box::new(world)),
            began: Began::InTheWorld,
        }
    }

    /// Hash of the counts, and of the world as it was left.
    pub fn hash(&self) -> StateHash {
        let mut both = blake3::Hasher::new();
        both.update(&self.counts.hash().0);
        if let Some(world) = &self.left {
            both.update(&world.hash().0);
        } else if self.bonds == Bonds::On {
            both.update(b"ties");
        }
        StateHash(*both.finalize().as_bytes())
    }

    /// Watch again.
    pub fn look(self) -> Sim {
        self.look_and_find().sim
    }

    /// Also what became of whom and what the counts knew by a number.
    pub(crate) fn look_and_find(self) -> Found {
        let mut world = self.before();
        if self.left.is_none() {
            world.bind(self.bonds);
        }
        let mut counts = self.counts;
        // Powers can be used on it the moment it is left, and people go from it.
        let used = counts.log.entries().len() > counts.origin.index() + 2;
        if counts.tick > counts.since || used || !counts.fates.moved.is_empty() {
            counts.close_the_books();
            let look = Look::at(&counts, world);
            return Found {
                sim: Sim::from_world(look.world),
                people: look.people,
                events: look.events,
            };
        }
        // Only what stood there already was told: the land, the taking over, the weather.
        let events = vec![EventId(0), EventId(0), world.weather.regime_event];
        if let (Some(gods), Some(belief)) = (&mut world.gods, counts.belief()) {
            gods.one_of_many = belief.one_of_many;
            for god in God::ALL {
                gods.of_mut(god).hand(belief.of(god).hand.into());
            }
        }
        Found {
            sim: Sim::from_world(world),
            people: BTreeMap::new(),
            events,
        }
    }

    /// The world as it was left, if ever somebody looked.
    pub(crate) fn left(&self) -> Option<&World> {
        self.left.as_deref()
    }

    /// By whom it was founded, as long as nobody has looked since.
    pub(super) fn founding(&self) -> Option<&Founding> {
        match &self.began {
            Began::Founded(founding) if self.left.is_none() => Some(founding),
            _ => None,
        }
    }

    /// The world as it was when the counting began.
    pub(super) fn before(&self) -> World {
        match &self.left {
            Some(world) => World::clone(world),
            None => {
                let counts = &self.counts;
                let gods = match counts.belief() {
                    Some(_) => WithGods::On,
                    None => WithGods::Off,
                };
                self.began
                    .world(counts.homeland, counts.seed, counts.locale, gods)
            }
        }
    }

    /// All the favour that the log says this god got here, less what it paid.
    pub(crate) fn told_favour(&self, god: God) -> i64 {
        let before = match (&self.left, &self.began) {
            (Some(world), _) => told_favour(world, god),
            // The gods of founders are the same that they were.
            (None, Began::Founded(_)) => 0,
            (None, _) => FIRST_FAVOUR,
        };
        let told = self
            .counts
            .log
            .entries()
            .iter()
            .filter_map(|e| e.told.favour());
        let since: i64 = told
            .filter(|(whose, _)| *whose == god)
            .map(|(_, f)| f)
            .sum();
        let belief = self.counts.belief();
        before + since + belief.map_or(0, |b| b.of(god).untold())
    }

    /// An event from before the counting began.
    pub(crate) fn known(&self, event: EventId) -> Option<&Event> {
        self.left.as_ref()?.events.get(event)
    }
}

impl Began {
    fn world(&self, land: Homeland, seed: u64, locale: Option<Locale>, gods: WithGods) -> World {
        match self {
            Self::InTheWorld => Sim::found_among(land, seed, Tradition::Living, gods).into_world(),
            Self::First => {
                let valley = Valley::generate_in(land, seed);
                let mut world = World::found_at(seed, &valley, locale, Tradition::Living);
                world.census.hinterland_founders = 0;
                world.census.hinterland_pool = 0;
                if gods == WithGods::On {
                    world.gods_come();
                }
                if let Some(gods) = &mut world.gods {
                    gods.one_of_many = true;
                }
                world
            }
            Self::Founded(founding) => {
                founding.world(seed, (land, Valley::land_in(land, seed, 1)), locale)
            }
        }
    }
}

/// The same of a full world.
pub(crate) fn told_favour(world: &World, god: God) -> i64 {
    let told = world.events.iter().filter_map(|e| e.kind.favour());
    told.filter(|(whose, _)| *whose == god)
        .map(|(_, f)| f)
        .sum()
}

impl Counts {
    /// Tell what has gathered since the year began.
    fn close_the_books(&mut self) {
        for n in 0..self.stocks.len() {
            let before = self.stocks[n].taken - self.stocks[n].in_season;
            self.stocks[n].taken = self.stocks[n].in_season;
            self.tell_won(n, before);
        }
        if self.tick % YEAR != 0 {
            self.close_year();
        }
        self.tell_gifts();
    }
}

/// Everybody who is somewhere, under one roof.
struct Party<'a> {
    house: u32,
    souls: Vec<&'a Soul>,
    status: Status,
    home: Option<&'a Home>,
    purse: i64,
}

/// Something that happened unseen and is told only now that somebody looks.
struct Late {
    tick: Tick,
    kind: EventKind,
    /// In the log of the counts, then in that of the world.
    told: Vec<EventId>,
    known: Vec<EventId>,
    person: Option<PersonId>,
}

fn dice(counts: &Counts, stream: &str, tick: Tick) -> Dice {
    let stream = format!("{stream} {}", counts.homeland);
    Dice::new(counts.seed, &stream, tick)
}

/// The name of somebody whom nobody has seen yet, by the number alone.
pub(super) fn given_name(counts: &Counts, soul: &Soul) -> String {
    let names = Names::of(counts.homeland);
    let given = match soul.sex {
        Sex::Female => names.female,
        Sex::Male => names.male,
    };
    let mut dice = dice(counts, &format!("name {}", soul.id), counts.since);
    (*dice.pick(given)).to_string()
}

/// The entry about those they came with, by the first number of them. Whoever came
/// later has a higher number, so half of the history is ruled out at each step.
fn came_with(counts: &Counts, number: u32) -> Option<(u32, EventId)> {
    let nth = number.checked_sub(UNSEEN)?;
    let entries = counts.log.entries();
    let arrival = |entry: &Entry| match entry.told {
        Told::WedHere { heads, first }
        | Told::Came {
            heads,
            back: 0,
            first,
            ..
        } => Some((first, u32::from(heads))),
        Told::CameFrom { heads, first, .. } => Some((first, heads)),
        _ => None,
    };
    let (mut from, mut to, mut last) = (0, entries.len(), None);
    while from < to {
        let middle = usize::midpoint(from, to);
        let mut later = entries[middle..to].iter().zip(middle..);
        match later.find_map(|(entry, n)| Some((arrival(entry)?, n))) {
            Some(((first, heads), n)) if first <= nth => {
                last = Some((first, heads, EventId(n as u32)));
                from = n + 1;
            }
            _ => to = middle,
        }
    }
    let (first, heads, event) = last?;
    (nth < first + heads).then_some((first, event))
}

/// Of all who are called after the one with this number. Strangers who came together
/// share one.
pub(super) fn surname_drawn(counts: &Counts, number: u32) -> String {
    let family = came_with(counts, number).map_or(number, |(first, _)| first);
    let mut dice = dice(counts, &format!("surname {family}"), counts.since);
    (*dice.pick(Names::of(counts.homeland).surnames)).to_string()
}

/// What the gods gave and took while nobody looked, by the log.
#[derive(Default)]
struct Given {
    grams: i64,
    pence: i64,
    rain_um: i64,
    /// Food put out for them, grams.
    offered: i64,
    /// By god: out of prayers, thanks and offerings, and what powers cost.
    favour: [[i64; 4]; 2],
}

impl Given {
    fn by(counts: &Counts) -> Self {
        let mut sum = Self::default();
        for entry in counts.log.entries() {
            match entry.told {
                Told::Deed { god, command } => {
                    sum.favour[god as usize][3] += price(&command);
                    match command {
                        Command::GiftGrain { tons } => sum.grams += i64::from(tons) * 1_000_000,
                        Command::GiftMoney { pounds } => {
                            sum.pence += i64::from(pounds) * PENCE_PER_POUND;
                        }
                        Command::Rain { mm } => sum.rain_um += i64::from(mm) * 1000,
                        _ => {}
                    }
                }
                Told::Gave {
                    god,
                    prayed,
                    thanked,
                    offered,
                    kg,
                } => {
                    let gave = [prayed, thanked, offered].map(i64::from);
                    for (all, more) in sum.favour[god as usize].iter_mut().zip(gave) {
                        *all += more;
                    }
                    sum.offered += i64::from(kg) * 1000;
                }
                _ => {}
            }
        }
        sum
    }
}

struct Look<'a> {
    counts: &'a Counts,
    world: World,
    /// By entry of the counts' log: the event it became.
    events: Vec<EventId>,
    /// By number: who it is, for those nobody had seen.
    people: BTreeMap<u32, PersonId>,
    looked: EventId,
}

impl<'a> Look<'a> {
    fn at(counts: &'a Counts, world: World) -> Self {
        let mut look = Self {
            counts,
            world,
            events: Vec::new(),
            people: BTreeMap::new(),
            looked: EventId(0),
        };
        let mut deaths = counts.fates.deaths.clone();
        let lost = look.follow_the_lost(&mut deaths);
        look.tell(&deaths);
        look.world.tick = counts.tick;
        look.keep_books();
        look.bury(&deaths);
        look.census(&lost, &deaths);
        let parties = look.parties(&lost);
        look.name(&parties);
        let homes = look.house(&parties);
        look.give_plots(&homes);
        look.divide(&parties, &homes);
        look.land();
        look.village(&homes);
        look.trouble();
        look.believe();
        ties::catch_up(&mut look.world, counts.since, look.looked);
        look.world.customs.heard = look.world.events.len();
        look.world.begin_month();
        look
    }

    fn dice(&self, stream: &str, tick: Tick) -> Dice {
        dice(self.counts, stream, tick)
    }

    /// The event for what the counts cite, `before` for what lay before them.
    fn event(&self, told: EventId, before: EventId) -> EventId {
        if told == self.counts.origin {
            before
        } else {
            self.events[told.index()]
        }
    }

    fn entries(&self) -> impl DoubleEndedIterator<Item = (&'a Entry, EventId)> + '_ {
        let entries = self.counts.log.entries().iter();
        entries.zip(self.events.iter().copied())
    }

    // ---- the past ----------------------------------------------------------

    /// Those who stayed away too long to be counted grow old like anybody else.
    /// Returns who of them is alive.
    fn follow_the_lost(&self, deaths: &mut Vec<Death>) -> Vec<Gone> {
        let now = self.counts.months();
        let mut lost = self.counts.fates.lost.clone();
        for gone in &mut lost {
            let first = ((gone.since + MAX_AWAY) / 12 + 2) * 12;
            gone.souls.retain(|soul| {
                let stream = format!("beyond {}", soul.id);
                let mut years = (first..=now).step_by(12);
                let died = years.find(|month| {
                    let mut dice = self.dice(&stream, Tick::from(*month) * MONTH);
                    dice.unit() < yearly_risk(soul.age(*month))
                });
                deaths.extend(died.map(|month| Death {
                    id: soul.id,
                    tick: Tick::from(month) * MONTH,
                    reason: of_age_or_mishap(soul.age(month)),
                    event: None,
                    away: true,
                }));
                died.is_none()
            });
        }
        deaths.sort_by_key(|d| (d.tick, d.id));
        lost
    }

    /// Enter the history of the counts in the log, with what is known of those who
    /// had been seen.
    fn tell(&mut self, deaths: &[Death]) {
        let counts = self.counts;
        let mut late = self.late(deaths).into_iter().peekable();
        for entry in counts.log.entries() {
            let tick = Tick::from(entry.day) * DAY;
            while let Some(event) = late.next_if(|l| l.tick < tick) {
                self.tell_late(event);
            }
            let event = self.tell_entry(tick, entry);
            self.events.push(event);
        }
        for event in late {
            self.tell_late(event);
        }
        let looked = Told::Looked {
            residents: counts.heads() as u32,
            homes: counts.homes.len() as u32,
        };
        let since = self.events[counts.origin.index()];
        self.looked = self.push(counts.tick, EventKind::Counted(looked), &[since]);
    }

    fn push(&mut self, tick: Tick, kind: EventKind, causes: &[EventId]) -> EventId {
        self.world.events.push(tick, kind, causes, &[], None, true)
    }

    fn tell_late(&mut self, late: Late) {
        let told = late.told.iter().map(|e| self.events[e.index()]);
        let causes: Vec<EventId> = told.chain(late.known).collect();
        let home = late.person.map(|p| self.world.person(p).household);
        let people = late.person.as_slice();
        let events = &mut self.world.events;
        events.push(late.tick, late.kind, &causes, people, home, true);
    }

    fn late(&self, deaths: &[Death]) -> Vec<Late> {
        let counts = self.counts;
        let seen = deaths.iter().filter(|d| d.id < UNSEEN);
        let mut late: Vec<Late> = seen
            .map(|d| {
                let person = PersonId(d.id);
                let known = self.world.person(person);
                let cause = d.event.unwrap_or(counts.origin);
                Late {
                    tick: d.tick,
                    kind: EventKind::Died {
                        reason: d.reason,
                        age: known.age(d.tick),
                    },
                    told: if d.away { Vec::new() } else { vec![cause] },
                    known: vec![known.origin],
                    person: Some(person),
                }
            })
            .collect();
        let mut tell = |tick: Tick, kind: EventKind, cause: EventId| {
            if tick > counts.since {
                late.push(Late {
                    tick,
                    kind,
                    told: vec![cause],
                    known: Vec::new(),
                    person: None,
                });
            }
        };
        if let Some((tick, days_late, regime)) = counts.sky.turned {
            let kind = if counts.sky.frozen {
                EventKind::WinterCame { days_late }
            } else {
                EventKind::WinterEnded { days_late }
            };
            tell(tick, kind, regime);
        }
        if let Some((tick, ha, of_ha)) = counts.fields.sown_last {
            let mut entries = counts.log.entries().iter().enumerate().rev();
            let harvest = entries.find(|(_, e)| {
                matches!(e.told, Told::Harvest { .. }) && Tick::from(e.day) * DAY < tick
            });
            let harvest = harvest.map_or(counts.origin, |(n, _)| EventId(n as u32));
            tell(tick, EventKind::FieldsSown { ha, of_ha }, harvest);
        }
        for (what, tick, event) in &counts.lived {
            tell(
                *tick,
                EventKind::Counted(Told::Lived { what: *what }),
                *event,
            );
        }
        late.sort_by_key(|l| l.tick);
        late
    }

    /// As the event it would have been, where one says no more than is known.
    fn tell_entry(&mut self, tick: Tick, entry: &Entry) -> EventId {
        let mut causes: Vec<EventId> = entry.causes().map(|c| self.events[c.index()]).collect();
        let grams = |kg: u32| i64::from(kg) * 1000;
        let kind = match entry.told {
            Told::Land => return EventId(0),
            // The one that was there when nobody looked any more.
            Told::Weather { .. } if self.events.len() == self.counts.origin.index() + 1 => {
                return self.world.weather.regime_event;
            }
            Told::Weather { regime } => {
                if entry.causes().next() == Some(self.counts.origin) {
                    let mut held = self.world.weather.held.iter();
                    causes.clear();
                    causes.extend(held.find(|h| h.until >= tick).map(|h| h.event));
                }
                EventKind::WeatherTurned { regime }
            }
            Told::Harvest {
                kg,
                lost_kg,
                permille,
            } => EventKind::HarvestDone {
                grams: grams(kg),
                lost_grams: grams(lost_kg),
                per_ha_permille: permille.into(),
            },
            Told::Won {
                source,
                kg,
                permille,
            } => EventKind::FoodWon {
                source,
                grams: grams(kg),
                permille: permille.into(),
            },
            Told::Scarce { source, permille } => EventKind::StockTurned {
                source,
                band: StockBand::Scarce,
                permille: permille.into(),
            },
            Told::Recovered { source, permille } => EventKind::StockTurned {
                source,
                band: StockBand::Plenty,
                permille: permille.into(),
            },
            Told::StoreLow { days } => EventKind::GranaryLow { days: days as i32 },
            Told::StoreEmpty => EventKind::GranaryEmpty,
            Told::StoreFilled { days } => EventKind::GranaryRecovered { days: days as i32 },
            Told::PriceRose { from, to } => EventKind::PriceRose {
                from: from.into(),
                to: to.into(),
            },
            Told::PriceFell { from, to } => EventKind::PriceFell {
                from: from.into(),
                to: to.into(),
            },
            Told::Custom {
                from,
                to,
                lesson,
                years,
            } => EventKind::CustomChanged {
                kind: to.kind(),
                from,
                to,
                lesson,
                years: years.into(),
            },
            Told::Idea { work } => EventKind::IdeaCame { work },
            Told::Begun { work, nth, pence } => EventKind::WorkBegun {
                work,
                nth: nth.into(),
                pence: pence.into(),
            },
            Told::Finished { work, nth } => {
                let nth = nth.into();
                let before = self.world.works.get(work, nth).map(|w| w.begun);
                if entry.causes().next() == Some(self.counts.origin) {
                    causes = before.into_iter().collect();
                }
                let begun = causes.first().and_then(|c| self.world.events.get(*c));
                let days = begun.map_or(0, |b| (tick - b.tick) / DAY) as i32;
                EventKind::WorkFinished { work, nth, days }
            }
            Told::Worn { work, nth } => EventKind::WorkWorn {
                work,
                nth: nth.into(),
            },
            Told::Mended { work, nth } => EventKind::WorkMended {
                work,
                nth: nth.into(),
            },
            Told::Ruined { work, nth } => EventKind::WorkRuined {
                work,
                nth: nth.into(),
            },
            Told::HouseBurned => EventKind::HouseBurned,
            Told::StoreBurned { kg } if kg > 0 => EventKind::StoreBurned { grams: grams(kg) },
            Told::Deed { god, command } => {
                // Whom or what it was aimed at only the counts know, if nobody saw them.
                let known = match command {
                    Command::Heal { person } | Command::Inspire { person, .. } => person.0 < UNSEEN,
                    Command::Strike { at } => !matches!(at, Mark::Home(_)),
                    _ => true,
                };
                match god {
                    _ if !known => EventKind::Counted(entry.told),
                    God::You => EventKind::Command(command),
                    God::Rival => EventKind::RivalDeed(command),
                }
            }
            Told::Credited {
                god,
                verdict,
                right,
                percent,
            } if usize::from(percent) >= CLEAR => EventKind::Credited {
                what: causes[0],
                god,
                verdict,
                right,
            },
            Told::ShrineBegun { nth, god, built_of } => EventKind::ShrineBegun {
                shrine: nth.into(),
                god,
                built_of,
            },
            Told::ShrineFinished { nth, god, built_of } => {
                let begun = self.world.events.get(causes[0]);
                EventKind::ShrineFinished {
                    shrine: nth.into(),
                    god,
                    built_of,
                    days: begun.map_or(0, |b| (tick - b.tick) / DAY) as i32,
                }
            }
            Told::ShrineWorn { nth, god, built_of } => EventKind::ShrineWorn {
                shrine: nth.into(),
                god,
                built_of,
            },
            Told::ShrineRuined { nth, god, built_of } => EventKind::ShrineRuined {
                shrine: nth.into(),
                god,
                built_of,
            },
            Told::Forgotten { god } => EventKind::GodForgotten { god },
            told @ (Told::StoreBurned { .. }
            | Told::Credited { .. }
            | Told::Gave { .. }
            | Told::Fever { .. }
            | Told::TakenOver { .. }
            | Told::Traders { .. }
            | Told::Kept { .. }
            | Told::Born { .. }
            | Told::Wed { .. }
            | Told::Died { .. }
            | Told::Starved { .. }
            | Told::Left { .. }
            | Told::Came { .. }
            | Told::TakenIn { .. }
            | Told::NoPlotLeft { .. }
            | Told::Founders { .. }
            | Told::WedAway { .. }
            | Told::WedHere { .. }
            | Told::WentTo { .. }
            | Told::CameFrom { .. }
            | Told::CameBack { .. }
            | Told::ShopOpened { .. }
            | Told::ShopClosed { .. }
            | Told::GoodsSold { .. }
            | Told::GoodsBought { .. }
            | Told::Knelt { .. }
            | Told::BrokeAway { .. }
            | Told::StateFell { .. }
            | Told::DuesPaid { .. }
            | Told::DuesMissed { .. }
            | Told::DuesCame { .. }
            | Told::SilverDug { .. }
            | Told::TookToTheLand { .. }
            | Told::LoadsSent { .. }
            | Told::LoadsCame { .. }
            | Told::Bridge { .. }
            | Told::Over { .. }
            | Told::Lived { .. }
            | Told::Looked { .. }) => EventKind::Counted(told),
        };
        let event = self.push(tick, kind.clone(), &causes);
        if let (Some((god, command)), None) = (kind.deed(), kind.favour()) {
            let favour = price(&command);
            self.push(tick, EventKind::PowerPaid { god, favour }, &[event]);
        }
        event
    }

    // ---- the books ---------------------------------------------------------

    /// Everything is thrown together, what came is added and what went is taken; then
    /// the stores hold what the homes and the village own together.
    fn keep_books(&mut self) {
        let counts = self.counts;
        let world = &mut self.world;
        for household in &world.households {
            let (pantry, purse) = (Food::Pantry(household.id), Money::Purse(household.id));
            world.food.transfer(pantry, Food::Granary, i64::MAX);
            world.money.transfer(purse, Money::Treasury, i64::MAX);
        }

        let given = Given::by(counts);
        let (food, dues) = (&counts.food, &counts.dues);
        let livings = counts.homeland.profile().livings.iter();
        let won = livings.zip(&counts.stocks);
        let won = won.map(|(living, stock)| (living.source.account(), stock.won));
        let came = [
            (Food::Harvest, food.harvested),
            (Food::Bought, food.bought),
            (Food::CarriedIn, food.carried_in - given.grams),
            (Food::Road, food.received - dues.in_g),
            (Food::Dues, dues.in_g),
            (Food::Gift, given.grams),
        ];
        for (source, grams) in came.into_iter().chain(won) {
            world.food.transfer(source, Food::Granary, grams);
        }
        let went = [
            (Food::Eaten, food.eaten),
            (Food::Spoiled, food.spoiled),
            (Food::Sown, food.sown),
            (Food::Exported, food.sold),
            (Food::CarriedOut, food.carried_out - given.offered),
            (Food::Offered, given.offered),
            (Food::Burnt, food.burnt),
            (Food::Road, food.founders + food.sent - dues.out_g),
            (Food::Dues, dues.out_g),
        ];
        for (sink, grams) in went {
            world.food.transfer(Food::Granary, sink, grams);
        }

        let money = &counts.money;
        let (beyond, silver) = (Money::Hinterland, &counts.silver);
        let earned = money.earned - silver.mined;
        world
            .money
            .transfer(beyond, Money::Treasury, earned - given.pence);
        world
            .money
            .transfer(Money::Gift, Money::Treasury, given.pence);
        world
            .money
            .transfer(Money::Treasury, beyond, money.spent - silver.worn);
        world
            .money
            .transfer(Money::Ore, Money::Treasury, silver.mined);
        world
            .money
            .transfer(Money::Treasury, Money::Worn, silver.worn);
        for (account, came, went) in [
            (
                Money::Road,
                money.received - dues.in_pence,
                money.founders + money.sent - dues.out_pence,
            ),
            (Money::Dues, dues.in_pence, dues.out_pence),
        ] {
            world.money.transfer(account, Money::Treasury, came);
            world.money.transfer(Money::Treasury, account, went);
        }

        let waters = &counts.waters;
        let all = Water::Soil;
        for store in [
            Water::Falling,
            Water::Groundwater,
            Water::River,
            Water::Snowpack,
        ] {
            world.water.transfer(store, all, i64::MAX);
        }
        // The last of it falls only tomorrow.
        let falling = counts.belief().map_or(0, |b| i64::from(b.rain_mm) * 1000);
        let sent = given.rain_um - falling;
        let rain = waters.came_um - world.water.in_stock() - waters.streams_um - sent;
        world.water.transfer(Water::Sky, all, rain);
        world.water.transfer(Water::Summoned, all, sent);
        world
            .water
            .transfer(Water::Mountains, all, waters.streams_um);
        let risen = waters.went_um - waters.ran_off_um;
        world.water.transfer(all, Water::Evaporated, risen);
        world.water.transfer(all, Water::Outflow, waters.ran_off_um);
        for (store, um) in [
            (Water::Groundwater, waters.ground_um),
            (Water::River, waters.river_um),
            (Water::Snowpack, waters.snow_um),
        ] {
            world.water.transfer(all, store, um);
        }
        world
            .water
            .transfer(Water::Summoned, Water::Falling, falling);
        self.keep_favour(&given);
    }

    fn keep_favour(&mut self, given: &Given) {
        let (Some(belief), Some(gods)) = (self.counts.belief(), &mut self.world.gods) else {
            return;
        };
        for god in God::ALL {
            let [prayed, thanked, offered, paid] = given.favour[god as usize];
            let standing = gods.of_mut(god);
            let book = &mut standing.favour;
            let hand = i64::from(belief.of(god).hand);
            // Held never falls below nothing: first what was lent, then the rest.
            let lent = hand - (book.balance(Favour::Held) + prayed + thanked + offered - paid);
            book.transfer(Favour::Prayer, Favour::Held, prayed);
            book.transfer(Favour::Thanks, Favour::Held, thanked);
            book.transfer(Favour::Offering, Favour::Held, offered);
            book.transfer(Favour::Elsewhere, Favour::Held, lent.max(0));
            book.transfer(Favour::Held, Favour::Powers, paid);
            book.transfer(Favour::Held, Favour::Elsewhere, (-lent).max(0));
        }
    }

    fn census(&mut self, lost: &[Gone], deaths: &[Death]) {
        let counted = &self.counts.census;
        let heads = |g: &Gone| g.souls.len() as i64;
        let followed: i64 = self.counts.fates.lost.iter().map(heads).sum();
        let died_lost = followed - lost.iter().map(heads).sum::<i64>();
        debug_assert!(died_lost <= deaths.len() as i64);
        let census = &mut self.world.census;
        census.births += counted.born;
        census.deaths += counted.died + counted.away_died + died_lost;
        // Whom nobody ever saw and nobody follows is one of the nameless again.
        census.hinterland_pool += counted.away_lost - followed - counted.came;
    }

    // ---- people ------------------------------------------------------------

    fn bury(&mut self, deaths: &[Death]) {
        for death in deaths.iter().filter(|d| d.id < UNSEEN) {
            let person = &mut self.world.people[death.id as usize];
            person.status = Status::Dead { at: death.tick };
            person.partner = None;
            person.hungry = None;
            person.weak = None;
        }
        for (id, at, to) in &self.counts.fates.moved {
            let person = &mut self.world.people[*id as usize];
            person.status = Status::Moved { to: *to, at: *at };
            person.partner = None;
            person.hungry = None;
            person.weak = None;
        }
    }

    fn parties<'p>(&self, lost: &'p [Gone]) -> Vec<Party<'p>>
    where
        'a: 'p,
    {
        let at_home = self.counts.homes.iter().map(|home| Party {
            house: home.house,
            souls: home.souls.iter().collect(),
            status: Status::Resident,
            home: Some(home),
            purse: home.purse,
        });
        let away = |gone: &'p Gone, purse: i64| Party {
            house: gone.house,
            souls: gone.souls.iter().collect(),
            status: Status::Away {
                since: Tick::from(gone.since) * MONTH,
            },
            home: None,
            purse,
        };
        let gone = self.counts.away.iter().map(|g| away(g, g.purse));
        // What the lost owned went beyond the map with them.
        let lost = lost.iter().map(|g| away(g, 0));
        let all = at_home.chain(gone).chain(lost);
        all.filter(|p| !p.souls.is_empty()).collect()
    }

    /// Whoever is new gets an id and a name, by the order in which they were born or
    /// came.
    fn name(&mut self, parties: &[Party]) {
        let mut new: Vec<&Soul> = parties.iter().flat_map(|p| &p.souls).copied().collect();
        new.retain(|s| !s.was_seen());
        new.sort_by_key(|s| s.id);
        for soul in new {
            let id = PersonId(self.world.people.len() as u32);
            let known = self.counts.incomers.get(&soul.id);
            let person = Person {
                id,
                given: known.map_or_else(|| given_name(self.counts, soul), |i| i.given.clone()),
                surname: known.map_or_else(|| self.surname(soul), |i| i.surname.clone()),
                sex: soul.sex,
                born: Tick::from(soul.born) * MONTH,
                mother: self.person(soul.mother),
                father: self.person(soul.father),
                partner: None,
                household: HouseholdId(0),
                occupation: soul.trade,
                status: Status::Resident,
                hunger: 0,
                health: 0,
                place: Place::Home,
                activity: Activity::Sleeping,
                origin: self.origin(soul),
                married: None,
                hungry: None,
                weak: None,
            };
            self.people.insert(soul.id, id);
            self.world.people.push(person);
        }
    }

    /// `None` if they died before anybody saw them.
    fn person(&self, number: u32) -> Option<PersonId> {
        if number < UNSEEN {
            Some(PersonId(number))
        } else {
            self.people.get(&number).copied()
        }
    }

    /// Of the father, else of the mother. Strangers who came together share one.
    fn surname(&self, soul: &Soul) -> String {
        let from = soul.elder();
        if let Some(parent) = self.person(from) {
            return self.world.person(parent).surname.clone();
        }
        surname_drawn(self.counts, from)
    }

    /// What tells that they came, or how many were born in their year.
    fn origin(&self, soul: &Soul) -> EventId {
        if let Some((_, event)) = came_with(self.counts, soul.id) {
            return self.events[event.index()];
        }
        let born = Tick::from(soul.born) * MONTH;
        let mut told = self.entries().filter(|(entry, _)| {
            matches!(entry.told, Told::Born { .. }) && Tick::from(entry.day) * DAY >= born
        });
        told.next().map_or(self.looked, |(_, event)| event)
    }

    // ---- households --------------------------------------------------------

    /// Everybody under their roof. Returns the household of each party.
    fn house(&mut self, parties: &[Party]) -> Vec<HouseholdId> {
        let ended: BTreeMap<u32, Tick> = self.counts.fates.ended.iter().copied().collect();
        let mut homes = Vec::with_capacity(parties.len());
        for party in parties {
            homes.push(if party.house == NOBODY {
                let grown = party.souls.iter().find(|s| s.trade != Occupation::Child);
                let head = grown.or(party.souls.first()).copied();
                let head = head.and_then(|s| Some((s, self.person(s.id)?)));
                let surname = head.map(|(_, p)| self.world.person(p).surname.clone());
                let founded = match head {
                    Some((soul, person)) if !soul.was_seen() => self.world.person(person).origin,
                    _ => self.looked,
                };
                let surname = surname.unwrap_or_default();
                self.world.found_household(surname, None, founded)
            } else {
                HouseholdId(party.house)
            });
        }
        let now = self.counts.tick;
        for household in &mut self.world.households {
            household.members.clear();
            let gone = matches!(household.status, HouseholdStatus::Dissolved { .. });
            if gone || homes.contains(&household.id) {
                continue;
            }
            let at = ended.get(&household.id.0).copied().unwrap_or(now);
            household.status = HouseholdStatus::Dissolved { at };
            household.plot = None;
            household.short = None;
            household.workless = None;
        }
        self.world.residents.clear();
        for (party, home) in parties.iter().zip(&homes) {
            self.move_in(party, *home);
        }
        self.world.residents.sort_unstable();
        let residents = &self.world.residents;
        let here = |p: PersonId| residents.binary_search(&p).is_ok();
        self.world.powers.ill.retain(|i| here(i.person));
        homes
    }

    fn move_in(&mut self, party: &Party, home: HouseholdId) {
        let who: Vec<PersonId> = party
            .souls
            .iter()
            .filter_map(|s| self.person(s.id))
            .collect();
        for (n, (soul, id)) in party.souls.iter().zip(&who).enumerate() {
            let spouse =
                party.souls.iter().enumerate().find(|(i, other)| {
                    *i != n && soul.wed && other.wed && other.family == soul.family
                });
            let partner = spouse.map(|(i, _)| who[i]);
            let person = &mut self.world.people[id.index()];
            if partner.is_some() && person.partner != partner {
                person.married = None;
            }
            person.partner = partner;
            person.household = home;
            person.occupation = soul.trade;
            person.status = party.status;
            person.hunger = soul.hunger.into();
            person.health = soul.health.into();
            person.place = Place::Home;
            person.activity = Activity::Sleeping;
            if party.home.is_none() || !soul.hungry {
                person.hungry = None;
            }
            if party.home.is_none() || !soul.weak {
                person.weak = None;
            }
        }
        let household = &mut self.world.households[home.index()];
        household.members = who;
        household.members.sort_unstable();
        (household.farm_minutes, household.craft_minutes) = (0, 0);
        if let Some(counted) = party.home {
            household.status = HouseholdStatus::Resident;
            household.income = counted.income;
            household.short_days = counted.short_days;
            household.idle_days = counted.idle_days;
            household.short = household.short.filter(|_| counted.short);
            household.workless = household.workless.filter(|_| counted.workless);
            self.world.residents.extend(&household.members);
            return;
        }
        if let Status::Away { since } = party.status {
            household.status = HouseholdStatus::Away { since };
        }
        household.plot = None;
        (household.short_days, household.idle_days) = (0, 0);
        (household.short, household.workless) = (None, None);
    }

    /// Whoever had a plot keeps it. Which one the others took is not counted.
    fn give_plots(&mut self, homes: &[HouseholdId]) {
        let mut burnt = Vec::new();
        for old in &self.counts.works.burnt {
            if old.event == self.counts.origin {
                let known = self.world.works.burnt.iter().find(|b| b.plot == old.plot);
                burnt.extend(known.map(|b| (old.left, *b)));
            }
        }
        self.world.works.burnt = burnt
            .into_iter()
            .map(|(left, known)| crate::works::Burnt { left, ..known })
            .collect();
        let here = homes.iter().take(self.counts.homes.len());
        for home in here.clone() {
            if self.world.household(*home).plot.is_some() {
                continue;
            }
            let world = &mut self.world;
            let held = |n: &u32| world.households.iter().any(|h| h.plot == Some(*n));
            let any = || (0..world.land.home_plots).find(|n| !held(n));
            if let Some(plot) = world.free_plot().or_else(any) {
                world.take_plot(*home, plot);
            }
        }
        let plots: Vec<u32> = here.filter_map(|h| self.world.household(*h).plot).collect();
        for fire in &self.counts.works.burnt {
            if fire.event == self.counts.origin {
                continue;
            }
            let from = (fire.plot as usize).min(plots.len());
            let mut near = plots[from..].iter().chain(&plots[..from]);
            if let Some(plot) = near.find(|p| !self.world.works.is_burnt(**p)) {
                self.world.works.burnt.push(crate::works::Burnt {
                    plot: *plot,
                    left: fire.left,
                    event: self.events[fire.event.index()],
                });
            }
        }
    }

    /// What the stores hold for each home goes where it belongs.
    fn divide(&mut self, parties: &[Party], homes: &[HouseholdId]) {
        let world = &mut self.world;
        for (party, home) in parties.iter().zip(homes) {
            let purse = Money::Purse(*home);
            world.money.transfer(Money::Treasury, purse, party.purse);
            let grams = party.home.map_or(0, |h| h.pantry);
            let pantry = Food::Pantry(*home);
            world.food.transfer(Food::Granary, pantry, grams);
        }
    }

    // ---- the state of the land and the village -----------------------------

    fn land(&mut self) {
        let counts = self.counts;
        let (sky, waters, fields) = (&counts.sky, &counts.waters, &counts.fields);
        let now = counts.tick;

        let known = self.world.weather.regime_event;
        let winter = self.latest(|k| {
            matches!(
                k,
                EventKind::WinterCame { .. } | EventKind::WinterEnded { .. }
            )
        });
        let last_cold = self.last_cold();
        let regime_event = self.event(sky.regime_event, known);
        let weather = &mut self.world.weather;
        weather.regime = sky.regime;
        weather.regime_event = regime_event;
        weather.temperature_c = f64::from(sky.now_mc) / 1000.0;
        weather.mean_c = f64::from(sky.mean_mc) / 1000.0;
        (weather.rain_um_h, weather.rain_today_um) = (0, 0);
        weather.held.clone_from(&sky.held);
        for held in &mut weather.held {
            if held.event.0 >= HERE {
                held.event = self.events[(held.event.0 - HERE) as usize];
            }
        }
        weather.held_until = weather.held_until.filter(|_| sky.forced_by.is_some());
        weather.held_until = sky.held.last().map(|h| h.until).or(weather.held_until);
        weather.last_cold = last_cold.or(weather.last_cold);
        weather.winter_event = winter;

        let mark = WaterMark {
            tick: now,
            soil_permille: waters.soil_permille() as i32,
            river_level_mm: waters.river_mm,
            rained_um: self.world.water.volume(Water::Sky)
                + self.world.water.volume(Water::Mountains)
                - self.world.water.balance(Water::Snowpack),
        };
        let swing = Swing {
            rising: false,
            from: mark,
            furthest: mark,
        };
        let hydrology = &mut self.world.hydrology;
        hydrology.soil_permille = mark.soil_permille;
        hydrology.river_level_mm = mark.river_level_mm;
        // When it turned nobody noted, but the weather that did it is known.
        if hydrology.soil_band != waters.soil_band {
            hydrology.soil_band = waters.soil_band;
            hydrology.soil_event = regime_event;
        }
        hydrology.soil_trouble = hydrology
            .soil_trouble
            .filter(|_| waters.soil_band != crate::world::SoilBand::Good);
        if hydrology.river_band != waters.river_band {
            hydrology.river_band = waters.river_band;
            hydrology.river_event = regime_event;
        }
        hydrology.yesterday = mark;
        (hydrology.soil_swing, hydrology.river_swing) = (swing, swing);
        hydrology.stays = vec![RegimeStay {
            event: regime_event,
            since: mark,
        }];

        let sown = self.latest(|k| matches!(k, EventKind::FieldsSown { .. }));
        let harvest = self.entries().rev().find_map(|(e, event)| match e.told {
            Told::Harvest { kg, .. } => Some((event, i64::from(kg) * 1000)),
            _ => None,
        });
        let mut season_causes = Vec::new();
        for cause in &fields.because {
            if *cause == counts.origin {
                season_causes.extend(&self.world.agriculture.season_causes);
            } else {
                season_causes.push(self.events[cause.index()]);
            }
        }
        let farming = &mut self.world.agriculture;
        farming.stage = fields.stage;
        farming.sown_ha = fields.sown_m2 as f64 / 10_000.0;
        farming.growth = fields.growth as f64 / 1e9;
        farming.standing_grams = fields.standing_g;
        farming.harvested_grams = fields.harvested_g;
        farming.labour_minutes = 0;
        farming.labour_wanted = fields.wanted;
        farming.season_causes = season_causes;
        farming.season_weather = if fields.stage == FieldStage::Growing {
            vec![(regime_event, 1)]
        } else {
            Vec::new()
        };
        farming.last_sowing = sown;
        if let Some((event, grams)) = harvest {
            farming.last_harvest = Some(event);
            farming.last_harvest_grams = grams;
            farming.labour_lost.clear();
        }
    }

    /// Until when the last cold regime lasted, and its event.
    fn last_cold(&self) -> Option<(Tick, EventId)> {
        let mut until = self.counts.tick;
        for (entry, event) in self.entries().rev() {
            if let Told::Weather { regime } = entry.told {
                if regime == Regime::Cold {
                    return Some((until, event));
                }
                until = Tick::from(entry.day) * DAY;
            }
        }
        None
    }

    /// The last one that was logged, which may be from before the counting.
    fn latest(&self, is: impl Fn(&EventKind) -> bool) -> Option<EventId> {
        let mut events = self.world.events.iter().rev();
        events.find(|e| is(&e.kind)).map(|e| e.id)
    }

    fn village(&mut self, homes: &[HouseholdId]) {
        let counts = self.counts;
        let now = counts.tick;
        let market = &counts.market;
        let regime = self.world.weather.regime_event;

        for (n, stock) in counts.stocks.iter().enumerate() {
            let known = &self.world.livings.stocks[n];
            let (scarce, last_won) = (known.scarce, known.last_won);
            let back = |event: Option<EventId>, before: Option<EventId>| {
                event.map(|e| self.event(e, before.unwrap_or(self.looked)))
            };
            let (scarce, last_won) = (back(stock.scarce, scarce), back(stock.last_won, last_won));
            let known = &mut self.world.livings.stocks[n];
            known.grams = stock.grams as f64;
            known.feed = stock.feed as f64 / 1e9;
            known.growth = stock.growth as f64 / 1e9;
            known.taken = stock.in_season;
            known.thinned = (0.0, 0.0);
            known.troubles.clear();
            known.weather = vec![(regime, 1)];
            (known.scarce, known.last_won) = (scarce, last_won);
        }
        let won = self.entries().filter_map(|(entry, event)| {
            let tick = Tick::from(entry.day) * DAY;
            match entry.told {
                Told::Won { kg, .. } if now - tick < YEAR => Some(Recent {
                    tick,
                    amount: i64::from(kg) * 1000,
                    event,
                }),
                _ => None,
            }
        });
        let won: Vec<Recent> = won.collect();
        let livings = &mut self.world.livings;
        livings.hauls.extend(won);
        livings.minutes = [0; 4];
        livings.by_month = market.by_month;
        livings.this_month = market.this_month;
        livings.pace = market.pace;
        livings.covered = market.covered;

        let known = &self.world.economy;
        let store_event = self.event(market.band_event, known.store_event);
        let dear = market.dear;
        let dear = dear.map(|e| self.event(e, known.dear_event.unwrap_or(self.looked)));
        let priced = self.entries().rev().find_map(|(entry, event)| {
            let priced = matches!(entry.told, Told::PriceRose { .. } | Told::PriceFell { .. });
            priced.then_some(event)
        });
        let (come, gone) = self.moves();
        let economy = &mut self.world.economy;
        economy.price = market.price;
        economy.price_logged = market.price_logged;
        economy.price_event = priced.unwrap_or(economy.price_event);
        economy.dear_event = dear;
        economy.days_of_food = market.days_of_food as i32;
        economy.store_band = market.band;
        economy.store_event = store_event;
        economy.mouths_come.extend(come);
        economy.mouths_gone.extend(gone);

        self.ways(homes);
        self.sacred();
    }

    /// More mouths and fewer since the counting began, each month's told by the next
    /// entry about people who came or went.
    fn moves(&self) -> (Vec<Recent>, Vec<Recent>) {
        let (mut come, mut gone) = (Vec::new(), Vec::new());
        let months = &self.counts.moves.months;
        for (ago, net) in (0..months.len()).rev().zip(months) {
            let tick = self.counts.tick - ago as Tick * MONTH;
            if tick <= self.counts.since || *net == 0 {
                continue;
            }
            let more = *net > 0;
            let mut told = self.entries().filter(|(entry, _)| {
                Tick::from(entry.day) * DAY >= tick
                    && match entry.told {
                        Told::Came { .. } | Told::Born { .. } => more,
                        Told::Left { .. } | Told::Starved { .. } | Told::Died { .. } => !more,
                        _ => false,
                    }
            });
            let recent = Recent {
                tick,
                amount: i64::from(net.abs()),
                event: told.next().map_or(self.looked, |(_, event)| event),
            };
            if more { &mut come } else { &mut gone }.push(recent);
        }
        (come, gone)
    }

    fn ways(&mut self, homes: &[HouseholdId]) {
        let counts = self.counts;
        let mut customs = counts.customs.clone();
        for kind in CustomKind::ALL {
            let before = self.world.customs.get(kind).event;
            let custom = &mut customs.held[kind as usize];
            custom.event = self.event(custom.event, before);
        }
        for memory in &mut customs.memories {
            let mut known = self.world.customs.memories.iter();
            let same = known.find(|m| (m.lesson, m.tick) == (memory.lesson, memory.tick));
            match same {
                Some(known) if memory.tick <= counts.since => *memory = *known,
                _ => memory.event = self.events[memory.event.index()],
            }
        }
        self.world.customs = customs;

        let mut built = counts.works.built.clone();
        for work in &mut built {
            let known = self.world.works.get(work.kind, work.nth);
            let (begun, event) = known.map_or((self.looked, self.looked), |k| (k.begun, k.event));
            work.begun = self.event(work.begun, begun);
            work.event = self.event(work.event, event);
        }
        let idea = counts.works.idea.and_then(|idea| {
            if idea.event == counts.origin {
                return self.world.works.idea;
            }
            // Whose it was nobody counted. Somebody stands up for it now.
            let here = homes.iter().take(counts.homes.len());
            let people = here.flat_map(|h| &self.world.household(*h).members);
            let grown = people.filter(|p| self.world.person(**p).occupation.works());
            let grown: Vec<PersonId> = grown.copied().collect();
            let mut dice = self.dice("champion", idea.since);
            (!grown.is_empty()).then(|| Idea {
                person: *dice.pick(&grown),
                event: self.events[idea.event.index()],
                ..idea
            })
        });
        let works = &mut self.world.works;
        (works.built, works.idea) = (built, idea);
        works.labour = 0;
    }

    // ---- the gods ----------------------------------------------------------

    /// What still stands open, and the shrines.
    fn sacred(&mut self) {
        let Some(belief) = self.counts.belief() else {
            return;
        };
        let now = self.counts.tick;
        let opened = self.entries().rev().find_map(|(entry, event)| {
            let opens = |c: &Command| matches!(c, Command::OpenStores { .. });
            matches!(&entry.told, Told::Deed { command, .. } if opens(command)).then_some(event)
        });
        if let Some(event) = opened {
            self.world.powers.open_stores.clear();
            if belief.open_stores > 0 {
                self.world.powers.open_stores.push(OpenStores {
                    until: now + Tick::from(belief.open_stores) * MONTH,
                    given: 0,
                    event,
                });
            }
        }
        let mut shrines = belief.shrines().to_vec();
        for shrine in &mut shrines {
            let gods = self.world.gods.as_ref();
            let known = gods.and_then(|g| g.shrine(shrine.god, shrine.built_of));
            let known = known.map(|(_, s)| (s.begun_by, s.event, s.parted));
            let (begun, event, parted) = known.unwrap_or((self.looked, self.looked, None));
            // Who was taken from it is remembered as long as it is the same one.
            shrine.parted = parted.filter(|_| shrine.begun_by == self.counts.origin);
            shrine.begun_by = self.event(shrine.begun_by, begun);
            shrine.event = self.event(shrine.event, event);
        }
        let deeds: Vec<(God, Tick, EventId)> = self
            .entries()
            .filter_map(|(entry, event)| match entry.told {
                Told::Deed { god, .. } => Some((god, entry.tick(), event)),
                _ => None,
            })
            .collect();
        let forgotten: Vec<(God, EventId)> = self
            .entries()
            .filter_map(|(entry, event)| match entry.told {
                Told::Forgotten { god } => Some((god, event)),
                _ => None,
            })
            .collect();
        let lowered = God::ALL.map(|god| {
            let own = belief.of(god);
            let last = own.trust.lowered.max(own.fear.lowered);
            (last != self.counts.origin).then(|| self.events[last.index()])
        });
        let Some(gods) = &mut self.world.gods else {
            return;
        };
        gods.one_of_many = belief.one_of_many;
        gods.shrines = shrines;
        for god in God::ALL {
            let standing = gods.of_mut(god);
            let deed = deeds.iter().rev().find(|d| d.0 == god);
            standing.last_deed = deed.map(|d| (d.1, d.2)).or(standing.last_deed);
            let lost = forgotten.iter().find(|f| f.0 == god);
            standing.lost = lost.map(|f| f.1).or(standing.lost);
            standing.last_loss = lowered[god as usize].unwrap_or(standing.last_loss);
            if let Some(months) = belief.of(god).empty_months() {
                standing.last_believed = now - Tick::from(months) * MONTH;
            }
        }
    }

    /// Everybody holds so much of each god that the village holds what was counted, and
    /// whoever held more than others still does. Why somebody holds it is what last
    /// moved the village, unless that was before they came.
    fn believe(&mut self) {
        let Some(belief) = self.counts.belief() else {
            return;
        };
        let Some(mut gods) = self.world.gods.take() else {
            return;
        };
        let land = self.counts.homeland;
        let world = &self.world;
        let residents = &world.residents;
        let mut dice = self.dice("what they hold", self.counts.tick);
        let mut held = vec![[[0; 2]; 2]; residents.len()];
        for god in God::ALL {
            for feeling in Feeling::ALL {
                let mut ranks: Vec<(i32, usize)> = residents
                    .iter()
                    .enumerate()
                    .map(|(n, person)| {
                        let luck = dice.below(MAX as usize + 1) as i32;
                        let before = gods.faith(*person, god).map(|f| f.of(feeling));
                        (before.unwrap_or(luck), n)
                    })
                    .collect();
                ranks.sort_unstable();
                let drawn = belief.of(god).mood(feeling).drawn(residents.len());
                for ((_, n), much) in ranks.into_iter().zip(drawn) {
                    held[n][god as usize][feeling as usize] = much;
                }
            }
        }
        let far = |event: EventId| Far { land, event };
        let since = |entry: EventId, came: EventId| {
            let event = self.events[entry.index()];
            (entry != self.counts.origin && event > came).then_some(far(event))
        };
        let believe = |(n, person): (usize, &PersonId)| {
            let origin = world.person(*person).origin;
            let before = gods.faith.get(person).copied();
            let before = before.unwrap_or([Faith::new(0, 0, far(origin)); 2]);
            let now = God::ALL.map(|god| {
                let own = belief.of(god);
                let moods = Feeling::ALL.map(|of| own.mood(of));
                let raised = moods.map(|m| since(m.raised, origin));
                let lowered =
                    moods.map(|m| since(m.lowered, origin).filter(|_| m.lowered > m.raised));
                let held = held[n][god as usize];
                Faith::counted(before[god as usize], held, raised, lowered)
            });
            (*person, now)
        };
        gods.faith = residents.iter().enumerate().map(believe).collect();
        for god in God::ALL {
            let (trust, fear) = gods.mean(god);
            gods.of_mut(god).told = (trust, fear, self.looked);
        }
        gods.judged = world.events.len() as u32;
        self.world.gods = Some(gods);
    }

    // ---- what is found -----------------------------------------------------

    /// Who is short, hungry or weak now. Since when is not recorded.
    fn trouble(&mut self) {
        let counts = self.counts;
        let store = self.world.economy.store_event;
        let causes = [self.looked, store];
        let new = &self.people;
        let who = |soul: &Soul| new.get(&soul.id).copied().unwrap_or(PersonId(soul.id));
        let world = &mut self.world;
        let now = world.tick;
        for home in &counts.homes {
            let Some(soul) = home.souls.first() else {
                continue;
            };
            let id = world.person(who(soul)).household;
            let members = world.household(id).members.clone();
            let mut find = |kind: EventKind, causes: &[EventId], people: &[PersonId]| {
                let events = &mut world.events;
                events.push(now, kind, causes, people, Some(id), true)
            };
            let household = &mut world.households[id.index()];
            if home.short && household.short.is_none() {
                // How much they got when it began nobody counted.
                let what = Lived::WentShort;
                let kind = EventKind::Counted(Told::Lived { what });
                household.short = Some(find(kind, &causes, &members));
            }
            if home.workless && household.workless.is_none() {
                household.workless = Some(find(EventKind::WorkScarce, &causes, &members));
            }
            for soul in &home.souls {
                let who = who(soul);
                let person = &mut world.people[who.index()];
                if soul.hungry && person.hungry.is_none() {
                    person.hungry = Some(find(EventKind::WentHungry, &causes, &[who]));
                }
                if soul.weak && person.weak.is_none() {
                    let mut causes = vec![self.looked];
                    causes.extend(person.hungry);
                    person.weak = Some(find(EventKind::Weakened, &causes, &[who]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dues_keep_their_own_account_when_somebody_looks() {
        let mut far = Unwatched::founded_among(Homeland::Valley, 3, WithGods::Off);
        let counts = &mut far.counts;
        counts.step_years(2);
        let [grams, pence] = [5000, 40];
        counts.market.store_g -= grams;
        counts.food.sent += grams;
        counts.dues.out_g += grams;
        counts.market.treasury += pence;
        counts.money.received += pence;
        counts.dues.in_pence += pence;
        assert_eq!(counts.audit(), Vec::<String>::new());
        let sim = far.look();
        let (food, money) = (&sim.world().food, &sim.world().money);
        assert_eq!(food.balance(Food::Dues), grams);
        assert_eq!(money.balance(Money::Dues), -pence);
        assert_eq!(food.balance(Food::Road), 0);
        assert_eq!(money.balance(Money::Road), 0);
        assert_eq!(sim.world().audit(), Vec::<String>::new());
    }
}
