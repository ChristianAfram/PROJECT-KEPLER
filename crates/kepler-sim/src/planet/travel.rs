//! How long a way is on foot, and which way is best.
//!
//! `approximate`: a way goes from cell to cell, so it knows a mountain but not
//! the path over it; a river costs the same everywhere, half on the way in and
//! half on the way out of its cell, whether it is crossed or only reached. Boats
//! sail as fast in every wind, and only between harbours.

use std::collections::BTreeSet;

use super::Planet;
use super::grain::{Queue, smooth};
use super::life::Plants;
use super::sites::{Reason, Site};
use super::sphere::{CellId, Dir, distance_km};
use super::water::Flow;

/// Kilometres a laden walker covers in a day on easy ground.
pub const DAY_KM: f64 = 24.0;
/// Days a thousand metres of climbing cost, and of going down.
pub const UP: f64 = 0.35;
pub const DOWN: f64 = 0.10;

/// Kilometres a laden boat makes in a day along a coast.
pub const SAIL_KM: f64 = 75.0;
/// Days it takes to load a boat, and to land what it brings.
pub const LOAD: f64 = 0.25;
/// Colder than this over the year the sea is ice, degrees C.
const FROZEN_C: f64 = -7.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Journey {
    pub days: f64,
    /// So many of them at sea, with loading and landing.
    pub days_at_sea: f64,
    pub km: f64,
    /// Every cell on the way, both ends included.
    pub cells: Vec<CellId>,
}

/// What people know of the sea. Without it they walk.
#[derive(Clone, Debug)]
pub struct Boats {
    /// Longest time out of sight of a harbour, days, with loading and landing.
    pub most_days: f64,
    /// Cells on the coast where boats leave and land.
    pub harbours: BTreeSet<CellId>,
}

/// What a step from one cell to the next costs, in days.
#[derive(Clone, Copy, Debug)]
pub(super) struct Step {
    pub walk: f64,
    pub climb: f64,
    /// Getting over the rivers of both cells.
    pub river: f64,
}

/// How much longer a kilometre takes than on open grass.
fn drag(plants: Plants) -> f64 {
    match plants {
        Plants::Meadow | Plants::Steppe | Plants::Savanna => 1.0,
        Plants::LeafForest | Plants::NorthForest => 1.25,
        Plants::Tundra => 1.3,
        Plants::Desert => 1.45,
        Plants::Rock => 1.7,
        Plants::RainForest => 1.8,
        Plants::Marsh => 2.0,
        Plants::Ice => 2.4,
        Plants::Water => f64::INFINITY,
    }
}

fn ford(flow: Flow) -> f64 {
    match flow {
        Flow::Wash | Flow::Brook => 0.0,
        Flow::Stream => 0.04,
        Flow::River => 0.20,
        Flow::GreatRiver => 0.60,
    }
}

/// Less than a hundredth of a second, another for any two neighbours. On open
/// land many ways are equally long; with this all who search find the same one,
/// from either end.
pub(super) fn nudge(a: CellId, b: CellId) -> f64 {
    let both = u64::from(a.0.min(b.0)) << 32 | u64::from(a.0.max(b.0));
    let mut x = both.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    1e-7 * ((x >> 32) as f64 / f64::from(u32::MAX))
}

impl Planet {
    /// What a search reckons from middle to middle.
    fn middle_days(&self, a: CellId, b: CellId) -> f64 {
        self.step_days(a, b, self.sphere.distance_km(a, b)) + nudge(a, b)
    }

    /// Days from a cell to its neighbour; infinite over water.
    fn step_days(&self, a: CellId, b: CellId, km: f64) -> f64 {
        let step = self.step(a, b, km);
        step.walk + step.climb + step.river
    }

    pub(super) fn step(&self, a: CellId, b: CellId, km: f64) -> Step {
        let (i, j) = (a.index(), b.index());
        let rise = (self.height[j] - self.height[i]) / 1_000.0;
        let climb = if rise > 0.0 { UP * rise } else { -DOWN * rise };
        // Steep ground is slow both ways.
        let steep = 1.0 + 1.5 * smooth(0.02, 0.15, rise.abs() / km.max(1.0));
        let along = self.drain[i] == Some(b) || self.drain[j] == Some(a);
        let river = |c: CellId| {
            if along {
                0.0
            } else {
                ford(self.flow_at(c)) / 2.0
            }
        };
        let ground = f64::midpoint(drag(self.plants[i]), drag(self.plants[j]));
        Step {
            walk: km / DAY_KM * ground * steep,
            climb,
            river: river(a) + river(b),
        }
    }

