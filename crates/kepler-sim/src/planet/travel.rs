//! How long a way is on foot, and which way is best.
//!
//! `approximate`: a way goes from cell to cell, so it knows a mountain but not
//! the path over it; a river costs the same everywhere, half on the way in and
//! half on the way out of its cell, whether it is crossed or only reached.

use super::Planet;
use super::grain::{Queue, smooth};
use super::life::Plants;
use super::sphere::{CellId, Dir, distance_km};
use super::water::Flow;

/// Kilometres a laden walker covers in a day on easy ground.
pub const DAY_KM: f64 = 24.0;
/// Days a thousand metres of climbing cost, and of going down.
pub const UP: f64 = 0.35;
pub const DOWN: f64 = 0.10;

#[derive(Clone, Debug, PartialEq)]
pub struct Journey {
    pub days: f64,
    pub km: f64,
    /// Every cell on the way, both ends included.
    pub cells: Vec<CellId>,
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

impl Planet {
    /// Days from a cell to its neighbour; infinite over water.
    fn step_days(&self, a: CellId, b: CellId, km: f64) -> f64 {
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
        km / DAY_KM * ground * steep + climb + river(a) + river(b)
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
                let next = now + self.step_days(c, *m, self.sphere.distance_km(c, *m));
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
        let mut cells = vec![b];
        let mut at = b;
        while at != a {
            at = CellId(back[at.index()]);
            cells.push(at);
        }
        cells.reverse();
        // The ends are the places themselves, not the middles of their cells.
        let place = |k: usize| match k {
            0 => from,
            k if k + 1 == cells.len() => to,
            k => self.sphere.centre(cells[k]),
        };
        let mut journey = Journey {
            days: 0.0,
            km: 0.0,
            cells: Vec::new(),
        };
        if a == b {
            journey.km = distance_km(from, to);
            journey.days = journey.km / DAY_KM * drag(self.plants[a.index()]);
        }
        for k in 1..cells.len() {
            let km = distance_km(place(k - 1), place(k));
            journey.km += km;
            journey.days += self.step_days(cells[k - 1], cells[k], km);
        }
        journey.cells = cells;
        Some(journey)
    }
}
