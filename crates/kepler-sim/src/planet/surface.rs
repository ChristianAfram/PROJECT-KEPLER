//! The ground between the cells: one continuous surface that meets every
//! cell's height at its centre, with the rivers cut into it.
//!
//! `approximate`: hills between two centres are seeded noise as rough as the
//! land around, not the work of water; rivers wind by noise.

use super::Planet;
use super::grain::{Grain, smooth};
use super::life::{self, Plants};
use super::sphere::{CellId, Dir, RADIUS_KM, Sphere, add, cross, dot, scale, sub, unit};
use super::water::{Flow, Water, width_m};

/// Waves per radius of the largest hills between cells (30 km), and how many
/// times they are halved (down to 200 m).
const HILLS: f64 = 34.0;
const HALVINGS: u32 = 8;
/// How many of them are left in [`Planet::broad`].
const BROAD: u32 = 4;
/// How far a cell's height is heard. Less than the distance to a cell that is no
/// neighbour of the nearest one, more than to the farthest point between cells.
const HEARD_KM: f64 = 20.0;
/// How far from its centre a cell's rivers meet, at most.
const STRAY_KM: f64 = 7.0;
/// Straight pieces a river is drawn with from one cell to the next.
const PIECES: usize = 48;
/// A river's level ground gives way to the hills over this distance, metres.
const VALLEY_SIDE_M: f64 = 1_300.0;
/// Farther than this from a river nothing knows of it.
const VALLEY_MOST_M: f64 = 6_000.0;

#[derive(Clone, Debug)]
pub struct Surface {
    hills: Grain,
    bends: Grain,
    /// How rough the land is around each cell, metres.
    rough: Vec<f64>,
    /// Height of the cell less that of the hill that noise puts there.
    base: Vec<f64>,
    /// Slope at the cell's centre, metres a radian.
    slope: Vec<Dir>,
    /// The cell that brings most of the water.
    trunk: Vec<Option<CellId>>,
    /// Where in the cell its rivers meet.
    meet: Vec<Dir>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wet {
    Dry,
    River,
    Lake,
    Sea,
}

/// What is at one point.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// Metres above the sea; the bed where there is water.
    pub height: f64,
    pub wet: Wet,
    /// Metres above the sea of the water's surface, or of the dry ground.
    pub surface: f64,
}

/// A river's way from one cell to the next.
#[derive(Clone, Debug)]
pub struct Reach {
    pub from: CellId,
    pub to: CellId,
    pub m3_s: f64,
    /// Points on the way and the water's height at each, metres.
    pub way: Vec<(Dir, f64)>,
    /// How far the way strays from its middle point, on the unit sphere.
    reach: f64,
}

impl Surface {
    pub fn new(sphere: &Sphere, seed: u64, height: &[f64], water: &Water) -> Self {
        let hills = Grain::new(seed, "planet-hills");
        let n = sphere.len();
        let mut trunk: Vec<Option<CellId>> = vec![None; n];
        for c in sphere.cells() {
            if let Some(d) = water.drain[c.index()] {
                let best = trunk[d.index()].map_or(-1.0, |b| water.flow[b.index()]);
                if water.flow[c.index()] > best {
                    trunk[d.index()] = Some(c);
                }
            }
        }
        let bends = Grain::new(seed, "planet-river-bends");
        let wet = |m: &CellId| water.lake[m.index()].is_some() || height[m.index()] < 0.0;
        let meeting = |c: CellId| {
            let p = sphere.centre(c);
            let shore = sphere.neighbours(c).iter().any(wet);
            let far = if shore { 0.35 } else { 1.0 } * STRAY_KM / RADIUS_KM;
            let off = bends.push(p, 73.0, 1);
            let off = sub(off, scale(p, dot(off, p)));
            let length = dot(off, off).sqrt();
            unit(add(
                p,
                scale(off, far * (2.0 * length).min(1.0) / length.max(1e-9)),
            ))
        };
        let mut surface = Self {
            hills,
            meet: sphere.cells().map(meeting).collect(),
            bends,
            rough: vec![0.0; n],
            base: vec![0.0; n],
            slope: vec![[0.0; 3]; n],
            trunk,
        };
        for c in sphere.cells() {
            let i = c.index();
            let ring = sphere.neighbours(c);
            let rise = |m: &CellId| (height[m.index()].max(-300.0) - height[i].max(-300.0)).abs();
            let mean = ring.iter().map(rise).sum::<f64>() / ring.len() as f64;
            surface.rough[i] = (12.0 + 0.62 * mean).min(900.0);
        }
        for c in sphere.cells() {
            let i = c.index();
            let p = sphere.centre(c);
            surface.base[i] = height[i] - surface.hill(p, surface.rough[i], HALVINGS);
            let ring = sphere.neighbours(c);
            let sum = ring.iter().fold([0.0; 3], |s, m| {
                let way = sub(sphere.centre(*m), p);
                // A cliff under the sea says nothing about the shore above it.
                let floor = if height[i] > 0.0 { -60.0 } else { f64::MIN };
                let rise = height[m.index()].max(floor) - height[i];
                let rise = rise / dot(way, way).sqrt();
                add(s, scale(unit(way), rise))
            });
            let sum = scale(sum, 2.0 / ring.len() as f64);
            surface.slope[i] = sub(sum, scale(p, dot(sum, p)));
        }
        surface
    }