    /// Days on foot from a cell to every other; infinite where the sea lies
    /// between.
    pub fn days_from(&self, from: CellId) -> Vec<f64> {
        self.spread(from, None, f64::INFINITY).0
    }

    /// The cells that can be reached in so many days, the nearest first.
    pub fn within(&self, from: CellId, days: f64) -> Vec<(CellId, f64)> {
        let (reached, _) = self.spread(from, None, days);
        let cells = self.sphere.cells().map(|c| (c, reached[c.index()]));
        let mut near: Vec<_> = cells.filter(|c| c.1 <= days).collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        near
    }

    fn spread(&self, from: CellId, to: Option<CellId>, most: f64) -> (Vec<f64>, Vec<u32>) {
        let mut days = vec![f64::INFINITY; self.sphere.len()];
        let mut back = vec![u32::MAX; self.sphere.len()];
        let mut queue = Queue::default();
        if self.is_land(from) {
            days[from.index()] = 0.0;
            queue.push(0.0, from.index());
        }
        while let Some((now, i)) = queue.pop() {
            let c = CellId(i as u32);
            if now > days[i] {
                continue;
            }
            if Some(c) == to || now > most {
                break;
            }
            for m in self.sphere.neighbours(c) {
                let j = m.index();
                let next = now + self.middle_days(c, *m);
                if next < days[j] {
                    days[j] = next;
                    back[j] = c.0;
                    queue.push(next, j);
                }
            }
        }
        (days, back)
    }

    /// The best way on foot from one place to another. `None` if the sea lies
    /// between, or if one of them is under water.
    pub fn travel(&self, from: Dir, to: Dir) -> Option<Journey> {
        let (a, b) = (self.sphere.cell_at(from), self.sphere.cell_at(to));
        if !self.is_land(a) || self.continent[a.index()] != self.continent[b.index()] {
            return None;
        }
        let (days, back) = self.spread(a, Some(b), f64::INFINITY);
        if !days[b.index()].is_finite() {
            return None;
        }
        let cells = way_back(&back, a, b);
        Some(self.journey(from, to, cells, |a, b, km| self.step_days(a, b, km)))
    }

    /// Adds up a way on foot. Its ends are the places themselves, not the middles
    /// of their cells.
    pub(super) fn journey(
        &self,
        from: Dir,
        to: Dir,
        cells: Vec<CellId>,
        step: impl Fn(CellId, CellId, f64) -> f64,
    ) -> Journey {
        let place = |k: usize| match k {
            0 => from,
            k if k + 1 == cells.len() => to,
            k => self.sphere.centre(cells[k]),
        };
        let mut journey = Journey::default();
        if let [only] = cells[..] {
            journey.km = distance_km(from, to);
            journey.days = journey.km / DAY_KM * drag(self.plants[only.index()]);
        }
        for k in 1..cells.len() {
            let km = distance_km(place(k - 1), place(k));
            journey.km += km;
            journey.days += step(cells[k - 1], cells[k], km);
        }
        journey.cells = cells;
        journey
    }

    /// Boats for all places where the sea makes a harbour, whether or not anybody
    /// lives there yet.
    pub fn boats(&self, most_days: f64) -> Boats {
        let harbours = self.all_sites().iter().filter(|s| self.is_harbour(s));
        Boats {
            most_days,
            harbours: harbours.map(|s| s.cell).collect(),
        }
    }

    /// Whether boats can leave a site for the sea. A lake's shore is no harbour.
    pub fn is_harbour(&self, site: &Site) -> bool {
        let ring = self.sphere.neighbours(site.cell);
        site.reasons.get(Reason::Harbour) > 0 && ring.iter().any(|m| self.sea[m.index()])
    }

