//! Who has settled where, and the ways that their going has made.
//!
//! Nobody plans a road here. Every load that goes from one village to another
//! treads the ground between each two cells on its way; what is trodden often
//! becomes a track, a path and a road, on which all who pass go faster, so that
//! others turn to it. What nobody uses grows over.
//!
//! The [`History`] is not from the seed and belongs in a save. All else in
//! [`Ways`] follows from it and the planet.
//!
//! `approximate`: a way joins the middles of cells some 19 km apart. Loads are
//! reckoned once a year, and a route looks for a better way every [`RETHINK`]
//! years.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::grain::Queue;
use super::sites::{Site, SiteId};
use super::sphere::{CellId, Sphere};
use super::travel::{Journey, Step, nudge};
use super::{Planet, VERSION};
use crate::clock::{Tick, YEAR};
use crate::planet::Flow;
use crate::world::StateHash;

/// Villages know each other up to so many days on foot, the shorter way counted.
pub const REACH_DAYS: f64 = 5.0;
/// What a way can be shorter from door to door than between the middles of cells.
const DOORS_DAYS: f64 = 2.0;
/// Share of a way's use that is left after a year.
const KEPT: f64 = 0.9;
/// Below this use nothing is left to be seen.
const GONE: f64 = 1.0;
/// A way falls back when its use is less than this share of what made it.
const FALLS: f64 = 0.5;
/// Years after which those who go a route look for a better way.
pub const RETHINK: i64 = 20;
/// Years after which a route that nobody goes is forgotten.
const FORGOTTEN: i64 = 30;
/// Beams over a stream, and stone piers in a river.
const STREAM_BRIDGE_PENCE: i64 = 4_000;
const RIVER_BRIDGE_PENCE: i64 = 70_000;
/// Routes named as the makers of a way.
const MAKERS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Grade {
    /// Bent grass: known to those who went there, no help to others.
    Faint,
    /// Walked bare.
    Track,
    /// Wide enough for a laden beast.
    Path,
    /// Firm enough for carts.
    Road,
}

impl Grade {
    /// Times as fast as over open land.
    pub fn speed(self) -> f64 {
        match self {
            Self::Faint => 1.0,
            Self::Track => 1.15,
            Self::Path => 1.4,
            Self::Road => 1.9,
        }
    }

    /// Use that makes such a way. A load every month comes to 120 in the end.
    pub fn takes(self) -> f64 {
        match self {
            Self::Faint => 0.0,
            Self::Track => 20.0,
            Self::Path => 80.0,
            Self::Road => 400.0,
        }
    }

    fn after(self, used: f64) -> Self {
        let mut grade = Self::Faint;
        for next in [Self::Track, Self::Path, Self::Road] {
            let share = if next <= self { FALLS } else { 1.0 };
            if used >= next.takes() * share {
                grade = next;
            }
        }
        grade
    }
}

/// How a way gets over the rivers of its two cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Crossing {
    /// A place known to be shallow.
    Ford,
    /// Over a river too wide for a bridge.
    Ferry,
    /// Built by somebody: see [`Ways::build_bridge`].
    Bridge,
}

impl Crossing {
    /// Share of the time that it takes without.
    fn takes(self) -> f64 {
        match self {
            Self::Ford => 0.7,
            Self::Ferry => 0.4,
            Self::Bridge => 0.1,
        }
    }
}

/// Two neighbouring cells, the lower number first.
pub type Link = (CellId, CellId);
/// Two villages, the lower number first.
pub type Pair = (SiteId, SiteId);

fn link(a: CellId, b: CellId) -> Link {
    (a.min(b), a.max(b))
}

/// The way between two neighbouring cells.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Way {
    pub grade: Grade,
    /// When it became what it is.
    pub since: Tick,
    /// Loads that went here, those of past years counted less and less.
    pub used: f64,
    pub last_used: Tick,
    pub crossing: Option<Crossing>,
}

/// What goes to and fro between two villages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Route {
    /// From the village with the lower number to the other.
    pub cells: Vec<CellId>,
    /// Days in this direction, and back.
    pub there: f64,
    pub back: f64,
    /// Of its poorest stretch. A route within one cell needs no way.
    pub grade: Grade,
    pub opened: Tick,
    pub last_used: Tick,
    /// Loads since the last reckoning.
    pub loads: f64,
}

/// All that cannot be made again from the planet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct History {
    seed: u64,
    version: u32,
    pub settled: BTreeMap<SiteId, Tick>,
    pub routes: BTreeMap<Pair, Route>,
    pub ways: BTreeMap<Link, Way>,
    /// When the loads were last reckoned.
    pub reckoned: Tick,
}