    fn hill(&self, p: Dir, rough: f64, halvings: u32) -> f64 {
        let soft = self.hills.rough(p, HILLS, halvings);
        let sharp = 0.6 * self.hills.crests(p, HILLS * 0.7, halvings);
        rough * (soft + (sharp - soft) * smooth(120.0, 420.0, rough))
    }

    /// Every cell near by says how the ground would run on from its centre, and
    /// is heard the more the nearer it is; at a centre nobody else is. The hills
    /// between the cells come on top.
    fn plain(&self, sphere: &Sphere, p: Dir, around: &[(CellId, f64); 3]) -> f64 {
        let (mut sum, mut weights) = (0.0, 0.0);
        let mut hear = |c: CellId| {
            let i = c.index();
            let off = sub(p, sphere.centre(c));
            let far = dot(off, off) * (RADIUS_KM / HEARD_KM).powi(2);
            if far < 1.0 {
                let weight = (1.0 - far).powi(2) / (far + 1e-9);
                weights += weight;
                sum += weight * (self.base[i] + dot(self.slope[i], off));
            }
        };
        let c = around[0].0;
        hear(c);
        sphere.neighbours(c).iter().for_each(|m| hear(*m));
        sum / weights
    }

    fn hills_at(&self, p: Dir, around: &[(CellId, f64); 3], halvings: u32) -> f64 {
        let rough = around
            .iter()
            .map(|(c, share)| share * self.rough[c.index()]);
        self.hill(p, rough.sum(), halvings)
    }
}

impl Planet {
    /// What grows at a point.
    pub fn plants_at(&self, p: Dir) -> Plants {
        let around = self.sphere.around(p);
        let mean = |of: &dyn Fn(usize) -> f64| -> f64 {
            around.iter().map(|(c, share)| share * of(c.index())).sum()
        };
        // Climate changes slowly, but no wood ends along a line.
        let ragged = 1.0 + 0.16 * self.surface.bends.rough(p, 60.0, 4);
        let warmest = |i: usize| self.warmth[i].iter().copied().fold(f64::MIN, f64::max);
        let year = |i: usize| self.warmth[i].iter().sum::<f64>() / 4.0;
        life::plants(
            mean(&year),
            mean(&warmest) + 8.0 * (ragged - 1.0),
            mean(&|i| self.damp[i]) * ragged,
            mean(&|i| self.steep[i]),
            Flow::of(if self.is_land(around[0].0) {
                self.flow[around[0].0.index()]
            } else {
                0.0
            }),
        )
    }

    /// The ground at a point, without the valleys that rivers cut between two
    /// cells. Meant for maps, on which these are too narrow to be seen.
    pub fn relief(&self, p: Dir) -> Spot {
        let around = self.sphere.around(p);
        self.wet(self.uncut(p, &around), &around)
    }

    /// The ground of [`Planet::relief`] before any water is put on it, metres
    /// above the sea, and the level to which a sea or lake reaching this far
    /// covers it. It is wet where the first is below the second, and both run on
    /// smoothly across the shore.
    pub fn bare(&self, p: Dir) -> (f64, Option<f64>) {
        let around = self.sphere.around(p);
        let sea = around.iter().any(|a| self.sea[a.0.index()]);
        let lakes = around.iter().filter_map(|a| self.lake[a.0.index()]);
        let levels = lakes.map(|l| self.lakes[usize::from(l)].level);
        let level = levels.chain(sea.then_some(0.0)).reduce(f64::max);
        (self.uncut(p, &around), level)
    }

