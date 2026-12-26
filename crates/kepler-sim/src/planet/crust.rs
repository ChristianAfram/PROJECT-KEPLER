//! How high the land lies: continents on moving plates, ranges where plates
//! meet, rifts where they part, arcs and chains of islands, and rivers that wear
//! all of it down.
//!
//! `approximate`: plates have moved for one moment, not for an age. What their
//! speeds and edges would build is laid down in one go, and worn while it rises.

use super::grain::{Grain, Queue, hump, smooth};
use super::sphere::{Dir, RADIUS_KM, Sphere, add, cross, distance_km, dot, scale, sub, unit};
use super::sphere::{compass, from_lat_lon, lat_lon};
use super::water::flood;
use crate::dice::Dice;

/// Share of the planet that is land, drawn per seed.
const LAND: (f64, f64) = (0.29, 0.41);
/// Rounds in which the land rises and is worn down.
const AGES: usize = 60;
/// What the fastest collision lifts in all of them together, metres.
const LIFT_M: f64 = 6_400.0;
/// How strongly running water cuts into its bed.
const WEAR: f64 = 0.030;
/// How far slopes creep towards their neighbours in one round.
const CREEP: f64 = 0.012;
/// Hollows below the sea's level smaller than this are silted up, not sea.
const LEAST_SEA: usize = 30;

pub struct Crust {
    pub height: Vec<f64>,
    pub plate: Vec<u8>,
    /// Which way a cell's plate moves, in the ground's plane; 1 is fast.
    pub drift: Vec<Dir>,
    /// Young volcanic rock, 0..=1.
    pub ash: Vec<f64>,
    pub sea: Vec<bool>,
    /// How easily water cuts the rock, about 1. No two cells are alike, or all
    /// streams on a slope would run side by side.
    pub soft: Vec<f64>,
}