    /// The best way on foot and by boat. Cells at sea are among its cells.
    pub fn travel_with(&self, from: Dir, to: Dir, boats: &Boats) -> Option<Journey> {
        let (a, b) = (self.sphere.cell_at(from), self.sphere.cell_at(to));
        if !self.is_land(a) || !self.is_land(b) {
            return None;
        }
        let n = self.sphere.len();
        let mut days = vec![f64::INFINITY; n];
        let mut back = vec![u32::MAX; n];
        let mut landed = vec![false; n];
        let mut voyage = Voyage::new(n);
        let mut queue = Queue::default();
        days[a.index()] = 0.0;
        queue.push(0.0, a.index());
        while let Some((now, i)) = queue.pop() {
            let c = CellId(i as u32);
            if now > days[i] {
                continue;
            }
            if c == b {
                break;
            }
            let mut reach = |to: CellId, next: f64, by_sea: bool| {
                let j = to.index();
                if next < days[j] {
                    days[j] = next;
                    back[j] = c.0;
                    landed[j] = by_sea;
                    queue.push(next, j);
                }
            };
            for m in self.sphere.neighbours(c) {
                reach(*m, now + self.middle_days(c, *m), false);
            }
            if boats.harbours.contains(&c) {
                voyage.sail(self, c, boats);
                for (port, at_sea) in &voyage.ports {
                    reach(*port, now + at_sea, true);
                }
            }
        }
        if !days[b.index()].is_finite() {
            return None;
        }
        // Harbour by harbour, each stretch on foot added up as if it were alone.
        let mut whole = Journey::default();
        let mut stretch = vec![b];
        let mut stretches = Vec::new();
        let mut at = b;
        while at != a {
            let before = CellId(back[at.index()]);
            if landed[at.index()] {
                stretches.push((stretch, Some((before, at))));
                stretch = Vec::new();
            }
            stretch.push(before);
            at = before;
        }
        stretches.push((stretch, None));
        let place = |c: CellId| match c {
            c if c == a => from,
            c if c == b => to,
            c => self.sphere.centre(c),
        };
        while let Some((mut cells, _)) = stretches.pop() {
            cells.reverse();
            let (first, last) = (cells[0], cells[cells.len() - 1]);
            if first != last || a == b {
                let step = |a, b, km| self.step_days(a, b, km);
                let walk = self.journey(place(first), place(last), cells, step);
                whole.days += walk.days;
                whole.km += walk.km;
                whole.cells.extend(walk.cells);
            } else {
                whole.cells.extend(cells);
            }
            if let Some((_, Some((from, to)))) = stretches.last() {
                voyage.sail(self, *from, boats);
                let at_sea = voyage.days[to.index()] + LOAD;
                whole.days += at_sea;
                whole.days_at_sea += at_sea;
                whole.km += (at_sea - 2.0 * LOAD) * SAIL_KM;
                let way = way_back(&voyage.back, *from, *to);
                whole.cells.extend(&way[1..way.len() - 1]);
            }
        }
        Some(whole)
    }
}

/// The cells from `a` to `b`, read from which cell each was reached.
fn way_back(back: &[u32], a: CellId, b: CellId) -> Vec<CellId> {
    let mut cells = vec![b];
    let mut at = b;
    while at != a {
        at = CellId(back[at.index()]);
        cells.push(at);
    }
    cells.reverse();
    cells
}

/// Where a boat gets from one harbour. Used again for the next one.
struct Voyage {
    /// Days since the harbour, without landing.
    days: Vec<f64>,
    back: Vec<u32>,
    touched: Vec<usize>,
    ports: Vec<(CellId, f64)>,
}

impl Voyage {
    fn new(cells: usize) -> Self {
        Self {
            days: vec![f64::INFINITY; cells],
            back: vec![u32::MAX; cells],
            touched: Vec::new(),
            ports: Vec::new(),
        }
    }

    fn sail(&mut self, planet: &Planet, from: CellId, boats: &Boats) {
        for i in self.touched.drain(..) {
            self.days[i] = f64::INFINITY;
        }
        self.ports.clear();
        let mut queue = Queue::default();
        self.days[from.index()] = LOAD;
        self.touched.push(from.index());
        queue.push(LOAD, from.index());
        while let Some((now, i)) = queue.pop() {
            let c = CellId(i as u32);
            if now > self.days[i] {
                continue;
            }
            if c != from && planet.is_land(c) {
                self.ports.push((c, now + LOAD));
                continue;
            }
            for m in planet.sphere.neighbours(c) {
                let j = m.index();
                let open = planet.sea[j] && planet.mean_warmth(*m) > FROZEN_C;
                // From land to land goes nobody by boat.
                let port = c != from && boats.harbours.contains(m);
                let next = now + planet.sphere.distance_km(c, *m) / SAIL_KM + nudge(c, *m);
                if (open || port) && next < self.days[j] && next + LOAD <= boats.most_days {
                    self.days[j] = next;
                    self.back[j] = c.0;
                    self.touched.push(j);
                    queue.push(next, j);
                }
            }
        }
    }
}