    /// The land without its hills of less than some three kilometres, metres
    /// above the sea: which way it falls at large.
    pub fn broad(&self, p: Dir) -> f64 {
        let around = self.sphere.around(p);
        self.surface.plain(&self.sphere, p, &around) + self.surface.hills_at(p, &around, BROAD)
    }

    fn uncut(&self, p: Dir, around: &[(CellId, f64); 3]) -> f64 {
        self.surface.plain(&self.sphere, p, around) + self.surface.hills_at(p, around, HALVINGS)
    }

    fn wet(&self, height: f64, around: &[(CellId, f64); 3]) -> Spot {
        let lakes = around.iter().filter_map(|a| self.lake[a.0.index()]);
        let level = lakes.map(|l| self.lakes[usize::from(l)].level);
        let level = level.fold(f64::MIN, f64::max);
        if height < 0.0 && around.iter().any(|a| self.sea[a.0.index()]) {
            return Spot {
                height,
                wet: Wet::Sea,
                surface: 0.0,
            };
        }
        if height < level {
            return Spot {
                height,
                wet: Wet::Lake,
                surface: level,
            };
        }
        let height = height.max(0.5);
        Spot {
            height,
            wet: Wet::Dry,
            surface: height,
        }
    }

    /// The river's way out of a cell. It leaves each cell in the direction in
    /// which it came, so that it bends and has no corners.
    pub fn reach(&self, from: CellId) -> Option<Reach> {
        let to = self.drain[from.index()]?;
        let meet = |c: CellId| self.surface.meet[c.index()];
        let (a, b) = (meet(from), meet(to));
        let before = self.surface.trunk[from.index()].map_or(a, meet);
        let after = self.drain[to.index()].map_or(b, meet);
        let (out, into) = (scale(sub(b, before), 0.5), scale(sub(after, a), 0.5));
        let aside = unit(cross(a, sub(b, a)));
        let m3_s = self.flow[from.index()];
        let fall = (self.height[from.index()] - self.height[to.index()].max(0.0)).max(0.0);
        // Slow rivers wander, fast ones run straight.
        let lazy = 1.0 - 0.6 * smooth(20.0, 400.0, fall);
        let wide = (width_m(m3_s) / 1_000.0).min(0.6);
        let (top, foot) = (self.level(from), self.height[to.index()]);
        let least = self.level(to);
        let piece = |k: usize| {
            let t = k as f64 / PIECES as f64;
            let (t2, t3) = (t * t, t * t * t);
            let p = add(
                add(
                    scale(a, 2.0 * t3 - 3.0 * t2 + 1.0),
                    scale(out, t3 - 2.0 * t2 + t),
                ),
                add(scale(b, 3.0 * t2 - 2.0 * t3), scale(into, t3 - t2)),
            );
            let p = unit(p);
            let free = 4.0 * t * (1.0 - t);
            let bend = 5.0 * self.surface.bends.rough(p, 95.0, 2)
                + (0.5 + 3.0 * wide) * self.surface.bends.rough(p, 420.0, 2);
            let p = unit(add(p, scale(aside, free * lazy * bend / RADIUS_KM)));
            (p, (top + (foot - top) * t).max(least))
        };
        let way: Vec<(Dir, f64)> = (0..=PIECES).map(piece).collect();
        let stray = |q: &(Dir, f64)| chord(q.0, way[PIECES / 2].0);
        let reach = way.iter().map(stray).fold(0.0, f64::max);
        Some(Reach {
            from,
            to,
            m3_s,
            way,
            reach,
        })
    }

    /// All rivers and brooks that run in a cell or its neighbours, or come to them.
    pub fn reaches_near(&self, c: CellId) -> Vec<Reach> {
        let runs = self.sources_near(c).into_iter();
        runs.filter_map(|m| self.reach(m)).collect()
    }

    /// The cells these come from, the lowest number first.
    pub(super) fn sources_near(&self, c: CellId) -> Vec<CellId> {
        let ring = self.sphere.neighbours(c);
        let mut near = vec![c];
        near.extend(ring);
        for m in ring {
            let outside = self.sphere.neighbours(*m).iter();
            near.extend(outside.filter(|x| self.drain[x.index()] == Some(*m)));
        }
        near.sort_unstable();
        near.dedup();
        near.retain(|m| self.has_water(*m));
        near
    }

    /// Whether a brook or river that never dries leaves this cell over land.
    pub(super) fn has_water(&self, c: CellId) -> bool {
        self.is_land(c) && self.flow_at(c) > Flow::Wash
    }

