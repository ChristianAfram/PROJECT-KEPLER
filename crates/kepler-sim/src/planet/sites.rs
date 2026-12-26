//! Where a village could stand, and why there.
//!
//! Every land cell offers up to three places: beside its river, on its shore,
//! and beside the largest river that comes in. Each is judged by what the people
//! of its homeland live on. The reasons stay with the site as points, so that
//! the game can say why a village stands where it does.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Planet;
use super::grain::{Grain, smooth};
use super::local::LocalClimate;
use super::sphere::{CellId, Dir, RADIUS_KM, add, cross, distance_km, scale, sub, unit};
use super::surface::{Reach, Wet, river_beside};
use super::water::{Flow, width_m};
use crate::homeland::Homeland;

/// No two sites lie nearer to each other, kilometres. Two hours on foot, so that
/// the fields and woods of one do not reach into those of the other.
pub const APART_KM: f64 = 8.0;
/// Points out of 1,000 from which a place is good enough to settle.
pub const GOOD: i32 = 430;
/// Points from which a place feeds a village at all: the last to be settled.
pub const POOR: i32 = 250;
/// A river so near runs through the village's own land, metres.
pub const BESIDE_M: f64 = 1_000.0;
/// Places a cell can offer. A site's number is its cell's times this and more.
const OFFERS: u32 = 3;

/// Stays the same for the same seed and planet version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SiteId(pub u32);

impl std::fmt::Display for SiteId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "s{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reason {
    /// Sweet water, and the fish in it.
    Water,
    /// Ground for fields, gardens or grazing.
    Soil,
    /// Timber, and game under the trees.
    Wood,
    /// A shore where boats lie safe, and what they bring home.
    Harbour,
    /// Where ways meet that must cross a river.
    Crossing,
    /// A slope no field or street can hold to; counts against the place.
    Steep,
    /// Cold, heat or drought beyond what its people are used to; counts against.
    Harsh,
}

impl Reason {
    pub const ALL: [Self; 7] = [
        Self::Water,
        Self::Soil,
        Self::Wood,
        Self::Harbour,
        Self::Crossing,
        Self::Steep,
        Self::Harsh,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Water => "water",
            Self::Soil => "soil",
            Self::Wood => "wood",
            Self::Harbour => "harbour",
            Self::Crossing => "crossing",
            Self::Steep => "steep",
            Self::Harsh => "harsh",
        }
    }
}

/// Points for each reason, in the order of [`Reason::ALL`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reasons(pub [i32; 7]);

impl Reasons {
    pub fn get(&self, reason: Reason) -> i32 {
        self.0[reason as usize]
    }

    /// Of 1,000.
    pub fn score(&self) -> i32 {
        self.0.iter().sum::<i32>().max(0)
    }

