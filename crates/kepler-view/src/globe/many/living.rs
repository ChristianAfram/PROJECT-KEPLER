//! The world of many as its own thread keeps it: the sim, and what the viewer
//! remembers of it from watching. What leaves here is a [`Snapshot`], and a copy of
//! a village that is walked in ([`Guest`]); what comes in is a [`Pace`], whom to tell
//! about, and what is done in that village.
//!
//! `approximate`, all made up by the viewer: the names of villages (the sim has
//! none: a village is called after the family that led its founders), where a
//! way runs between the middles of two cells, the faint track from a mother to
//! her daughter (the sim keeps no record of the founders' walk: this is the way
//! it would take today), and which events are worth telling. The yearly numbers of people are those the viewer saw go by.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bevy::math::DVec3;
use kepler_sim::clock::{HOUR, MONTH, Tick, YEAR};
use kepler_sim::coarse::found::Why;
use kepler_sim::continent::{Continent, Far};
use kepler_sim::homeland::Homeland;
use kepler_sim::ids::SettlementId;
use kepler_sim::planet::sphere::CellId;
use kepler_sim::planet::ways::Grade;
use kepler_sim::planet::{Planet, RADIUS_KM, SiteId};
use kepler_sim::settlements::{Life, Order, Settlement};
use kepler_sim::{Command, Sim};

use crate::globe::cube::sim;
use crate::globe::places::{Place, Places};

/// How fast the world goes by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    #[default]
    Paused,
    Year,
    Decade,
    Century,
    /// Year by year until a village is founded or left empty, then it stops.
    Until,
}

impl Pace {
    /// Months in a second of the player's time, if the machine keeps up.
    pub fn months_a_second(self) -> f64 {
        match self {
            Self::Paused | Self::Until => 0.0,
            Self::Year => 3.0,
            Self::Decade => 24.0,
            Self::Century => 200.0,
        }
    }
}

/// `Until` gives up after so long with nothing to tell.
const MOST_WAIT_YEARS: u32 = 100;
/// Feed entries kept.
const NEWS_KEPT: usize = 40;
/// Foundings and deaths told of one year, at most, each.
const NEWS_A_YEAR: usize = 2;
/// Points of the line drawn for the way between two neighbouring cells.
pub const WAY_POINTS: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Village {
    /// A unit vector in the planet's frame.
    pub at: DVec3,
    pub height_km: f64,
    pub people: u32,
    /// The land of the first village it descends from.
    pub origin: Homeland,
    pub name: Arc<str>,
    pub mother: Option<u32>,
    pub founded: Tick,
    /// When the last ones left.
    pub over: Option<Tick>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// Kilometres from the planet's middle.
    pub points: [DVec3; WAY_POINTS],
    pub grade: Grade,
}

#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub tick: Tick,
    pub village: u32,
    pub words: String,
}

/// What can be said of one village.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub village: u32,
    pub why: Option<Why>,
    pub founders: u32,
    /// Grams and pence they took along.
    pub food_g: i64,
    pub money: i64,
    pub daughters: Vec<u32>,
    /// How it came to be, the founding first: when, and what in words.
    pub causes: Vec<(Tick, String)>,
    /// Why nobody lives there any more.
    pub end: Vec<(Tick, String)>,
    /// People at each turn of the year since it began.
    pub history: Vec<u32>,
}

#[derive(Debug, Default)]
pub struct Snapshot {
    pub seed: u64,
    pub tick: Tick,
    /// False while the years asked for before the first picture pass.
    pub ready: bool,
    pub pace: Pace,
    /// All that ever were, by number.
    pub villages: Arc<Vec<Village>>,
    /// The living ones, to be named where there is room.
    pub places: Places,
    pub ways: Arc<Vec<Way>>,
    /// The latest last.
    pub news: Arc<Vec<News>>,
    pub page: Option<Page>,
    pub living: u32,
    pub people: u64,
    /// What `Until` stopped for, and how often it has stopped.
    pub stopped: Option<(u32, u32)>,
}

/// The hour at which somebody comes to a village on the first day of a month.
const MORNING: Tick = 11 * HOUR;

/// A village where somebody walks: a copy, good until the month is over. What is done
/// in it is done here as well, at the same minute, so the two stay one.
#[derive(Clone, Debug)]
pub struct Guest {
    pub village: u32,
    pub site: SiteId,
    pub sim: Sim,
    /// The last minute it may be lived to alone.
    pub until: Tick,
}