    /// The ground at a point.
    pub fn spot(&self, p: Dir) -> Spot {
        let near = self.reaches_near(self.sphere.cell_at(p));
        self.spot_among(p, &near.iter().collect::<Vec<_>>())
    }

    /// The same where the rivers near it are known already.
    pub(super) fn spot_among(&self, p: Dir, reaches: &[&Reach]) -> Spot {
        let around = self.sphere.around(p);
        let plain = self.surface.plain(&self.sphere, p, &around);
        let uncut = plain + self.surface.hills_at(p, &around, HALVINGS);
        let dry = self.wet(uncut, &around);
        let (mut weights, mut target, mut water, mut wide) = (0.0, 0.0, 0.0, 0.0);
        let mut nearest: Option<(f64, f64, f64)> = None;
        let known = VALLEY_MOST_M / RADIUS_KM / 1_000.0;
        for reach in reaches {
            if chord(p, reach.way[PIECES / 2].0) > reach.reach + known {
                continue;
            }
            let half = width_m(reach.m3_s) / 2.0;
            let Some((away, level)) = nearest_on(&reach.way, p, VALLEY_MOST_M + half) else {
                continue;
            };
            let bank = away - half;
            let fades = 1.0 - bank.max(0.0) / VALLEY_MOST_M;
            if fades <= 0.0 {
                continue;
            }
            let weight = (fades / (bank.max(0.0) + 30.0)).powi(3);
            weights += weight;
            water += weight * level;
            wide += weight * half.min(150.0);
            // The level ground beside a river rises gently away from it.
            target += weight * (level + 1.2 + 0.006 * bank.max(0.0));
            if nearest.is_none_or(|n| bank < n.0) {
                nearest = Some((bank, level, reach.m3_s));
            }
        }
        let Some((bank, level, m3_s)) = nearest else {
            return dry;
        };
        let half = width_m(m3_s) / 2.0;
        if bank < 0.0 && (dry.wet == Wet::Dry || level > dry.surface) {
            let across = 1.0 + bank / half;
            let deep = 0.35 * m3_s.powf(0.4) * (1.0 - across * across);
            return Spot {
                height: level - deep,
                wet: Wet::River,
                surface: level,
            };
        }
        let floor = 120.0 + 5.0 * wide / weights;
        let level = target / weights;
        // The higher the hills, the farther back they stand.
        let side = VALLEY_SIDE_M + 3.0 * (plain - level).abs().min(1_200.0);
        let hills = smooth(floor, floor + side, bank);
        // Where a river comes down to a lake or the sea its valley ends.
        let ends = match dry.wet {
            Wet::Dry => 1.0,
            _ => smooth(0.0, 3.0, water / weights - dry.surface),
        };
        let cut = (1.0 - hills) * ends;
        let height = level * cut + uncut * (1.0 - cut);
        self.wet(height, &around)
    }
}

/// Water of the largest river whose bank is so near to a point, cubic metres a
/// second; 0 without one.
pub(super) fn river_beside(p: Dir, reaches: &[&Reach], metres: f64) -> f64 {
    let near = reaches.iter().filter(|r| {
        let most = metres + width_m(r.m3_s) / 2.0;
        nearest_on(&r.way, p, most).is_some()
    });
    near.map(|r| r.m3_s).fold(0.0, f64::max)
}

/// `Planet::spot` for one who asks very often: every river's way and every
/// cell's neighbouring rivers are worked out once and kept.
pub struct Sampler {
    /// By the cell the river leaves.
    reaches: Vec<Option<Reach>>,
    /// The cells whose rivers come near each cell.
    near: Vec<Vec<CellId>>,
}

impl Sampler {
    pub fn new(planet: &Planet) -> Self {
        let cells = || planet.sphere.cells();
        Self {
            reaches: cells()
                .map(|c| planet.has_water(c).then(|| planet.reach(c)).flatten())
                .collect(),
            near: cells().map(|c| planet.sources_near(c)).collect(),
        }
    }

    /// The river's way out of a cell, where one runs that never dries.
    pub fn reach(&self, from: CellId) -> Option<&Reach> {
        self.reaches[from.index()].as_ref()
    }

    /// Exactly what `planet.spot(p)` says, of the planet this was made from.
    pub fn spot(&self, planet: &Planet, p: Dir) -> Spot {
        let near = &self.near[planet.sphere.cell_at(p).index()];
        let reaches: Vec<&Reach> = near.iter().filter_map(|c| self.reach(*c)).collect();
        planet.spot_among(p, &reaches)
    }
}