pub fn build(sphere: &Sphere, seed: u64) -> Crust {
    let share = Dice::new(seed, "planet-land-share", 0).range(LAND.0, LAND.1);
    let continent = continents(sphere, seed, share);
    let young = Plates::new(sphere, seed, "planet-plates", 15);
    let old = Plates::new(sphere, seed, "planet-old-plates", 15);
    let relief = Grain::new(seed, "planet-relief");

    let n = sphere.len();
    let mut base = vec![0.0; n];
    let mut lift = vec![0.0; n];
    let mut sink = vec![0.0; n];
    let mut ash = vec![0.0; n];
    let edges = young.edges(sphere, &continent);
    let worn = old.edges(sphere, &continent);
    for c in sphere.cells() {
        let (i, p) = (c.index(), sphere.centre(c));
        let s = continent[i];
        let swell = relief.rough(p, 3.5, 5);
        base[i] = floor(s, swell, relief.rough(p, 5.0, 3));
        let on_land = smooth(-0.16, 0.05, s);
        let hills = relief.crests(p, 9.0, 4).max(0.0) * smooth(0.0, 0.5, swell + 0.25);
        lift[i] = on_land * (0.10 * hills + 0.03 * (1.0 + swell));

        // Belts swing to and fro, grow and thin out along their length.
        let swing = 55.0 * relief.rough(p, 6.0, 3);
        let vigour = (0.75 + 1.1 * relief.rough(add(p, [9.0, 0.0, 0.0]), 4.5, 2)).clamp(0.12, 1.3);
        if let Some(e) = &edges[i] {
            let x = (e.away_km + swing).abs();
            let force = e.closing.max(0.0) * vigour;
            let parting = (-e.closing).max(0.0) * vigour;
            match (e.own_land, e.other_land) {
                (true, true) => {
                    lift[i] +=
                        on_land * force * (0.85 * hump(x, 20.0, 75.0) + 0.30 * hump(x, 0.0, 190.0));
                    sink[i] += on_land * parting * 1_100.0 * hump(x, 0.0, 24.0);
                    lift[i] += on_land * parting * 0.22 * hump(x, 65.0, 35.0);
                    ash[i] = parting * hump(x, 30.0, 40.0);
                }
                (true, false) => {
                    lift[i] +=
                        on_land * force * (hump(x, 75.0, 60.0) + 0.18 * hump(x, 130.0, 110.0));
                    ash[i] = force * hump(x, 75.0, 60.0);
                }
                (false, true) => base[i] -= force * 3_600.0 * hump(e.away_km, 0.0, 26.0),
                (false, false) if e.over => {
                    // Volcanoes stand one beside the other, not in a wall.
                    let cones = 0.35 + relief.crests(p, 17.0, 2);
                    let arc = (force * 1.5).min(1.0) * hump(e.away_km + 0.3 * swing, 62.0, 27.0);
                    base[i] += arc * cones.max(0.0) * 5_700.0;
                    ash[i] = arc;
                }
                (false, false) => {
                    base[i] -= force * 3_600.0 * hump(e.away_km, 0.0, 26.0);
                    base[i] += parting * 1_300.0 * hump(e.away_km, 0.0, 120.0);
                }
            }
        }
        if let Some(e) = &worn[i] {
            let x = (e.away_km + 1.4 * swing).abs();
            lift[i] += on_land * e.closing.max(0.0) * vigour * 0.46 * hump(x, 0.0, 70.0);
        }
    }
    for c in sphere.cells() {
        // No range is the same all along; without this its valleys run in parallel.
        let uneven = relief.rough(sphere.centre(c), 24.0, 2);
        lift[c.index()] *= 1.0 + 0.7 * uneven;
    }
    chains(sphere, seed, &young, &mut base, &mut ash);

    let mut rock = Dice::new(seed, "planet-rock", 0);
    let soft: Vec<f64> = (0..n).map(|_| rock.range(0.55, 1.45)).collect();
    let mut height = wear(sphere, &base, &lift, &soft);
    let lakes = Grain::new(seed, "planet-hollows");
    for c in sphere.cells() {
        let (i, p) = (c.index(), sphere.centre(c));
        if height[i] > 4_000.0 {
            // The highest peaks break under their own weight.
            height[i] = 4_000.0 + 0.6 * (height[i] - 4_000.0);
        }
        if height[i] > 0.0 {
            // Ice once scoured the cold lands; elsewhere the ground sags here and there.
            let cold = smooth(44.0, 60.0, lat_lon(p).0.abs());
            let sag = smooth(0.30, 0.75, lakes.rough(p, 7.0, 2));
            let scour = lakes.rough(p, 26.0, 2) * (0.25 + cold);
            height[i] -= sink[i] + 55.0 * sag + 60.0 * scour.max(0.0);
        }
    }
    let sea = set_sea_level(sphere, &mut height, share);
    Crust {
        height,
        drift: sphere
            .cells()
            .map(|c| young.drift(c.index(), sphere.centre(c)))
            .collect(),
        plate: young.of,
        ash,
        sea,
        soft,
    }
}

/// Height before plates and rivers have done anything, by how far inside a
/// continent a place lies.
fn floor(s: f64, swell: f64, wide: f64) -> f64 {
    let inland = 60.0 + 330.0 * smooth(0.0, 0.8, s) + 260.0 * swell * smooth(0.0, 0.3, s);
    let shelf = -20.0 - 170.0 * smooth(0.0, 0.16, -s);
    let deep = -3_700.0 + 700.0 * swell;
    let shore = shelf + (inland - shelf) * smooth(-0.03, 0.05, s);
    shore + (deep - shore) * smooth(0.13, 0.42, 0.22 * wide - s)
}