/// Another village, on foot over open land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub site: SiteId,
    /// Days there, and days back.
    pub days: f64,
    pub back: f64,
}

/// A bridge that somebody has a use for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wanted {
    pub link: Link,
    /// Whose loads go there most.
    pub by: Pair,
    /// Of all, in a year.
    pub loads: f64,
    /// For each of them, one way.
    pub saves_days: f64,
    pub pence: i64,
}

/// A place where nobody lives.
#[derive(Clone, Copy, Debug)]
pub struct Free<'p> {
    pub site: &'p Site,
    pub days: f64,
}

/// A way that has become better or worse.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub link: Link,
    pub from: Grade,
    pub to: Grade,
    pub used: f64,
    /// When somebody last went there; long ago is why a way fades.
    pub last_used: Tick,
    /// Those who carried most over it since the last reckoning, with their loads.
    pub by: Vec<(Pair, f64)>,
}

/// Places within so many days of a village, with the days there.
#[derive(Clone, Debug)]
struct Known {
    within: f64,
    places: Vec<(SiteId, f64)>,
}

#[derive(Clone, Debug)]
pub struct Ways {
    history: History,
    near: BTreeMap<SiteId, Vec<Near>>,
    /// Places around the villages that have asked for a free one.
    known: BTreeMap<SiteId, Known>,
    /// Days between two neighbouring cells, the mean of up and down, over open
    /// land and with the ways of today. Six places for every cell.
    open: Vec<f64>,
    today: Vec<f64>,
    search: Search,
}

/// The planet's cells as far as a search has come.
#[derive(Clone, Debug)]
struct Search {
    days: Vec<f64>,
    back: Vec<u32>,
    /// In the order in which they were first seen.
    touched: Vec<CellId>,
}

impl Search {
    fn new(cells: usize) -> Self {
        Self {
            days: vec![f64::INFINITY; cells],
            back: vec![u32::MAX; cells],
            touched: Vec::new(),
        }
    }

    fn run(&mut self, on: &Sphere, costs: &[f64], from: CellId, to: Option<CellId>, most: f64) {
        for c in self.touched.drain(..) {
            self.days[c.index()] = f64::INFINITY;
        }
        let mut queue = Queue::default();
        self.days[from.index()] = 0.0;
        self.touched.push(from);
        queue.push(0.0, from.index());
        while let Some((now, i)) = queue.pop() {
            let c = CellId(i as u32);
            if now > self.days[i] {
                continue;
            }
            if Some(c) == to {
                break;
            }
            for (m, cost) in on.neighbours(c).iter().zip(&costs[6 * i..]) {
                let j = m.index();
                let next = now + cost;
                if next < self.days[j] && next <= most {
                    if self.days[j] == f64::INFINITY {
                        self.touched.push(*m);
                    }
                    self.days[j] = next;
                    self.back[j] = c.0;
                    queue.push(next, j);
                }
            }
        }
    }

    /// The way from where the search began.
    fn way_to(&self, from: CellId, to: CellId) -> Option<Vec<CellId>> {
        if !self.days[to.index()].is_finite() {
            return None;
        }
        let mut cells = vec![to];
        let mut at = to;
        while at != from {
            at = CellId(self.back[at.index()]);
            cells.push(at);
        }
        cells.reverse();
        Some(cells)
    }
}

/// So that days are the same from whichever village they were first reckoned.
fn rounded(days: f64) -> f64 {
    (days * 1e6).round() / 1e6
}

impl Ways {
    /// Nobody lives anywhere yet.
    pub fn new(planet: &Planet) -> Self {
        let mut open = vec![f64::INFINITY; 6 * planet.sphere.len()];
        for c in planet.sphere.cells().filter(|c| planet.is_land(*c)) {
            for (k, m) in planet.sphere.neighbours(c).iter().enumerate() {
                open[6 * c.index() + k] = days_over(planet, link(c, *m), None);
            }
        }
        Self {
            history: History {
                seed: planet.seed,
                version: VERSION,
                settled: BTreeMap::new(),
                routes: BTreeMap::new(),
                ways: BTreeMap::new(),
                reckoned: 0,
            },
            near: BTreeMap::new(),
            known: BTreeMap::new(),
            today: open.clone(),
            open,
            search: Search::new(planet.sphere.len()),
        }
    }