    /// What speaks for the place, the weightiest first.
    pub fn for_it(&self) -> Vec<(Reason, i32)> {
        let mut found: Vec<_> = Reason::ALL.map(|r| (r, self.get(r))).to_vec();
        found.retain(|r| r.1 > 0);
        found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        found
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Site {
    pub id: SiteId,
    pub cell: CellId,
    /// The middle of the village to be, on dry ground.
    pub place: Dir,
    pub homeland: Homeland,
    pub reasons: Reasons,
    /// Water of the largest river within [`BESIDE_M`], cubic metres a second.
    pub river_m3_s: f64,
    pub climate: LocalClimate,
}

impl Site {
    /// Whether it is one of the poorer places, which nobody takes before the good
    /// ones near by are gone.
    pub fn is_poor(&self) -> bool {
        self.score() < GOOD
    }

    pub fn score(&self) -> i32 {
        self.reasons.score()
    }
}

/// Points a full measure of each good thing is worth to the people of a land:
/// water, soil, wood, harbour, crossing.
pub(crate) fn worth(homeland: Homeland) -> [f64; 5] {
    match homeland {
        Homeland::Valley => [240.0, 380.0, 90.0, 190.0, 100.0],
        // All that grows there grows from the river.
        Homeland::Desert => [560.0, 180.0, 20.0, 140.0, 100.0],
        Homeland::Woods => [230.0, 150.0, 340.0, 180.0, 100.0],
        // Fish under the ice, and grazing for the herd.
        Homeland::Snow => [380.0, 160.0, 150.0, 230.0, 80.0],
    }
}

/// All places of a planet, the best first.
#[derive(Clone, Debug, Default)]
pub(super) struct Sites {
    all: Vec<Site>,
    /// So many of them are good.
    good: usize,
    /// Every site's place in `all`, by number.
    by_id: Vec<(SiteId, u32)>,
}

impl Sites {
    fn new(all: Vec<Site>) -> Self {
        let numbers = all.iter().zip(0..);
        let mut by_id: Vec<(SiteId, u32)> = numbers.map(|(s, k)| (s.id, k)).collect();
        by_id.sort_unstable();
        Self {
            good: all.partition_point(|s| !s.is_poor()),
            by_id,
            all,
        }
    }
}

impl Planet {
    /// All good places for a village, the best first, never nearer to each other
    /// than [`APART_KM`].
    pub fn sites(&self) -> &[Site] {
        &self.sites.all[..self.sites.good]
    }

    /// The poorer places, the best first, as far from each other and from the good
    /// ones.
    pub fn poor_sites(&self) -> &[Site] {
        &self.sites.all[self.sites.good..]
    }

    /// Good and poorer places, the best first.
    pub fn all_sites(&self) -> &[Site] {
        &self.sites.all
    }

    pub fn site(&self, id: SiteId) -> Option<&Site> {
        let k = self.sites.by_id.binary_search_by_key(&id, |s| s.0).ok()?;
        self.sites.all.get(self.sites.by_id[k].1 as usize)
    }

    /// All sites in a cell, by number.
    pub fn sites_in(&self, c: CellId) -> impl Iterator<Item = &Site> {
        let from = SiteId(c.0 * OFFERS);
        let first = self.sites.by_id.partition_point(|s| s.0 < from);
        let here = self.sites.by_id[first..].iter();
        let here = here.take_while(move |s| s.0.0 < from.0 + OFFERS);
        here.map(|s| &self.sites.all[s.1 as usize])
    }

    /// Good sites within so many kilometres as the crow flies, the best first.
    pub fn sites_near(&self, place: Dir, km: f64) -> impl Iterator<Item = &Site> {
        let near = move |s: &&Site| distance_km(s.place, place) <= km;
        self.sites().iter().filter(near)
    }

    /// Where the first four villages stand, in the order of [`Homeland::ALL`]:
    /// good places, close together, on one piece of land if one has room for all
    /// four peoples. `None` only if the planet has no place at all for one.
    pub fn first_sites(&self) -> Option<[Site; 4]> {
        // The calendar's summer is that of the north, and four villages are wanted
        // that live by it. The south is only taken if the north has no room.
        let on_one = |north| {
            let mut lands = 0..self.continents.len() as u16;
            lands.find_map(|k| self.first_among(Some(k), north))
        };
        on_one(true)
            .or_else(|| on_one(false))
            .or_else(|| self.first_among(None, false))
    }

    fn first_among(&self, continent: Option<u16>, north: bool) -> Option<[Site; 4]> {
        let of = |land: Homeland| -> Vec<Site> {
            let here = |s: &&Site| {
                s.homeland == land
                    && !(north && self.is_southern(s.place))
                    && continent.is_none_or(|k| self.continent[s.cell.index()] == Some(k))
            };
            self.sites().iter().filter(here).copied().collect()
        };
        let peoples = Homeland::ALL.map(of);
        if peoples.iter().any(Vec::is_empty) {
            return None;
        }
        // The valley lies in the middle; the others are looked for around it.
        let mut best: Option<(f64, [Site; 4])> = None;
        for start in peoples[0].iter().take(ANCHORS) {
            let days = self.days_from(start.cell);
            let mut chosen = [*start; 4];
            let mut cost = -f64::from(start.score());
            for (k, people) in peoples.iter().enumerate().skip(1) {
                let price = |s: &Site| {
                    let far = match days[s.cell.index()] {
                        d if d.is_finite() => d,
                        // Over the sea: only if there is no other way.
                        _ => 1_000.0 + distance_km(start.place, s.place),
                    };
                    let close = chosen[..k].iter().map(|c| distance_km(c.place, s.place));
                    let crowded = close.fold(f64::MAX, f64::min) < FIRST_APART_KM;
                    12.0 * far - f64::from(s.score()) + if crowded { 1e6 } else { 0.0 }
                };
                let near = people.iter().map(|s| (price(s), s));
                let (price, site) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
                chosen[k] = *site;
                cost += price;
            }
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, chosen));
            }
        }
        best.map(|b| b.1)
    }
}

/// Valley sites tried as the middle of the first four villages.
const ANCHORS: usize = 40;
/// The first four villages found their own daughters before they meet.
const FIRST_APART_KM: f64 = 110.0;

// ---- the search ------------------------------------------------------------