/// How far inside a continent each cell lies: 0 at the coast, falling to about
/// -1 in the open sea.
fn continents(sphere: &Sphere, seed: u64, share: f64) -> Vec<f64> {
    let mut dice = Dice::new(seed, "planet-continents", 0);
    let mut blobs: Vec<(Dir, f64)> = Vec::new();
    // The first continent reaches from the desert belt to the cold north, so that
    // all four peoples can begin on it.
    let first = from_lat_lon(dice.range(34.0, 46.0), dice.range(-180.0, 180.0));
    blobs.push((first, dice.range(0.34, 0.44)));
    let arms = 5 + dice.below(3);
    for arm in 0..arms {
        let (from, r) = blobs[dice.below(blobs.len())];
        let (lat, lon) = lat_lon(from);
        // Two arms at least go south and north; the others where they like.
        let bearing = match arm {
            0 => dice.range(150.0, 210.0),
            1 => dice.range(-30.0, 30.0),
            _ => dice.range(0.0, 360.0),
        };
        let away = r * dice.range(0.9, 1.35);
        let to = ahead(from_lat_lon(lat, lon), bearing, away);
        if lat_lon(to).0 > -12.0 {
            blobs.push((to, dice.range(0.20, 0.38)));
        }
    }
    let others = 3 + dice.below(4);
    for _ in 0..others {
        let mut best = (f64::MIN, first);
        for _ in 0..6 {
            let d = unit([dice.bell(), dice.bell(), dice.bell()]);
            let clear = blobs
                .iter()
                .map(|(b, r)| distance_km(*b, d) / RADIUS_KM - r);
            let clear = clear.fold(f64::MAX, f64::min);
            if clear > best.0 {
                best = (clear, d);
            }
        }
        let mut at = best.1;
        for _ in 0..=dice.below(4) {
            let r = dice.range(0.16, 0.36);
            blobs.push((at, r));
            at = ahead(at, dice.range(0.0, 360.0), r * dice.range(0.9, 1.4));
        }
    }

    let bend = Grain::new(seed, "planet-bend");
    let coast = Grain::new(seed, "planet-coast");
    let inside: Vec<f64> = sphere
        .cells()
        .map(|c| {
            let p = sphere.centre(c);
            let q = unit(add(p, scale(bend.push(p, 2.3, 4), 0.30)));
            let near = blobs
                .iter()
                .map(|(b, r)| (5.0 * (1.0 - distance_km(*b, q) / RADIUS_KM / r)).exp());
            (near.sum::<f64>()).ln() / 5.0
                + 0.66 * coast.rough(p, 2.6, 3)
                + 0.13 * coast.rough(p, 21.0, 3)
        })
        .collect();
    let level = level_for(sphere, &inside, share);
    inside.iter().map(|x| x - level).collect()
}

/// The point reached from `from` after `away` radians on this bearing.
fn ahead(from: Dir, bearing: f64, away: f64) -> Dir {
    let (east, north) = compass(from);
    let (s, c) = bearing.to_radians().sin_cos();
    let way = add(scale(east, s), scale(north, c));
    unit(add(scale(from, away.cos()), scale(way, away.sin())))
}

/// The value above which `share` of the planet's area lies.
fn level_for(sphere: &Sphere, values: &[f64], share: f64) -> f64 {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|a, b| values[*b].total_cmp(&values[*a]).then(a.cmp(b)));
    let areas = sphere.cells().map(|c| sphere.area_km2(c));
    let mut left = share * areas.sum::<f64>();
    for &i in &order {
        left -= sphere.area_km2(super::sphere::CellId(i as u32));
        if left <= 0.0 {
            return values[i];
        }
    }
    values[order[order.len() - 1]]
}

// ---- plates ----------------------------------------------------------------

struct Plates {
    of: Vec<u8>,
    /// Axis each plate turns about, as long as its speed; 1 is fast.
    turns: Vec<Dir>,
}

/// The nearest edge of a cell's own plate.
struct Edge {
    away_km: f64,
    /// Speed at which the plates run into each other; negative if they part.
    closing: f64,
    own_land: bool,
    other_land: bool,
    /// Whether this is the plate that stays on top where two sea floors meet.
    over: bool,
}