    /// As it was when the history was saved.
    pub fn from_history(planet: &Planet, history: History) -> Result<Self, String> {
        if (history.seed, history.version) != (planet.seed, VERSION) {
            return Err(format!(
                "these ways belong to planet {} of version {}, not to {} of version {VERSION}",
                history.seed, history.version, planet.seed
            ));
        }
        let mut ways = Self::new(planet);
        for (at, way) in &history.ways {
            set_cost(&mut ways.today, planet, *at, Some(way))?;
        }
        ways.history = history;
        let settled: Vec<SiteId> = ways.history.settled.keys().copied().collect();
        for id in settled {
            let site = planet.site(id).ok_or_else(|| format!("there is no {id}"))?;
            let near = ways.look_around(planet, site);
            ways.near.insert(id, near);
        }
        Ok(ways)
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn hash(&self) -> StateHash {
        let bytes = postcard::to_stdvec(&self.history).expect("ways serialise");
        StateHash(*blake3::hash(&bytes).as_bytes())
    }

    // ---- villages ----------------------------------------------------------

    pub fn is_settled(&self, site: SiteId) -> bool {
        self.history.settled.contains_key(&site)
    }

    /// Somebody settles here. `false` if there is no such place or it is taken.
    pub fn settle(&mut self, planet: &Planet, site: SiteId, now: Tick) -> bool {
        let Some(place) = planet.site(site) else {
            return false;
        };
        if self.is_settled(site) {
            return false;
        }
        let near = self.look_around(planet, place);
        for other in &near {
            if let Some(theirs) = self.near.get_mut(&other.site) {
                let me = Near {
                    site,
                    days: other.back,
                    back: other.days,
                };
                let at = theirs.partition_point(|n| before(n, &me).is_lt());
                theirs.insert(at, me);
            }
        }
        self.near.insert(site, near);
        self.history.settled.insert(site, now);
        true
    }

    /// The village falls empty. The ways to it stay until they are grown over.
    pub fn abandon(&mut self, site: SiteId) -> bool {
        if self.history.settled.remove(&site).is_none() {
            return false;
        }
        self.known.remove(&site);
        for other in self.near.remove(&site).unwrap_or_default() {
            if let Some(theirs) = self.near.get_mut(&other.site) {
                theirs.retain(|n| n.site != site);
            }
        }
        self.history
            .routes
            .retain(|(a, b), _| *a != site && *b != site);
        true
    }

    /// Villages that can be reached in so many days, at most [`REACH_DAYS`], the
    /// nearest first.
    pub fn neighbours(&self, site: SiteId, days: f64) -> &[Near] {
        let near = self.near.get(&site).map_or(&[][..], Vec::as_slice);
        &near[..near.partition_point(|n| n.days <= days)]
    }

    fn look_around(&mut self, planet: &Planet, site: &Site) -> Vec<Near> {
        let most = REACH_DAYS + DOORS_DAYS;
        let from = site.cell;
        self.search
            .run(&planet.sphere, &self.open, from, None, most);
        let settled = &self.history.settled;
        let mut near = Vec::new();
        for c in &self.search.touched {
            for other in planet.sites_in(*c) {
                if other.id == site.id || !settled.contains_key(&other.id) {
                    continue;
                }
                let Some(cells) = self.search.way_to(from, *c) else {
                    continue;
                };
                let (days, back) = both_ways(planet, site, other, cells, |_| None);
                if days.min(back) <= REACH_DAYS {
                    near.push(Near {
                        site: other.id,
                        days,
                        back,
                    });
                }
            }
        }
        near.sort_by(before);
        near
    }

    /// Places nobody has taken within so many days on foot, the best first. Poorer
    /// ones come after all good ones. What lies around a village never changes, so it
    /// is looked for once.
    pub fn free_sites<'p>(&mut self, planet: &'p Planet, from: SiteId, days: f64) -> Vec<Free<'p>> {
        let known = self.known.get(&from).filter(|k| k.within == days);
        if known.is_none() {
            let places = self.places_around(planet, from, days);
            let within = days;
            self.known.insert(from, Known { within, places });
        }
        let places = self.known.get(&from).map_or(&[][..], |k| &k.places);
        let free = places.iter().filter(|p| !self.is_settled(p.0));
        let there = free.filter_map(|(id, days)| {
            Some(Free {
                site: planet.site(*id)?,
                days: *days,
            })
        });
        there.collect()
    }

    /// All within so many days, taken or not, in the order of [`Ways::free_sites`].
    fn places_around(&mut self, planet: &Planet, from: SiteId, days: f64) -> Vec<(SiteId, f64)> {
        let Some(site) = planet.site(from) else {
            return Vec::new();
        };
        let most = days + DOORS_DAYS;
        self.search
            .run(&planet.sphere, &self.open, site.cell, None, most);
        let mut places = Vec::new();
        for c in &self.search.touched {
            for there in planet.sites_in(*c).filter(|s| s.id != from) {
                let Some(cells) = self.search.way_to(site.cell, *c) else {
                    continue;
                };
                let (days_there, _) = both_ways(planet, site, there, cells, |_| None);
                if days_there <= days {
                    places.push((there.score(), there.id, days_there));
                }
            }
        }
        places.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        places.into_iter().map(|(_, id, days)| (id, days)).collect()
    }

    // ---- going there -------------------------------------------------------

    /// The way between two places with the roads of today. Two villages that deal
    /// with each other go the way they are used to.
    pub fn way(&self, planet: &Planet, from: SiteId, to: SiteId) -> Option<Journey> {
        let (a, b) = (planet.site(from)?, planet.site(to)?);
        let pair = (from.min(to), from.max(to));
        let cells = if let Some(route) = self.history.routes.get(&pair) {
            let mut cells = route.cells.clone();
            if from > to {
                cells.reverse();
            }
            cells
        } else {
            let mut search = Search::new(planet.sphere.len());
            let most = f64::INFINITY;
            search.run(&planet.sphere, &self.today, a.cell, Some(b.cell), most);
            search.way_to(a.cell, b.cell)?
        };
        Some(planet.journey(a.place, b.place, cells, |x, y, km| {
            step_on(planet.step(x, y, km), self.history.ways.get(&link(x, y)))
        }))
    }

    /// The way that loads go from one village to another: its days, and the grade of
    /// its poorest stretch.
    pub fn route(&self, from: SiteId, to: SiteId) -> Option<(f64, Grade)> {
        let route = self.history.routes.get(&(from.min(to), from.max(to)))?;
        let days = if from < to { route.there } else { route.back };
        Some((days, route.grade))
    }

    /// Loads go from one village to another. Gives the days it takes; `None` if
    /// one of them is empty or no way leads there.
    pub fn carry(
        &mut self,
        planet: &Planet,
        from: SiteId,
        to: SiteId,
        loads: f64,
        now: Tick,
    ) -> Option<f64> {
        let pair = (from.min(to), from.max(to));
        if let Some(route) = self.history.routes.get_mut(&pair) {
            route.loads += loads;
            route.last_used = now;
            return Some(if from < to { route.there } else { route.back });
        }
        if from == to || !self.is_settled(from) || !self.is_settled(to) {
            return None;
        }
        let (cells, there, back) = self.plan(planet, pair)?;
        let grade = poorest(&cells, &self.history.ways);
        let route = Route {
            cells,
            there,
            back,
            grade,
            opened: now,
            last_used: now,
            loads,
        };
        self.history.routes.insert(pair, route);
        Some(if from < to { there } else { back })
    }

    /// The best way of today between two villages, and its days there and back.
    fn plan(&mut self, planet: &Planet, pair: Pair) -> Option<(Vec<CellId>, f64, f64)> {
        let (a, b) = (planet.site(pair.0)?, planet.site(pair.1)?);
        let (sphere, most) = (&planet.sphere, f64::INFINITY);
        self.search
            .run(sphere, &self.today, a.cell, Some(b.cell), most);
        let cells = self.search.way_to(a.cell, b.cell)?;
        let ways = &self.history.ways;
        let (there, back) = both_ways(planet, a, b, cells.clone(), |l| ways.get(&l));
        Some((cells, there, back))
    }

    // ---- what use makes of them --------------------------------------------

    /// Reckons the loads of a year: ways grow, fade and are given up. To be called
    /// once a year; does nothing if less has passed.
    pub fn reckon(&mut self, planet: &Planet, now: Tick) -> Vec<Change> {
        let years = (now - self.history.reckoned) / YEAR;
        if years < 1 {
            return Vec::new();
        }
        self.history.reckoned += years * YEAR;
        let History { routes, ways, .. } = &mut self.history;
        for way in ways.values_mut() {
            // After a few hundred years nothing is left anyway.
            for _ in 0..years.min(500) {
                way.used *= KEPT;
            }
        }
        for route in routes.values().filter(|r| r.loads > 0.0) {
            for step in route.cells.windows(2) {
                let way = ways.entry(link(step[0], step[1])).or_insert(Way {
                    grade: Grade::Faint,
                    since: now,
                    used: 0.0,
                    last_used: route.last_used,
                    crossing: None,
                });
                way.used += route.loads;
                way.last_used = way.last_used.max(route.last_used);
            }
        }

        let mut changes: BTreeMap<Link, Change> = BTreeMap::new();
        for (at, way) in ways.iter_mut() {
            let grade = way.grade.after(way.used);
            if grade == way.grade {
                continue;
            }
            let change = Change {
                link: *at,
                from: way.grade,
                to: grade,
                used: way.used,
                last_used: way.last_used,
                by: Vec::new(),
            };
            changes.insert(*at, change);
            way.grade = grade;
            way.since = now;
            way.crossing = way.crossing.max(trodden(planet, *at, grade));
            if grade == Grade::Faint {
                way.crossing = None;
            }
            for (a, b) in [*at, (at.1, at.0)] {
                if let Some(k) = slot(&planet.sphere, a, b) {
                    self.today[k] = days_over(planet, *at, Some(way));
                }
            }
        }
        ways.retain(|_, way| way.used >= GONE);
        routes.retain(|_, r| now - r.last_used < FORGOTTEN * YEAR);

        let year = now / YEAR;
        let mut again = Vec::new();
        for (pair, route) in routes.iter_mut() {
            let mut other_days = false;
            if !changes.is_empty() {
                for step in route.cells.windows(2) {
                    if let Some(change) = changes.get_mut(&link(step[0], step[1])) {
                        other_days = true;
                        if route.loads > 0.0 {
                            change.by.push((*pair, route.loads));
                        }
                    }
                }
            }
            route.loads = 0.0;
            let turn = i64::from(pair.0.0) + i64::from(pair.1.0);
            if (year + turn) % RETHINK == 0 {
                again.push(*pair);
            } else if other_days
                && let (Some(a), Some(b)) = (planet.site(pair.0), planet.site(pair.1))
            {
                let cells = route.cells.clone();
                route.grade = poorest(&cells, ways);
                (route.there, route.back) = both_ways(planet, a, b, cells, |l| ways.get(&l));
            }
        }
        for pair in again {
            let planned = self.plan(planet, pair);
            if let (Some(plan), Some(route)) = (planned, self.history.routes.get_mut(&pair)) {
                (route.cells, route.there, route.back) = plan;
                route.grade = poorest(&route.cells, &self.history.ways);
            }
        }
        let mut changes: Vec<Change> = changes.into_values().collect();
        for change in &mut changes {
            let by = &mut change.by;
            by.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            by.truncate(MAKERS);
        }
        changes
    }

    /// Whether so many go here that a bridge would pay, and none stands yet: over
    /// a stream on a path, over a river on a road. The greatest are too wide.
    pub fn wants_bridge(&self, planet: &Planet, at: Link) -> bool {
        self.history.ways.get(&at).is_some_and(|way| {
            let least = match river(planet, at) {
                Some(Flow::Stream) => Grade::Path,
                Some(Flow::River) => Grade::Road,
                _ => return false,
            };
            way.grade >= least && way.crossing != Some(Crossing::Bridge)
        })
    }

    /// Where bridges are wanted, and by whom most: those whose loads since the last
    /// reckoning cross there most often.
    pub fn bridges_wanted(&self, planet: &Planet) -> Vec<Wanted> {
        let mut most: BTreeMap<Link, (f64, Pair)> = BTreeMap::new();
        let ways = &self.history.ways;
        for at in ways.keys().filter(|at| self.wants_bridge(planet, **at)) {
            most.insert(*at, (0.0, (SiteId(0), SiteId(0))));
        }
        if most.is_empty() {
            return Vec::new();
        }
        for (pair, route) in self.history.routes.iter().filter(|(_, r)| r.loads > 0.0) {
            for step in route.cells.windows(2) {
                if let Some(by) = most.get_mut(&link(step[0], step[1]))
                    && route.loads > by.0
                {
                    *by = (route.loads, *pair);
                }
            }
        }
        let used = most.into_iter().filter(|(_, (loads, _))| *loads > 0.0);
        let wanted = used.filter_map(|(at, (_, by))| {
            let way = ways.get(&at)?;
            let (a, b) = at;
            let river = planet.step(a, b, planet.sphere.distance_km(a, b)).river;
            let now = way.crossing.map_or(1.0, Crossing::takes);
            Some(Wanted {
                link: at,
                by,
                loads: way.used * (1.0 - KEPT),
                saves_days: river * (now - Crossing::Bridge.takes()),
                pence: match self::river(planet, at)? {
                    Flow::River => RIVER_BRIDGE_PENCE,
                    _ => STREAM_BRIDGE_PENCE,
                },
            })
        });
        wanted.collect()
    }

    /// Somebody has paid for a bridge and built it. It stands as long as the way
    /// is more than faint. `false` if none can stand there.
    pub fn build_bridge(&mut self, planet: &Planet, at: Link) -> bool {
        if !self.wants_bridge(planet, at) {
            return false;
        }
        let Some(way) = self.history.ways.get_mut(&at) else {
            return false;
        };
        way.crossing = Some(Crossing::Bridge);
        let way = *way;
        set_cost(&mut self.today, planet, at, Some(&way)).is_ok()
    }

    /// Ways of at least this grade that meet in a cell.
    pub fn ways_at(&self, planet: &Planet, c: CellId, least: Grade) -> usize {
        let ring = planet.sphere.neighbours(c).iter();
        let ways = ring.filter_map(|m| self.history.ways.get(&link(c, *m)));
        ways.filter(|w| w.grade >= least).count()
    }
}