/// The seed from the one asked for on whose planet four villages find room.
pub fn roomy(seed: u64) -> (u64, Continent) {
    (seed..)
        .find_map(|s| Continent::new(Planet::new(s)).map(|c| (s, c)))
        .expect("some planet has room")
}

pub struct Living {
    pub seed: u64,
    pub continent: Continent,
    pub pace: Pace,
    pub watched: Option<u32>,
    threads: usize,
    /// Months owed by the pace and not yet lived.
    owed: f64,
    names: Vec<Arc<str>>,
    taken: BTreeSet<Arc<str>>,
    origins: Vec<Homeland>,
    over: Vec<bool>,
    history: Vec<Vec<u32>>,
    news: Arc<Vec<News>>,
    stopped: Option<(u32, u32)>,
    waited: u32,
    heights: BTreeMap<u32, f64>,
    lines: BTreeMap<(CellId, CellId, Option<u32>, Option<u32>), [DVec3; WAY_POINTS]>,
    /// The cells from a mother village to her daughter, found once.
    walks: BTreeMap<(SiteId, SiteId), Vec<CellId>>,
    /// Left by whoever walked there; counted again when the month is over.
    left: BTreeSet<u32>,
}

impl Living {
    pub fn new(seed: u64, continent: Continent, threads: usize) -> Self {
        let mut living = Self {
            seed,
            continent,
            pace: Pace::Paused,
            watched: None,
            threads,
            owed: 0.0,
            names: Vec::new(),
            taken: BTreeSet::new(),
            origins: Vec::new(),
            over: Vec::new(),
            history: Vec::new(),
            news: Arc::default(),
            stopped: None,
            waited: 0,
            heights: BTreeMap::new(),
            lines: BTreeMap::new(),
            walks: BTreeMap::new(),
            left: BTreeSet::new(),
        };
        living.take_note();
        living.record();
        living
    }

    pub fn tick(&self) -> Tick {
        self.continent.tick()
    }

    pub fn set_pace(&mut self, pace: Pace) {
        if pace != self.pace {
            self.pace = pace;
            self.owed = 0.0;
            self.waited = 0;
        }
    }

    /// Live what so many seconds of the player's time ask for, at most up to
    /// the next turn of the year. Whether anything happened.
    pub fn pass(&mut self, seconds: f64) -> bool {
        let to_turn = ((YEAR - self.tick().rem_euclid(YEAR)) / MONTH) as u32;
        match self.pace {
            Pace::Paused => false,
            Pace::Until => {
                let (known, dead) = (self.names.len(), self.dead());
                self.months(to_turn);
                self.waited += 1;
                let died = self.dead() > dead;
                if self.names.len() > known || died || self.waited >= MOST_WAIT_YEARS {
                    let what = if self.names.len() > known {
                        Some(known as u32)
                    } else {
                        self.news.last().filter(|_| died).map(|n| n.village)
                    };
                    let times = self.stopped.map_or(0, |s| s.1);
                    self.stopped = what.map(|v| (v, times + 1)).or(self.stopped);
                    self.set_pace(Pace::Paused);
                }
                true
            }
            pace => {
                let rate = pace.months_a_second();
                // What the machine cannot keep up with is let go.
                self.owed = (self.owed + rate * seconds).min(rate.max(12.0));
                let due = (self.owed + 1e-9).floor() as u32;
                let lived = due.min(to_turn);
                self.owed -= f64::from(lived);
                self.months(lived);
                lived > 0
            }
        }
    }

    fn dead(&self) -> usize {
        self.over.iter().filter(|o| **o).count()
    }

    /// Let exactly so many months pass.
    pub fn months(&mut self, months: u32) {
        let mut left = months;
        while left > 0 {
            let to_turn = ((YEAR - self.tick().rem_euclid(YEAR)) / MONTH) as u32;
            let step = if self.left.is_empty() {
                left.min(to_turn)
            } else {
                1
            };
            self.continent.advance_months(step, self.threads);
            for village in std::mem::take(&mut self.left) {
                self.continent.apply(Order::LookAway(SettlementId(village)));
            }
            left -= step;
            if step == to_turn {
                self.take_note();
                self.record();
            }
        }
    }

    // ---- walking in a village ----------------------------------------------