impl Plates {
    fn new(sphere: &Sphere, seed: u64, stream: &str, about: usize) -> Self {
        let mut dice = Dice::new(seed, stream, 0);
        let count = about - 2 + dice.below(5);
        let mut middles: Vec<(Dir, f64)> = Vec::new();
        while middles.len() < count {
            let d = unit([dice.bell(), dice.bell(), dice.bell()]);
            let apart = middles.iter().all(|m| distance_km(m.0, d) > 420.0);
            if apart || dice.chance(0.05) {
                middles.push((d, dice.range(0.75, 1.35)));
            }
        }
        let turns = middles
            .iter()
            .map(|_| {
                let axis = unit([dice.bell(), dice.bell(), dice.bell()]);
                scale(axis, dice.range(0.35, 1.0))
            })
            .collect();
        let bend = Grain::new(seed, stream);
        let of = sphere
            .cells()
            .map(|c| {
                let p = sphere.centre(c);
                let q = unit(add(p, scale(bend.push(p, 1.9, 5), 0.42)));
                let mut best = (f64::MAX, 0);
                for (k, (m, size)) in middles.iter().enumerate() {
                    let far = distance_km(*m, q) / size;
                    if far < best.0 {
                        best = (far, k);
                    }
                }
                best.1 as u8
            })
            .collect();
        Self { of, turns }
    }

    fn drift(&self, i: usize, at: Dir) -> Dir {
        cross(self.turns[usize::from(self.of[i])], at)
    }

    fn edges(&self, sphere: &Sphere, continent: &[f64]) -> Vec<Option<Edge>> {
        let n = sphere.len();
        let mut facing: Vec<Option<(u8, f64, f64)>> = vec![None; n];
        for c in sphere.cells() {
            let i = c.index();
            let ring = sphere.neighbours(c);
            let others = ring.iter().map(|m| self.of[m.index()]);
            let Some(other) = others.filter(|p| *p != self.of[i]).min() else {
                continue;
            };
            let p = sphere.centre(c);
            let (mut to, mut far, mut count) = ([0.0; 3], 0.0, 0.0);
            for m in ring.iter().filter(|m| self.of[m.index()] == other) {
                to = add(to, sub(sphere.centre(*m), p));
                far += continent[m.index()];
                count += 1.0;
            }
            let theirs = cross(self.turns[usize::from(other)], p);
            let closing = dot(sub(self.drift(i, p), theirs), unit(to));
            facing[i] = Some((other, closing, far / count));
        }
        // The edge is jagged from cell to cell; the force on it is not.
        for _ in 0..14 {
            let before = facing.clone();
            for c in sphere.cells() {
                let i = c.index();
                if let Some((other, closing, far)) = before[i] {
                    let (mut sum, mut land, mut count) = (closing, far, 1.0);
                    for m in sphere.neighbours(c) {
                        let same = self.of[m.index()] == self.of[i];
                        if let Some((o, x, f)) = before[m.index()]
                            && same
                            && o == other
                        {
                            sum += x;
                            land += f;
                            count += 1.0;
                        }
                    }
                    facing[i] = Some((other, sum / count, land / count));
                }
            }
        }
        let mut away = vec![f64::MAX; n];
        let mut from = vec![usize::MAX; n];
        let mut queue = Queue::default();
        for i in (0..n).filter(|i| facing[*i].is_some()) {
            away[i] = 0.0;
            from[i] = i;
            queue.push(0.0, i);
        }
        while let Some((far, i)) = queue.pop() {
            if far > away[i] || far > 420.0 {
                continue;
            }
            let c = super::sphere::CellId(i as u32);
            for m in sphere.neighbours(c) {
                let j = m.index();
                let next = far + sphere.distance_km(c, *m);
                if self.of[j] == self.of[i] && next < away[j] {
                    away[j] = next;
                    from[j] = from[i];
                    queue.push(next, j);
                }
            }
        }
        (0..n)
            .map(|i| {
                let source = *from.get(i)?;
                let (other, closing, far) = *facing.get(source)?.as_ref()?;
                Some(Edge {
                    away_km: away[i],
                    closing,
                    own_land: continent[source] > -0.20,
                    other_land: far > -0.20,
                    over: self.of[i] < other,
                })
            })
            .collect()
    }
}