fn before(a: &Near, b: &Near) -> std::cmp::Ordering {
    a.days.total_cmp(&b.days).then(a.site.cmp(&b.site))
}

/// The greatest river that a way crosses. None if it follows the river or meets
/// only brooks.
fn river(planet: &Planet, (a, b): Link) -> Option<Flow> {
    let step = planet.step(a, b, planet.sphere.distance_km(a, b));
    (step.river > 0.0).then(|| planet.flow_at(a).max(planet.flow_at(b)))
}

/// The crossing that comes of use alone.
fn trodden(planet: &Planet, at: Link, grade: Grade) -> Option<Crossing> {
    match river(planet, at)? {
        Flow::GreatRiver if grade >= Grade::Path => Some(Crossing::Ferry),
        Flow::GreatRiver => None,
        _ if grade >= Grade::Track => Some(Crossing::Ford),
        _ => None,
    }
}

/// A road spares nobody the climb.
fn step_on(step: Step, way: Option<&Way>) -> f64 {
    let speed = way.map_or(1.0, |w| w.grade.speed());
    let crossing = way.and_then(|w| w.crossing).map_or(1.0, Crossing::takes);
    step.walk / speed + step.climb + step.river * crossing
}

/// From middle to middle, the mean of there and back.
fn days_over(planet: &Planet, (a, b): Link, way: Option<&Way>) -> f64 {
    let km = planet.sphere.distance_km(a, b);
    let there = step_on(planet.step(a, b, km), way);
    f64::midpoint(there, step_on(planet.step(b, a, km), way)) + nudge(a, b)
}