pub(super) fn find(planet: &Planet) -> Sites {
    let chance = Grain::new(planet.seed, "planet-sites");
    let running = |c: CellId| planet.has_water(c).then(|| planet.reach(c)).flatten();
    let rivers: Vec<Option<Reach>> = planet.sphere.cells().map(running).collect();
    let mut offers: Vec<Site> = Vec::new();
    for c in planet.sphere.cells() {
        let dead = matches!(
            planet.plants[c.index()],
            super::Plants::Ice | super::Plants::Rock
        );
        if !planet.is_land(c) || dead {
            continue;
        }
        let sources = planet.sources_near(c);
        let near = sources.iter().filter_map(|m| rivers[m.index()].as_ref());
        let near: Vec<&Reach> = near.collect();
        for offer in 0..OFFERS {
            let Some(place) = place(planet, c, offer, &near, &chance) else {
                continue;
            };
            if planet.sphere.cell_at(place) != c {
                continue;
            }
            let judged = judge(planet, c, place, offer, &near);
            let (Some((reasons, height)), Some(homeland)) = (judged, planet.homeland[c.index()])
            else {
                continue;
            };
            if reasons.score() >= POOR {
                offers.push(Site {
                    id: SiteId(c.0 * OFFERS + offer),
                    cell: c,
                    place,
                    homeland,
                    reasons,
                    river_m3_s: river_beside(place, &near, BESIDE_M),
                    climate: planet.climate_at(place, height, homeland),
                });
            }
        }
    }
    offers.sort_by(|a, b| b.score().cmp(&a.score()).then(a.id.cmp(&b.id)));
    let mut taken: BTreeMap<CellId, Vec<Dir>> = BTreeMap::new();
    offers.retain(|s| {
        let mut around = planet.sphere.neighbours(s.cell).to_vec();
        around.push(s.cell);
        let mut others = around.iter().filter_map(|c| taken.get(c)).flatten();
        let free = others.all(|o| distance_km(*o, s.place) >= APART_KM);
        if free {
            taken.entry(s.cell).or_default().push(s.place);
        }
        free
    });
    Sites::new(offers)
}

/// A place in this cell to look at.
fn place(planet: &Planet, c: CellId, offer: u32, near: &[&Reach], chance: &Grain) -> Option<Dir> {
    let p = planet.sphere.centre(c);
    // 0 to 1, by where the cell lies.
    let luck = (0.5 + chance.rough(p, 47.0 + 3.0 * f64::from(offer), 1)).clamp(0.0, 1.0);
    let beside = |reach: &Reach, from: f64, to: f64| {
        let last = (reach.way.len() - 2) as f64;
        let k = ((from + (to - from) * luck) * last) as usize;
        let (a, b) = (reach.way[k].0, reach.way[k + 1].0);
        let side = if chance.rough(p, 91.0, 1) > 0.0 {
            1.0
        } else {
            -1.0
        };
        let off = width_m(reach.m3_s) / 2.0 + 170.0;
        let aside = scale(unit(cross(a, sub(b, a))), side * off / 1_000.0 / RADIUS_KM);
        unit(add(a, aside))
    };
    match offer {
        0 => near
            .iter()
            .find(|r| r.from == c)
            .map(|r| beside(r, 0.04, 0.42)),
        1 => {
            // Shores: from the centre towards the water, back from its edge.
            let wet = |m: &&CellId| !planet.is_land(**m);
            let water: Vec<CellId> = planet
                .sphere
                .neighbours(c)
                .iter()
                .filter(wet)
                .copied()
                .collect();
            let to = *water
                .get((luck * water.len() as f64) as usize)
                .or(water.last())?;
            let to = planet.sphere.centre(to);
            let on = |t: f64| unit(add(scale(p, 1.0 - t), scale(to, t)));
            let wet_at = |t: f64| planet.relief(on(t)).wet != Wet::Dry;
            let steps = 12;
            let first = (1..=steps)
                .map(|k| f64::from(k) / f64::from(steps))
                .find(|t| wet_at(*t))?;
            let (mut dry, mut wet) = (first - 1.0 / f64::from(steps), first);
            for _ in 0..6 {
                let half = f64::midpoint(dry, wet);
                if wet_at(half) {
                    wet = half;
                } else {
                    dry = half;
                }
            }
            // Some 300 m back from the edge.
            Some(on((dry - 0.016).max(0.0)))
        }
        _ => {
            let into = near
                .iter()
                .filter(|r| r.to == c && Flow::of(r.m3_s) >= Flow::Brook);
            let most = into.max_by(|a, b| a.m3_s.total_cmp(&b.m3_s).then(b.from.cmp(&a.from)));
            most.map(|r| beside(r, 0.60, 0.94))
        }
    }
}