    /// Somebody comes to a village, at the minute to which any other has been walked in
    /// this month. The world stands meanwhile. `None` if nobody lives there.
    pub fn open(&mut self, village: u32) -> Option<Guest> {
        self.set_pace(Pace::Paused);
        let id = SettlementId(village);
        self.left.remove(&village);
        self.continent.apply(Order::Look(id));
        let ahead = self.continent.villages().iter().map(Settlement::ahead);
        let minute = ahead.max().filter(|m| *m > 0).unwrap_or(MORNING);
        self.continent.run_ahead(id, minute);
        self.guest(village)
    }

    fn guest(&self, village: u32) -> Option<Guest> {
        let settlement = self.continent.villages().get(village as usize)?;
        let Life::Full(sim) = &settlement.life else {
            return None;
        };
        Some(Guest {
            village,
            site: settlement.site,
            sim: sim.as_ref().clone(),
            until: sim.world().tick - settlement.ahead() + MONTH - 1,
        })
    }

    /// Whether it lives up to `minute`, of its own clock and within the month.
    fn walk_to(&mut self, village: u32, minute: Tick) {
        let begun = minute.div_euclid(MONTH) * MONTH;
        self.continent
            .run_ahead(SettlementId(village), minute - begun);
    }

    /// A power is used there at that minute.
    pub fn give(&mut self, village: u32, minute: Tick, command: Command) {
        self.walk_to(village, minute);
        self.continent
            .apply(Order::Give(SettlementId(village), command));
    }

    /// The month is over there: all others live it too, and it goes on with what has
    /// come from them.
    pub fn turn(&mut self, village: u32) -> Option<Guest> {
        self.months(1);
        self.guest(village)
    }

    /// Whoever walked there leaves. It stays as it is until the month is over.
    pub fn leave(&mut self, village: u32, minute: Tick) {
        self.walk_to(village, minute);
        self.left.insert(village);
    }

    /// Name the villages not seen before and tell what is worth it.
    fn take_note(&mut self) {
        let tick = self.continent.tick();
        let mut died = Vec::new();
        for (n, village) in self.continent.villages().iter().enumerate() {
            if n < self.over.len() && village.over.is_some() && !self.over[n] {
                self.over[n] = true;
                died.push(n);
            }
        }
        let mut born = Vec::new();
        for n in self.names.len()..self.continent.villages().len() {
            let village = &self.continent.villages()[n];
            let origin = match village.mother {
                Some(mother) => self.origins[mother.index()],
                None => self
                    .continent
                    .planet()
                    .site(village.site)
                    .map_or(Homeland::Valley, |s| s.homeland),
            };
            let name = self.name_for(village, origin);
            self.taken.insert(name.clone());
            self.names.push(name);
            self.origins.push(origin);
            self.over.push(village.over.is_some());
            self.history.push(Vec::new());
            if village.mother.is_some() {
                born.push(n);
            }
        }
        if died.is_empty() && born.is_empty() {
            return;
        }
        let mut news = Vec::new();
        for n in died.iter().take(NEWS_A_YEAR) {
            news.push(News {
                tick,
                village: *n as u32,
                words: format!("{} stands empty", self.names[*n]),
            });
        }
        // Of a year's foundings the telling ones, not the first to hand.
        let total = self.names.len();
        born.sort_by_key(|n| {
            let why = self.continent.villages()[*n]
                .founded
                .as_ref()
                .map(|f| f.why);
            let hard = matches!(why, Some(Why::Hunger | Why::Quarrel));
            (!milestone(n + 1), !hard, *n)
        });
        for n in born.iter().take(NEWS_A_YEAR) {
            let Some(founding) = &self.continent.villages()[*n].founded else {
                continue;
            };
            // Once villages are many, only what stands out.
            let stands_out = milestone(n + 1) || matches!(founding.why, Why::Hunger | Why::Quarrel);
            if total > 24 && !stands_out {
                continue;
            }
            let (name, mother) = (&self.names[*n], &self.names[founding.mother.index()]);
            let words = match founding.why {
                _ if milestone(n + 1) => format!("{name}, the {}th village", n + 1),
                Why::Hunger => format!("Hunger drove people of {mother} to found {name}"),
                Why::Quarrel => format!("A quarrel in {mother}: some left and founded {name}"),
                _ => format!("{name} founded from {mother}"),
            };
            news.push(News {
                tick,
                village: *n as u32,
                words,
            });
        }
        let all = Arc::make_mut(&mut self.news);
        all.extend(news);
        let extra = all.len().saturating_sub(NEWS_KEPT);
        all.drain(..extra);
    }