fn slot(sphere: &Sphere, a: CellId, b: CellId) -> Option<usize> {
    let k = sphere.neighbours(a).iter().position(|m| *m == b)?;
    Some(6 * a.index() + k)
}

fn set_cost(costs: &mut [f64], planet: &Planet, at: Link, way: Option<&Way>) -> Result<(), String> {
    let days = days_over(planet, at, way);
    for (a, b) in [at, (at.1, at.0)] {
        let k = slot(&planet.sphere, a, b).ok_or_else(|| format!("{a} does not touch {b}"))?;
        costs[k] = days;
    }
    Ok(())
}

fn poorest(cells: &[CellId], ways: &BTreeMap<Link, Way>) -> Grade {
    let steps = cells.windows(2).map(|s| ways.get(&link(s[0], s[1])));
    let grades = steps.map(|w| w.map_or(Grade::Faint, |w| w.grade));
    grades.min().unwrap_or(Grade::Road)
}

/// Days from door to door on the way that `cells` tell, there and back. Added up
/// from the lower number, so that it is all one who asks.
fn both_ways<'w>(
    planet: &Planet,
    from: &Site,
    to: &Site,
    mut cells: Vec<CellId>,
    way: impl Fn(Link) -> Option<&'w Way>,
) -> (f64, f64) {
    if from.id > to.id {
        cells.reverse();
        let (back, there) = both_ways(planet, to, from, cells, way);
        return (there, back);
    }
    let step = |a, b, km| step_on(planet.step(a, b, km), way(link(a, b)));
    let there = planet.journey(from.place, to.place, cells, step);
    let mut cells = there.cells;
    cells.reverse();
    let back = planet.journey(to.place, from.place, cells, step);
    (rounded(there.days), rounded(back.days))
}
