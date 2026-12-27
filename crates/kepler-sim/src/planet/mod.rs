//! A whole round planet, made up from a seed: land, climate, rivers, what grows,
//! and the places where people would settle.
//!
//! It is a pure function of the seed. A save keeps the seed and [`VERSION`],
//! never the planet itself. Everything is an array by cell ([`sphere`]); between
//! the cells [`Planet::spot`] gives the ground at any point, so that the map and
//! the place under a village are the same land.
//!
//! `approximate`: see [`crust`], [`climate`], [`water`] and [`life`].

pub mod climate;
pub mod crust;
mod grain;
pub mod ground;
pub mod life;
pub mod local;
pub mod sites;
pub mod sphere;
pub mod surface;
pub mod travel;
pub mod water;
pub mod ways;

use std::sync::Arc;

pub use ground::{Course, Ground};
pub use life::Plants;
pub use local::{Deviation, LocalClimate};
pub use sites::{Reason, Reasons, Site, SiteId};
pub use sphere::{CellId, Dir, RADIUS_KM, Sphere};
pub use surface::{Sampler, Spot, Wet};
pub use travel::{Boats, Journey};
pub use water::{Flow, Lake};
pub use ways::Ways;

use crate::homeland::Homeland;
use crate::world::StateHash;

/// Goes up whenever the same seed would give another planet.
pub const VERSION: u32 = 2;

#[derive(Clone, Debug)]
pub struct Planet {
    pub seed: u64,
    pub sphere: Arc<Sphere>,
    /// Metres above the sea; the bed where there is water.
    pub height: Vec<f64>,
    pub plate: Vec<u8>,
    /// Which way the cell's plate moves; 1 is fast.
    pub drift: Vec<Dir>,
    pub sea: Vec<bool>,
    pub from_sea_km: Vec<f64>,
    /// Which piece of land a cell belongs to, the largest first. Lakes belong to
    /// the land around them.
    pub continent: Vec<Option<u16>>,
    /// Land area of each of them, square kilometres.
    pub continents: Vec<f64>,
    /// Mean of each season, spring first, degrees C.
    pub warmth: Vec<[f64; 4]>,
    /// Millimetres in each season.
    pub rain: Vec<[f64; 4]>,
    /// Where the wind blows to in each season; 1 is strong.
    pub wind: Vec<[Dir; 4]>,
    pub lakes: Vec<Lake>,
    /// The lake that covers a cell, as an index into `lakes`.
    pub lake: Vec<Option<u16>>,
    /// The lower cell the water goes to; `None` in the sea and in salt lakes.
    pub drain: Vec<Option<CellId>>,
    /// Water leaving the cell, cubic metres a second.
    pub flow: Vec<f64>,
    /// Rain as a share of what the sun could dry up; 1 is neither wet nor dry.
    pub damp: Vec<f64>,
    /// Mean rise to the neighbours, metres a kilometre.
    pub steep: Vec<f64>,
    pub plants: Vec<Plants>,
    /// How well the ground bears, 0..=1.
    pub soil: Vec<f64>,
    /// Share of the ground under trees.
    pub wood: Vec<f64>,
    /// `None` under water.
    pub homeland: Vec<Option<Homeland>>,
    surface: surface::Surface,
    sites: sites::Sites,
}

impl Planet {
    pub fn new(seed: u64) -> Self {
        Self::on(Arc::new(Sphere::new()), seed)
    }

    /// The same planet on a grid that is already there: it is the same for all.
    pub fn on(sphere: Arc<Sphere>, seed: u64) -> Self {
        let mut crust = crust::build(&sphere, seed);
        let climate = climate::build(&sphere, seed, &crust.height, &crust.sea);
        let water = water::build(&sphere, &mut crust, &climate);
        let life = life::build(&sphere, seed, &crust, &climate, &water);
        let (continent, continents) = pieces(&sphere, &crust.sea);
        let surface = surface::Surface::new(&sphere, seed, &crust.height, &water);
        let mut planet = Self {
            seed,
            sphere,
            height: crust.height,
            plate: crust.plate,
            drift: crust.drift,
            sea: crust.sea,
            from_sea_km: climate.from_sea_km,
            continent,
            continents,
            warmth: climate.warmth,
            rain: climate.rain,
            wind: climate.wind,
            lakes: water.lakes,
            lake: water.lake,
            drain: water.drain,
            flow: water.flow,
            damp: life.damp,
            steep: life.steep,
            plants: life.plants,
            soil: life.soil,
            wood: life.wood,
            homeland: life.homeland,
            surface,
            sites: sites::Sites::default(),
        };
        planet.sites = sites::find(&planet);
        planet
    }

    pub fn is_land(&self, c: CellId) -> bool {
        self.homeland[c.index()].is_some()
    }

    /// Mean warmth of the year, degrees C.
    pub fn mean_warmth(&self, c: CellId) -> f64 {
        self.warmth[c.index()].iter().sum::<f64>() / 4.0
    }

