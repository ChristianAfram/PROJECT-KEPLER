//! The planet as the pictures ask for it: `spot` near rivers, where it
//! cuts their valleys (through the `Sampler`, which keeps the rivers), and the much cheaper `Planet::relief` everywhere else,
//! where the two are the same.

use std::sync::Arc;

use bevy::math::DVec3;
use kepler_sim::continent::seed_at;
use kepler_sim::planet::water::width_m;
use kepler_sim::planet::{Flow, Planet, RADIUS_KM, Sampler, Site, SiteId, Spot, Wet};

use super::cube::sim;
use super::dale::{Dale, Dales, Round, VILLAGE_KM};
use super::noise::{rough, smooth};

/// `spot` knows nothing of a river farther away than this, kilometres.
const VALLEY_KM: f64 = 6.0;

/// A river or brook from one cell to the next, as `Planet::reach` gives it.
#[derive(Clone)]
pub struct River {
    pub flow: Flow,
    pub m3_s: f64,
    pub way: Vec<DVec3>,
    pub middle: DVec3,
    /// How far the way strays from its middle, on the unit sphere.
    pub reach: f64,
    /// How wide it is drawn of what it is, where it is led into a valley.
    pub thin: f64,
}

impl River {
    pub fn new(flow: Flow, m3_s: f64, way: Vec<DVec3>, thin: f64) -> Self {
        let middle = way[way.len() / 2];
        let far = way.iter().map(|p| p.distance(middle)).fold(0.0, f64::max);
        Self {
            flow,
            m3_s,
            way,
            middle,
            reach: far,
            thin,
        }
    }

    pub fn width_km(&self) -> f64 {
        self.thin * width_m(self.m3_s) / 1_000.0
    }
}

/// What grows and how wet it is, for the pictures.
#[derive(Clone, Copy, Debug, Default)]
pub struct Growth {
    pub damp: f64,
    pub wood: f64,
    pub soil: f64,
}

/// Rings of cells of water that are told how the land beside them looks.
const RINGS: usize = 4;

/// The bank of a lake that would run out, metres above it.
const BANK_M: f64 = 1.5;

/// The growth of every cell of land, carried on over the water beside it. The
/// shore runs through triangles of cells of which some or all lie under water;
/// their own bare values would draw those triangles on the land.
fn growth(planet: &Planet) -> Vec<Growth> {
    let sphere = &planet.sphere;
    let own = |i: usize| Growth {
        damp: planet.damp[i].min(2.5),
        wood: planet.wood[i],
        soil: planet.soil[i],
    };
    let mut out: Vec<Growth> = (0..sphere.len()).map(own).collect();
    let mut told: Vec<bool> = sphere.cells().map(|c| planet.is_land(c)).collect();
    for _ in 0..RINGS {
        let before = told.clone();
        for c in sphere.cells().filter(|c| !before[c.index()]) {
            let near = sphere.neighbours(c).iter().map(|m| m.index());
            let near: Vec<Growth> = near.filter(|i| before[*i]).map(|i| out[i]).collect();
            if near.is_empty() {
                continue;
            }
            let mean =
                |of: fn(&Growth) -> f64| near.iter().map(of).sum::<f64>() / near.len() as f64;
            out[c.index()] = Growth {
                damp: mean(|g| g.damp),
                wood: mean(|g| g.wood),
                soil: mean(|g| g.soil),
            };
            told[c.index()] = true;
        }
    }
    out
}

pub struct Terrain {
    pub planet: Arc<Planet>,
    /// By cell; see [`growth`].
    pub growth: Vec<Growth>,
    pub rivers: Vec<River>,
    /// The rivers whose valleys may reach into each cell.
    near: Vec<Vec<u32>>,
    sampler: Sampler,
    dales: Dales,
    /// Where the first four villages stand.
    first: Vec<SiteId>,
}

impl Terrain {
    pub fn new(planet: Arc<Planet>) -> Self {
        let sphere = &planet.sphere;
        let sampler = Sampler::new(&planet);
        let rivers: Vec<River> = sphere
            .cells()
            .filter_map(|c| sampler.reach(c))
            .map(|reach| {
                let way: Vec<DVec3> = reach.way.iter().map(|p| DVec3::from(p.0)).collect();
                River::new(Flow::of(reach.m3_s), reach.m3_s, way, 1.0)
            })
            .collect();
        let mut near = vec![Vec::new(); sphere.len()];
        let mut seen = vec![u32::MAX; sphere.len()];
        for (k, river) in rivers.iter().enumerate() {
            let k = k as u32;
            // A cell's far corners lie some 13 km from its centre.
            let far = river.reach + (VALLEY_KM + 14.0 + river.width_km()) / RADIUS_KM;
            let mut open = vec![sphere.cell_at(sim(river.middle))];
            seen[open[0].index()] = k;
            while let Some(c) = open.pop() {
                if DVec3::from(sphere.centre(c)).distance(river.middle) > far {
                    continue;
                }
                near[c.index()].push(k);
                for m in sphere.neighbours(c) {
                    if seen[m.index()] != k {
                        seen[m.index()] = k;
                        open.push(*m);
                    }
                }
            }
        }
        let first = planet.first_sites().into_iter().flatten().map(|s| s.id);
        let first = first.collect();
        Self {
            growth: growth(&planet),
            planet,
            rivers,
            near,
            sampler,
            dales: Dales::default(),
            first,
        }
    }