/// What speaks for a place and against it, and its height. `None` if nobody could
/// build there.
fn judge(
    planet: &Planet,
    c: CellId,
    place: Dir,
    offer: u32,
    near: &[&Reach],
) -> Option<(Reasons, f64)> {
    let i = c.index();
    let here = planet.spot_among(place, near);
    if here.wet != Wet::Dry || here.height < 0.6 {
        return None;
    }
    let homeland = planet.homeland[i]?;
    // How much the ground rises over a village's width.
    let step = 260.0 / 1_000.0 / RADIUS_KM;
    let (east, north) = super::sphere::compass(place);
    let mut rise: f64 = 0.0;
    for (x, y) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
        let p = unit(add(
            place,
            add(scale(east, x * step), scale(north, y * step)),
        ));
        let there = planet.spot_among(p, near);
        rise = rise.max((there.surface - here.surface).abs() / 260.0);
    }
    if rise > 0.30 {
        return None;
    }

    let ring = planet.sphere.neighbours(c);
    let beside = match offer {
        1 => Flow::of(near.iter().find(|r| r.from == c).map_or(0.0, |r| r.m3_s)),
        0 => planet.flow_at(c),
        _ => {
            let into = near.iter().filter(|r| r.to == c).map(|r| r.m3_s);
            Flow::of(into.fold(0.0, f64::max))
        }
    };
    let mut sweet = ring.iter().filter_map(|m| planet.lake[m.index()]);
    let sweet_lake = sweet.any(|l| !planet.lakes[usize::from(l)].salt);
    // A shore's own river may run some way off.
    let far = if offer == 1 { 0.9 } else { 1.0 };
    let water: f64 = far
        * match beside {
            Flow::Wash => 0.05,
            Flow::Brook => 0.45,
            Flow::Stream => 0.85,
            Flow::River | Flow::GreatRiver => 1.0,
        };
    let water = if sweet_lake && offer == 1 {
        water.max(0.95)
    } else {
        water
    };

    // In dry land the river makes the soil, by hand and by flood.
    let watered = if homeland == Homeland::Desert && beside >= Flow::Stream {
        0.75
    } else {
        0.0
    };
    let soil = planet.soil[i].max(watered);
    let around = ring.iter().map(|m| planet.wood[m.index()]).sum::<f64>() / ring.len() as f64;
    let wood = (0.7 * planet.wood[i] + 0.3 * around).min(1.0);

    let sea = ring.iter().filter(|m| planet.sea[m.index()]);
    let sheltered = sea.map(|m| {
        let around = planet.sphere.neighbours(*m);
        let land = around.iter().filter(|x| !planet.sea[x.index()]).count();
        land as f64 / around.len() as f64
    });
    let sheltered = sheltered.fold(0.0, f64::max);
    let mouth = planet.drain[i].is_some_and(|d| planet.sea[d.index()]) && beside.is_river();
    let harbour = match offer {
        1 if sheltered > 0.0 => (0.40 + 0.70 * sheltered + if mouth { 0.2 } else { 0.0 }).min(1.0),
        1 => 0.5,
        0 if mouth => 0.5,
        _ => 0.0,
    };

    let into = near
        .iter()
        .filter(|r| r.to == c && Flow::of(r.m3_s).is_river());
    let meet = into.count();
    let crossing: f64 = match beside {
        Flow::River => 0.6,
        Flow::GreatRiver => 0.45,
        Flow::Stream => 0.25,
        _ => 0.0,
    };
    let crossing = (crossing + 0.4 * (meet.saturating_sub(1)).min(1) as f64).min(1.0);
    let crossing = if offer == 1 { crossing * 0.5 } else { crossing };

    let steep = smooth(0.06, 0.30, rise) * 300.0;
    let warm = planet.warmth[i].iter().copied().fold(f64::MIN, f64::max);
    let mean = planet.mean_warmth(c);
    let harsh = match homeland {
        Homeland::Snow => 350.0 * smooth(10.0, 2.0, warm) + 250.0 * smooth(-4.0, -16.0, mean),
        Homeland::Valley => {
            160.0 * smooth(20.0, 28.0, mean) + 160.0 * smooth(500.0, 250.0, planet.year_rain(c))
        }
        Homeland::Woods => 160.0 * smooth(20.0, 28.0, mean),
        Homeland::Desert => 200.0 * smooth(12.0, 2.0, mean),
    };
    let good = [water, soil, wood, harbour, crossing];
    let worth = worth(homeland);
    let mut points = [0; 7];
    for (k, share) in good.into_iter().enumerate() {
        points[k] = (share * worth[k]).round() as i32;
    }
    points[5] = -(steep.round() as i32);
    points[6] = -(harsh.round() as i32);
    Some((Reasons(points), here.height))
}
