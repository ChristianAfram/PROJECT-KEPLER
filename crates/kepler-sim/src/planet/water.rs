//! Lakes and rivers. Every land cell drains to a lower one until the sea or a
//! lake takes the water; hollows fill until they spill, or until the sun drinks
//! as much as flows in.
//!
//! `approximate`: the flow is a yearly mean; rivers lose nothing on the way
//! through dry country, and lakes keep one level.

use serde::{Deserialize, Serialize};

use super::climate::Climate;
use super::crust::Crust;
use super::grain::Queue;
use super::sphere::{CellId, Sphere};

/// Rise from cell to cell with which water still finds its way, metres.
const LEAST_FALL: f64 = 0.05;
/// Hollows shallower than this are silted up, metres.
const LEAST_DEPTH: f64 = 6.0;
const SECONDS_A_YEAR: f64 = 360.0 * 86_400.0;

/// How much water runs past.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Flow {
    /// Dry but after rain.
    Wash,
    Brook,
    Stream,
    River,
    GreatRiver,
}

impl Flow {
    pub fn of(m3_s: f64) -> Self {
        match m3_s {
            f if f < 0.1 => Self::Wash,
            f if f < 4.0 => Self::Brook,
            f if f < 30.0 => Self::Stream,
            f if f < 200.0 => Self::River,
            _ => Self::GreatRiver,
        }
    }

    /// Whether it is on the map.
    pub fn is_river(self) -> bool {
        self >= Self::Stream
    }
}

/// Metres from bank to bank.
pub fn width_m(m3_s: f64) -> f64 {
    5.0 * m3_s.sqrt()
}

#[derive(Clone, Debug)]
pub struct Lake {
    /// Lowest number first.
    pub cells: Vec<CellId>,
    /// Metres above the sea.
    pub level: f64,
    /// Nothing flows out, so what the rivers bring stays: a salt lake.
    pub salt: bool,
}

pub struct Water {
    pub lakes: Vec<Lake>,
    /// Number of the lake that covers a cell.
    pub lake: Vec<Option<u16>>,
    /// Where a cell's water goes; `None` in the sea and in salt lakes.
    pub drain: Vec<Option<CellId>>,
    /// Cubic metres a second leaving the cell, mean of the year.
    pub flow: Vec<f64>,
}

pub struct Flood {
    /// Height to which a cell must fill before its water finds a way out.
    pub level: Vec<f64>,
    pub drain: Vec<Option<usize>>,
    /// Every cell, those downstream first.
    pub order: Vec<usize>,
}

/// Fills all hollows from the outlets upwards. Of two ways down water takes the
/// one through softer rock, if it is not much less steep.
pub fn flood(
    sphere: &Sphere,
    height: &[f64],
    soft: &[f64],
    outlet: impl Fn(usize) -> Option<f64>,
) -> Flood {
    let n = height.len();
    let mut level = vec![f64::MAX; n];
    let mut order = Vec::with_capacity(n);
    let mut queue = Queue::default();
    for (i, l) in level.iter_mut().enumerate() {
        if let Some(at) = outlet(i) {
            *l = at;
            queue.push(at, i);
        }
    }
    let outlets: Vec<bool> = level.iter().map(|l| *l < f64::MAX).collect();
    while let Some((at, i)) = queue.pop() {
        order.push(i);
        for m in sphere.neighbours(CellId(i as u32)) {
            let j = m.index();
            if level[j] == f64::MAX {
                level[j] = height[j].max(at + LEAST_FALL);
                queue.push(level[j], j);
            }
        }
    }
    // Down the best way, and never to one that does not lie lower.
    let steepest = |i: usize| {
        if outlets[i] {
            return None;
        }
        let c = CellId(i as u32);
        let mut best = (0.0, None);
        for m in sphere.neighbours(c) {
            let fall = (level[i] - level[m.index()]) / sphere.distance_km(c, *m);
            let fall = fall * soft[m.index()];
            if fall > best.0 {
                best = (fall, Some(m.index()));
            }
        }
        best.1
    };
    let drain = (0..n).map(steepest).collect();
    Flood {
        level,
        drain,
        order,
    }
}

/// Millimetres a year that the sun could take from open water.
pub fn thirst_mm(warmth: &[f64; 4]) -> f64 {
    warmth.iter().map(|t| 59.0 / 4.0 * t.max(0.0)).sum()
}

/// Millimetres a year that run off instead of drying up (Pike's formula).
pub fn runoff_mm(rain: f64, thirst: f64) -> f64 {
    if thirst <= 0.0 {
        return rain;
    }
    let ratio = rain / thirst;
    rain - rain / (1.0 + ratio * ratio).sqrt()
}

/// Hollows as lists of cells that lie below their way out.
fn hollows(sphere: &Sphere, height: &[f64], flood: &Flood) -> Vec<Vec<usize>> {
    let deep = |i: usize| flood.drain[i].is_some() && flood.level[i] > height[i];
    let mut seen = vec![false; height.len()];
    let mut all = Vec::new();
    for start in 0..height.len() {
        if seen[start] || !deep(start) {
            continue;
        }
        seen[start] = true;
        let mut found = vec![start];
        let mut next = 0;
        while next < found.len() {
            for m in sphere.neighbours(CellId(found[next] as u32)) {
                if !seen[m.index()] && deep(m.index()) {
                    seen[m.index()] = true;
                    found.push(m.index());
                }
            }
            next += 1;
        }
        found.sort_unstable();
        all.push(found);
    }
    all
}