    /// The stretch of ground within so many kilometres, valleys and all. Those not made
    /// yet are made now, so this is not for the main thread.
    pub fn round(&self, middle: DVec3, km: f64) -> Round<'_> {
        let sites = self.sites(middle, km);
        Round::new(self, sites.map(|s| self.dales.of(self, s)).collect())
    }

    /// The valley of one place.
    pub fn dale(&self, site: &Site) -> Arc<Dale> {
        self.dales.of(self, site)
    }

    /// As [`Self::round`], with only those valleys that are made already.
    fn quick(&self, middle: DVec3) -> Round<'_> {
        let sites = self.sites(middle, 0.0).map(|s| s.id);
        Round::new(self, self.dales.made(sites))
    }

    /// All places whose valley may reach into this stretch.
    fn sites(&self, middle: DVec3, km: f64) -> impl Iterator<Item = &Site> {
        let far = (km + 2.2 * VILLAGE_KM) / RADIUS_KM;
        let near = move |s: &&Site| DVec3::from(s.place).distance_squared(middle) < far * far;
        self.planet.all_sites().iter().filter(near)
    }

    /// The places whose rings may overlap with this one's.
    pub fn beside(&self, site: &Site) -> Vec<DVec3> {
        let middle = DVec3::from(site.place);
        let others = self
            .sites(middle, 2.2 * VILLAGE_KM)
            .filter(|s| s.id != site.id);
        others.map(|s| s.place.into()).collect()
    }

    /// The number from which the valley of a place is made.
    pub fn seed_of(&self, site: SiteId) -> u64 {
        if self.first.contains(&site) {
            self.planet.seed
        } else {
            seed_at(self.planet.seed, site)
        }
    }

    /// The rivers that may be met in the cell of this point.
    pub fn rivers_at(&self, p: DVec3) -> &[u32] {
        &self.near[self.planet.sphere.cell_at(sim(p)).index()]
    }

    /// The ground before any water is put on it, and the level of the water that
    /// reaches this far; see [`Planet::bare`].
    ///
    /// The planet knows its waters by the cell. Where the ground beside a lake falls
    /// below the lake, that would end along the straight edge between two cells, so it
    /// is given a bank before it comes there: `approximate`.
    pub fn bare(&self, p: DVec3) -> (f64, Option<f64>) {
        let (height, level) = self.planet.bare(sim(p));
        let Some(water) = level.filter(|l| height < *l) else {
            return (height, level);
        };
        let wet = |c: usize| self.planet.sea[c] || self.planet.lake[c].is_some();
        let around = self.planet.sphere.around(sim(p));
        let share: f64 = around
            .iter()
            .filter(|(c, _)| wet(c.index()))
            .map(|(_, share)| share)
            .sum();
        if share > 0.36 {
            return (height, level);
        }
        let edge = 0.16 + 0.12 * rough(p * (RADIUS_KM / 2.5), 4, 83);
        let bank = 1.0 - smooth(edge - 0.05, edge + 0.05, share);
        (height + (water + BANK_M - height) * bank, level)
    }

    /// Which way the land falls at large; see [`Planet::broad`].
    pub fn broad(&self, p: DVec3) -> f64 {
        self.planet.broad(sim(p))
    }

    /// Whether a river's valley can reach this point.
    pub fn by_a_river(&self, p: DVec3) -> bool {
        let cell = self.planet.sphere.cell_at(sim(p));
        self.near[cell.index()].iter().any(|k| {
            let river = &self.rivers[*k as usize];
            let known = river.reach + (VALLEY_KM + river.width_km()) / RADIUS_KM;
            p.distance_squared(river.middle) <= known * known
        })
    }

    /// The ground at a point, as fine as asked: without the rivers' valleys it
    /// is for seeing from far off, where they are narrower than a pixel.
    pub fn spot(&self, p: DVec3, valleys: bool) -> Spot {
        let spot = if valleys && self.by_a_river(p) {
            self.sampler.spot(&self.planet, sim(p))
        } else {
            self.planet.relief(sim(p))
        };
        if matches!(spot.wet, Wet::Sea | Wet::Lake) {
            let (height, level) = self.bare(p);
            if level.is_some_and(|l| height >= l) {
                return Spot {
                    height,
                    wet: Wet::Dry,
                    surface: height,
                };
            }
        }
        spot
    }

    /// Height of what is seen from above, kilometres above sea level.
    pub fn surface_km(&self, p: DVec3) -> f64 {
        self.quick(p).spot(p, false).surface / 1_000.0
    }
}