    /// Rain of a year, millimetres.
    pub fn year_rain(&self, c: CellId) -> f64 {
        self.rain[c.index()].iter().sum()
    }

    /// Height of the water's surface, or of the ground where there is none.
    pub fn level(&self, c: CellId) -> f64 {
        match self.lake[c.index()] {
            _ if self.sea[c.index()] => 0.0,
            Some(l) => self.lakes[usize::from(l)].level,
            None => self.height[c.index()],
        }
    }

    pub fn flow_at(&self, c: CellId) -> Flow {
        Flow::of(self.flow[c.index()])
    }

    /// Whether the warm half of the year is the other half of the calendar.
    /// Whether the water of one cell passes another on its way down.
    pub fn runs_to(&self, from: CellId, to: CellId) -> bool {
        let down = |c: &CellId| self.drain[c.index()];
        std::iter::successors(down(&from), down).any(|c| c == to)
    }

    pub fn is_southern(&self, d: Dir) -> bool {
        d[2] < 0.0
    }

    /// Share of the planet's area that is not sea.
    pub fn land_share(&self) -> f64 {
        let area = |land: bool| -> f64 {
            let cells = self.sphere.cells();
            let cells = cells.filter(|c| !land || !self.sea[c.index()]);
            cells.map(|c| self.sphere.area_km2(c)).sum()
        };
        area(true) / area(false)
    }

    /// The longest way water takes over land, source first.
    pub fn longest_river(&self) -> (f64, Vec<CellId>) {
        let n = self.sphere.len();
        let is_river = |c: CellId| self.is_land(c) && self.flow_at(c).is_river();
        let mut order: Vec<CellId> = self.sphere.cells().filter(|c| is_river(*c)).collect();
        order.sort_by(|a, b| {
            let (x, y) = (self.height[a.index()], self.height[b.index()]);
            y.total_cmp(&x).then(a.cmp(b))
        });
        // The highest first: whatever flows into a cell has been measured before it.
        let mut length = vec![0.0; n];
        let mut from: Vec<Option<CellId>> = vec![None; n];
        let mut best = (0.0, None);
        for c in order {
            let Some(d) = self.drain[c.index()] else {
                continue;
            };
            let km = length[c.index()] + self.sphere.distance_km(c, d);
            if km > length[d.index()] {
                length[d.index()] = km;
                from[d.index()] = Some(c);
                if km > best.0 {
                    best = (km, Some(d));
                }
            }
        }
        let mut way = Vec::new();
        let mut at = best.1;
        while let Some(c) = at {
            way.push(c);
            at = from[c.index()];
        }
        way.reverse();
        (best.0, way)
    }

    /// Hash of the whole planet.
    pub fn hash(&self) -> StateHash {
        let mut h = blake3::Hasher::new();
        h.update(&VERSION.to_le_bytes());
        h.update(&self.seed.to_le_bytes());
        let mut numbers = |x: f64| {
            h.update(&x.to_bits().to_le_bytes());
        };
        for i in 0..self.sphere.len() {
            let drain = self.drain[i].map_or(-1.0, |d| f64::from(d.0));
            let kinds = f64::from(self.plate[i]) * 100.0 + f64::from(self.plants[i] as u8);
            numbers(self.height[i]);
            numbers(drain);
            numbers(kinds);
            numbers(self.flow[i]);
            numbers(self.soil[i]);
            numbers(self.wood[i]);
            self.warmth[i].iter().copied().for_each(&mut numbers);
            self.rain[i].iter().copied().for_each(&mut numbers);
            self.wind[i]
                .iter()
                .flatten()
                .copied()
                .for_each(&mut numbers);
        }
        for lake in &self.lakes {
            numbers(lake.level);
        }
        for site in self.all_sites() {
            numbers(f64::from(site.id.0));
            numbers(f64::from(site.score()));
            site.place.into_iter().for_each(&mut numbers);
        }
        StateHash(*h.finalize().as_bytes())
    }
}

/// Numbers the pieces of land, the largest first.
fn pieces(sphere: &Sphere, sea: &[bool]) -> (Vec<Option<u16>>, Vec<f64>) {
    let mut of: Vec<Option<usize>> = vec![None; sphere.len()];
    let mut areas: Vec<(f64, usize)> = Vec::new();
    for start in sphere.cells() {
        if sea[start.index()] || of[start.index()].is_some() {
            continue;
        }
        let number = areas.len();
        let mut open = vec![start];
        of[start.index()] = Some(number);
        let mut area = 0.0;
        while let Some(c) = open.pop() {
            area += sphere.area_km2(c);
            for m in sphere.neighbours(c) {
                if !sea[m.index()] && of[m.index()].is_none() {
                    of[m.index()] = Some(number);
                    open.push(*m);
                }
            }
        }
        areas.push((area, number));
    }
    areas.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut rank = vec![0; areas.len()];
    for (place, (_, number)) in areas.iter().enumerate() {
        rank[*number] = place as u16;
    }
    let of = of.into_iter().map(|n| n.map(|n| rank[n])).collect();
    (of, areas.into_iter().map(|a| a.0).collect())
}