    fn record(&mut self) {
        for (n, village) in self.continent.villages().iter().enumerate() {
            if village.over.is_none() {
                self.history[n].push(village.life.residents().max(0) as u32);
            } else if self.history[n].last().is_some_and(|p| *p > 0) {
                self.history[n].push(0);
            }
        }
    }

    fn name_for(&self, village: &Settlement, origin: Homeland) -> Arc<str> {
        let family = village
            .founded
            .as_ref()
            .and_then(|f| f.homes.first()?.people.first())
            .map(|p| p.surname.as_str());
        let Some(family) = family else {
            let first = match origin {
                Homeland::Valley => "First Valley",
                Homeland::Desert => "First Oasis",
                Homeland::Woods => "First Wood",
                Homeland::Snow => "First Fell",
            };
            return first.into();
        };
        let free = |name: &str| !self.taken.contains(name);
        if free(family) {
            return family.into();
        }
        let before = ["New ", "Upper ", "Nether ", "Far ", "Little ", "Old "];
        let after = [" Water", " Field", " Wood", " Ford", " Hill", " End"];
        let turn = self.names.len();
        let tried = (0..before.len())
            .map(|k| format!("{}{family}", before[(k + turn) % before.len()]))
            .chain(
                (0..after.len()).map(|k| format!("{family}{}", after[(k + turn) % after.len()])),
            );
        tried
            .into_iter()
            .find(|name| free(name))
            .unwrap_or_else(|| format!("{family} {}", turn + 1))
            .into()
    }

    fn surface_km(&self, p: DVec3) -> f64 {
        self.continent.planet().relief(sim(p)).surface / 1_000.0
    }

    pub fn snapshot(&mut self, ready: bool) -> Snapshot {
        let mut villages = Vec::with_capacity(self.names.len());
        let mut places = Vec::new();
        let (mut living, mut people) = (0, 0);
        for n in 0..self.continent.villages().len() {
            let v = &self.continent.villages()[n];
            let (site, mother, over) = (v.site, v.mother, v.over);
            let founded = v.founded.as_ref().map_or(0, |f| f.tick);
            let heads = if over.is_some() {
                0
            } else {
                v.life.residents().max(0) as u32
            };
            let Some(at) = self
                .continent
                .planet()
                .site(site)
                .map(|s| DVec3::from(s.place))
            else {
                continue;
            };
            let height_km = match self.heights.get(&site.0) {
                Some(h) => *h,
                None => {
                    let h = self.surface_km(at);
                    self.heights.insert(site.0, h);
                    h
                }
            };
            if over.is_none() {
                living += 1;
                people += u64::from(heads);
                places.push(Place {
                    at,
                    height_km,
                    size: heads as f32,
                    name: self.names[n].to_string(),
                    site: Some(site),
                    village: Some(n as u32),
                });
            }
            villages.push(Village {
                at,
                height_km,
                people: heads,
                origin: self.origins[n],
                name: self.names[n].clone(),
                mother: mother.map(|m| m.0),
                founded,
                over,
            });
        }
        let ways = Arc::new(self.ways(&villages));
        Snapshot {
            seed: self.seed,
            tick: self.tick(),
            ready,
            pace: self.pace,
            villages: Arc::new(villages),
            places: Places::new(places),
            ways,
            news: self.news.clone(),
            page: self.watched.and_then(|v| self.page(v)),
            living,
            people,
            stopped: self.stopped,
        }
    }