/// Straight distance on the unit sphere.
fn chord(a: Dir, b: Dir) -> f64 {
    let off = sub(a, b);
    dot(off, off).sqrt()
}

/// Metres from a point to a river, and the water's height there: the mean over
/// the whole way, where what is near counts by far the most. The nearest point
/// alone would fold the valley's side at every bend. Each straight piece is summed
/// exactly, with a weight of one over the fourth power of the distance.
/// `None` for a river farther away than `most`.
fn nearest_on(way: &[(Dir, f64)], p: Dir, most: f64) -> Option<(f64, f64)> {
    let metres = RADIUS_KM * 1_000.0;
    // Length of a piece, the point's foot along it, the squares of how far the
    // point is across from it and from its nearest part.
    let measure = |pair: &[(Dir, f64)]| {
        let (ab, ap) = (sub(pair[1].0, pair[0].0), sub(p, pair[0].0));
        let long = dot(ab, ab).sqrt().max(1e-12);
        let foot = dot(ap, ab) / long;
        let across = (dot(ap, ap) - foot * foot).max(0.0);
        let past = (-foot).max(foot - long).max(0.0);
        (
            long * metres,
            foot * metres,
            across * metres * metres,
            (across + past * past) * metres * metres,
        )
    };
    let best = way
        .windows(2)
        .map(|w| measure(w).3)
        .fold(f64::MAX, f64::min);
    if best >= most * most {
        return None;
    }
    let (mut sum, mut weights) = (0.0, 0.0);
    for pair in way.windows(2) {
        let (long, foot, across, far) = measure(pair);
        // What is ten times as far weighs nothing.
        if far > 100.0 * (best + 400.0) {
            continue;
        }
        let (from, to) = (-foot, long - foot);
        let near = across + 400.0;
        let root = near.sqrt();
        let whole = |s: f64| (s / (near + s * s) + (s / root).atan() / root) / (2.0 * near);
        let first = |s: f64| -0.5 / (near + s * s);
        let weight = whole(to) - whole(from);
        let (high, falls) = (pair[0].1, (pair[1].1 - pair[0].1) / long);
        weights += weight;
        sum += weight * (high + falls * foot) + (first(to) - first(from)) * falls;
    }
    Some((best.sqrt(), sum / weights))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bare_ground_is_wet_where_the_relief_is() {
        let planet = Planet::new(7);
        let mut wet = 0;
        for k in 0..20_000 {
            let z = 1.0 - (2.0 * f64::from(k) + 1.0) / 20_000.0;
            let turn = 2.399_963 * f64::from(k);
            let r = (1.0 - z * z).sqrt();
            let p = [r * turn.cos(), r * turn.sin(), z];
            let ((height, level), spot) = (planet.bare(p), planet.relief(p));
            let under = level.is_some_and(|l| height < l);
            assert_eq!(under, spot.wet != Wet::Dry, "at {p:?}");
            assert!(spot.wet == Wet::Dry || spot.height == height);
            wet += usize::from(under);
        }
        assert!((4_000..18_000).contains(&wet), "{wet}");
    }

    #[test]
    fn the_sampler_says_what_spot_says() {
        let planet = Planet::new(7);
        let sampler = Sampler::new(&planet);
        let (mut asked, mut rivers) = (0, 0);
        let mut ask = |p: Dir| {
            let (a, b) = (planet.spot(p), sampler.spot(&planet, p));
            assert_eq!(a.wet, b.wet, "at {p:?}");
            assert_eq!(a.height.to_bits(), b.height.to_bits(), "at {p:?}");
            assert_eq!(a.surface.to_bits(), b.surface.to_bits(), "at {p:?}");
            asked += 1;
            rivers += usize::from(a.wet == Wet::River);
        };
        // All over the sphere, and on and beside the rivers.
        for k in 0..3_000 {
            let z = 1.0 - (2.0 * f64::from(k) + 1.0) / 3_000.0;
            let turn = 2.399_963 * f64::from(k);
            let r = (1.0 - z * z).sqrt();
            ask([r * turn.cos(), r * turn.sin(), z]);
        }
        let runs = planet.sphere.cells().filter_map(|c| sampler.reach(c));
        for (k, reach) in runs.step_by(5).enumerate() {
            let p = reach.way[k % reach.way.len()].0;
            ask(p);
            ask(unit(add(p, [0.000_4, -0.000_3, 0.000_2])));
        }
        assert!(asked > 4_000 && rivers > 200, "{asked} {rivers}");
    }
}