/// The height at which a hollow spills: that of its lowest neighbour outside.
fn sill(sphere: &Sphere, hollow: &[usize], flood: &Flood) -> f64 {
    let cells = hollow.iter().map(|i| CellId(*i as u32));
    let around = cells.flat_map(|c| sphere.neighbours(c));
    let outside = around.filter(|m| hollow.binary_search(&m.index()).is_err());
    outside
        .map(|m| flood.level[m.index()])
        .fold(f64::MAX, f64::min)
}

/// Finds lakes and rivers. Raises cells that were silted up.
pub fn build(sphere: &Sphere, crust: &mut Crust, climate: &Climate) -> Water {
    let Crust {
        height, sea, soft, ..
    } = crust;
    let n = sphere.len();
    let cubic =
        |i: usize, mm: f64| mm * 1e-3 * sphere.area_km2(CellId(i as u32)) * 1e6 / SECONDS_A_YEAR;
    let thirst: Vec<f64> = climate.warmth.iter().map(thirst_mm).collect();
    let rain: Vec<f64> = climate.rain.iter().map(|r| r.iter().sum()).collect();
    let runs: Vec<f64> = (0..n)
        .map(|i| {
            if sea[i] {
                0.0
            } else {
                cubic(i, runoff_mm(rain[i], thirst[i]))
            }
        })
        .collect();

    // First: which hollows would dry up before they spill?
    let first = flood(sphere, height, soft, |i| sea[i].then_some(0.0));
    let flow = gather(&first, &runs);
    let mut lakes: Vec<Lake> = Vec::new();
    let mut lake = vec![None; n];
    for hollow in hollows(sphere, height, &first) {
        let spills = sill(sphere, &hollow, &first);
        let mut by_height = hollow.clone();
        by_height.sort_by(|a, b| height[*a].total_cmp(&height[*b]).then(a.cmp(b)));
        if spills - height[by_height[0]] < LEAST_DEPTH {
            continue;
        }
        let inside = |i: &usize| hollow.binary_search(i).is_ok();
        let leaves = |i: &&usize| first.drain[**i].is_some_and(|d| !inside(&d));
        let brings: f64 = hollow.iter().filter(leaves).map(|i| flow[*i]).sum();
        let mut dries = 0.0;
        let mut covered = 0;
        while covered < by_height.len() && dries < brings {
            let i = by_height[covered];
            dries += cubic(i, (thirst[i] - rain[i]).max(0.0)) + runs[i];
            covered += 1;
        }
        if dries < brings || covered == by_height.len() {
            continue;
        }
        let covered = covered.max(1);
        let level = f64::midpoint(height[by_height[covered - 1]], height[by_height[covered]]);
        let mut cells: Vec<CellId> = by_height[..covered]
            .iter()
            .map(|i| CellId(*i as u32))
            .collect();
        cells.sort_unstable();
        for c in &cells {
            lake[c.index()] = Some(lakes.len() as u16);
        }
        lakes.push(Lake {
            cells,
            level,
            salt: true,
        });
    }

    // Then all others, with the salt lakes as outlets.
    let salt = |i: usize| lake[i].map(|l: u16| lakes[usize::from(l)].level);
    let second = flood(sphere, height, soft, |i| {
        if sea[i] { Some(0.0) } else { salt(i) }
    });
    for hollow in hollows(sphere, height, &second) {
        let level = sill(sphere, &hollow, &second);
        let least = hollow.iter().map(|i| height[*i]).fold(f64::MAX, f64::min);
        let mut cells = Vec::new();
        for i in hollow {
            if level - least >= LEAST_DEPTH && height[i] < level {
                lake[i] = Some(lakes.len() as u16);
                cells.push(CellId(i as u32));
            } else {
                height[i] = second.level[i];
            }
        }
        if !cells.is_empty() {
            lakes.push(Lake {
                cells,
                level,
                salt: false,
            });
        }
    }
    // Open water dries faster than land.
    let runs: Vec<f64> = (0..n)
        .map(|i| match lake[i] {
            Some(_) => cubic(i, rain[i] - thirst[i]),
            None => runs[i],
        })
        .collect();
    let flow = gather(&second, &runs);
    let drain = second.drain.iter().map(|d| d.map(|j| CellId(j as u32)));
    Water {
        lakes,
        lake,
        drain: drain.collect(),
        flow,
    }
}

fn gather(flood: &Flood, runs: &[f64]) -> Vec<f64> {
    let mut flow = runs.to_vec();
    for &i in flood.order.iter().rev() {
        flow[i] = flow[i].max(0.0);
        if let Some(d) = flood.drain[i] {
            flow[d] += flow[i];
        }
    }
    flow
}