    fn ways(&mut self, villages: &[Village]) -> Vec<Way> {
        let planet = self.continent.planet();
        // A way ends at the village where there is one in the cell.
        let mut at_cell: BTreeMap<CellId, u32> = BTreeMap::new();
        for (n, v) in self.continent.villages().iter().enumerate() {
            if v.over.is_none()
                && let Some(site) = planet.site(v.site)
            {
                at_cell.entry(site.cell).or_insert(n as u32);
            }
        }
        // The founders' walk, faint, and over it whatever the sim has trodden.
        let mut links = BTreeMap::new();
        let all = self.continent.villages();
        for daughter in all.iter().filter(|v| v.over.is_none()) {
            let Some(mother) = daughter.mother.map(|m| &all[m.index()]) else {
                continue;
            };
            if mother.over.is_some() {
                continue;
            }
            let walk = self
                .walks
                .entry((mother.site, daughter.site))
                .or_insert_with(|| {
                    let found = self
                        .continent
                        .ways()
                        .way(planet, mother.site, daughter.site);
                    found.map_or_else(Vec::new, |journey| journey.cells)
                });
            for step in walk.windows(2) {
                let link = (step[0].min(step[1]), step[0].max(step[1]));
                links.insert(link, Grade::Faint);
            }
        }
        let history = &self.continent.ways().history().ways;
        links.extend(history.iter().map(|(link, way)| (*link, way.grade)));
        let mut ways = Vec::with_capacity(links.len());
        let mut made = Vec::new();
        for ((a, b), grade) in &links {
            let (va, vb) = (at_cell.get(a).copied(), at_cell.get(b).copied());
            let key = (*a, *b, va, vb);
            let points = match self.lines.get(&key) {
                Some(points) => *points,
                None => {
                    let node = |c: CellId, v: Option<u32>| match v {
                        Some(v) => villages[v as usize].at,
                        None => jittered(planet, c),
                    };
                    let (from, to) = (node(*a, va), node(*b, vb));
                    let side = from.cross(to).normalize_or_zero();
                    let bend = (scatter(a.0 ^ b.0.rotate_left(16)) - 0.5) * from.distance(to) * 0.3;
                    let points = std::array::from_fn(|k| {
                        let t = k as f64 / (WAY_POINTS - 1) as f64;
                        let bow = (std::f64::consts::PI * t).sin() * bend;
                        let d = (from.lerp(to, t) + side * bow).normalize();
                        d * (RADIUS_KM + planet.relief(sim(d)).surface / 1_000.0)
                    });
                    made.push((key, points));
                    points
                }
            };
            ways.push(Way {
                points,
                grade: *grade,
            });
        }
        self.lines.extend(made);
        ways
    }

    fn told(&self, watched: u32, chain: &[Far]) -> Vec<(Tick, String)> {
        chain
            .iter()
            .filter_map(|far| {
                let (tick, words) = self.continent.tell(*far)?;
                let words = if far.village.0 == watched {
                    capitalised(&words)
                } else {
                    let there = self.names.get(far.village.index())?;
                    format!("In {there}, {words}")
                };
                Some((tick, words))
            })
            .collect()
    }

    pub fn page(&self, id: u32) -> Option<Page> {
        let settlement = self.continent.villages().get(id as usize)?;
        let causes = self.continent.how_founded(SettlementId(id));
        let mut told = self.told(id, &causes);
        // Its own first line says only that people came to the land.
        if let (Some(_), Some(first)) = (&settlement.founded, told.first_mut()) {
            first.1 = format!("{} was founded", self.names.get(id as usize)?);
        }
        let mut end = Vec::new();
        if let Some(past) = settlement.over.and_then(|_| settlement.end()) {
            let mut at = Far {
                village: SettlementId(id),
                past,
            };
            end.push(at);
            while let Some(cause) = self.continent.causes(at).first().copied() {
                // Back to where it began says nothing new.
                if causes.contains(&cause) || end.len() >= 4 {
                    break;
                }
                end.push(cause);
                at = cause;
            }
        }
        let founding = settlement.founded.as_deref();
        Some(Page {
            village: id,
            why: founding.map(|f| f.why),
            founders: founding.map_or(0, |f| f.people().count() as u32),
            food_g: founding.map_or(0, |f| f.food()),
            money: founding.map_or(0, |f| f.money()),
            daughters: self
                .continent
                .villages()
                .iter()
                .filter(|v| v.mother == Some(SettlementId(id)))
                .map(|v| v.id.0)
                .collect(),
            causes: told,
            end: self.told(id, &end),
            history: self.history.get(id as usize)?.clone(),
        })
    }
}

/// The 10th, 25th, 50th and every hundredth village.
fn milestone(n: usize) -> bool {
    matches!(n, 10 | 25 | 50) || n.is_multiple_of(100)
}

fn capitalised(words: &str) -> String {
    let mut letters = words.chars();
    letters
        .next()
        .map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

/// 0 to 1, the same for the same number.
fn scatter(n: u32) -> f64 {
    f64::from(n.wrapping_mul(2_654_435_761) >> 8) / f64::from(1u32 << 24)
}

/// Off the middle of a cell, so that ways do not run on a lattice.
fn jittered(planet: &Planet, c: CellId) -> DVec3 {
    let centre = DVec3::from(planet.sphere.centre(c));
    let east = DVec3::Z.cross(centre).normalize_or(DVec3::X);
    let north = centre.cross(east);
    let turn = scatter(c.0) * std::f64::consts::TAU;
    let far = scatter(c.0 ^ 0x5a5a) * 8.0 / RADIUS_KM;
    (centre + (east * turn.cos() + north * turn.sin()) * far).normalize()
}