/// Islands in a row where a plate slides over a hot spot: the youngest highest,
/// the oldest sunk again.
fn chains(sphere: &Sphere, seed: u64, plates: &Plates, base: &mut [f64], ash: &mut [f64]) {
    let mut dice = Dice::new(seed, "planet-hot-spots", 0);
    let count = 5 + dice.below(5);
    let shape = Grain::new(seed, "planet-hot-spots");
    let mut cones: Vec<(Dir, f64, f64)> = Vec::new();
    for _ in 0..count {
        let mut at = unit([dice.bell(), dice.bell(), dice.bell()]);
        let i = sphere.cell_at(at).index();
        let mut way = plates.drift(i, at);
        let peak = dice.range(4_700.0, 6_800.0);
        for k in 0..5 + dice.below(5) {
            let left = 1.0 - 0.11 * k as f64;
            cones.push((
                at,
                peak * left * dice.range(0.8, 1.1),
                dice.range(20.0, 40.0),
            ));
            let aside = scale(cross(at, unit(way)), dice.range(-0.4, 0.4));
            at = unit(add(
                at,
                scale(add(unit(way), aside), dice.range(0.045, 0.085)),
            ));
            way = plates.drift(sphere.cell_at(at).index(), at);
        }
    }
    for c in sphere.cells() {
        let (i, p) = (c.index(), sphere.centre(c));
        for (at, high, wide) in &cones {
            let far = distance_km(*at, p) * (1.0 + 0.5 * shape.rough(p, 14.0, 2));
            if far < 4.0 * wide && base[i] < 200.0 {
                let cone = hump(far, 0.0, *wide);
                base[i] += high * cone;
                ash[i] = ash[i].max(cone);
            }
        }
    }
}

// ---- wear ------------------------------------------------------------------

/// The land rises and rivers cut into it, round after round, which is what
/// gives ranges their ridges and valleys that branch.
fn wear(sphere: &Sphere, base: &[f64], lift: &[f64], soft: &[f64]) -> Vec<f64> {
    let n = sphere.len();
    let mut height = base.to_vec();
    let mut before = height.clone();
    for _ in 0..AGES {
        for i in 0..n {
            height[i] += lift[i] * LIFT_M / AGES as f64;
        }
        let sea: Vec<bool> = height.iter().map(|h| *h <= 0.0).collect();
        let flood = flood(sphere, &height, soft, |i| sea[i].then_some(0.0));
        let mut gathers = vec![1.0_f64; n];
        for &i in flood.order.iter().rev() {
            if let Some(d) = flood.drain[i] {
                gathers[d] += gathers[i];
            }
        }
        // Lowest first, so that what is downstream has been worn already.
        for &i in &flood.order {
            if let Some(d) = flood.drain[i] {
                let cut = WEAR * soft[i] * gathers[i].sqrt();
                let filled = flood.level[i];
                height[i] = (filled + cut * height[d].max(0.0)) / (1.0 + cut);
            }
        }
        before.copy_from_slice(&height);
        for c in sphere.cells() {
            let i = c.index();
            if before[i] > 0.0 {
                let ring = sphere.neighbours(c);
                let sum: f64 = ring.iter().map(|m| before[m.index()].max(0.0)).sum();
                height[i] += CREEP * (sum / ring.len() as f64 - before[i]);
            }
        }
    }
    height
}

/// Moves all heights so that the sea covers what it should, and says where it
/// is. Small hollows cut off from it become low ground.
fn set_sea_level(sphere: &Sphere, height: &mut [f64], share: f64) -> Vec<bool> {
    let level = level_for(sphere, height, share);
    for h in height.iter_mut() {
        *h -= level;
        if h.abs() < 1.0 {
            *h = if *h > 0.0 { 1.0 } else { -1.0 };
        }
    }
    let mut sea = vec![false; height.len()];
    let mut seen = vec![false; height.len()];
    for start in sphere.cells() {
        if seen[start.index()] || height[start.index()] > 0.0 {
            continue;
        }
        let mut found = vec![start];
        seen[start.index()] = true;
        let mut next = 0;
        while next < found.len() {
            for m in sphere.neighbours(found[next]) {
                if !seen[m.index()] && height[m.index()] < 0.0 {
                    seen[m.index()] = true;
                    found.push(*m);
                }
            }
            next += 1;
        }
        for c in &found {
            if found.len() >= LEAST_SEA {
                sea[c.index()] = true;
            } else {
                height[c.index()] = 2.0 + 0.02 * -height[c.index()].max(-900.0);
            }
        }
    }
    sea
}
