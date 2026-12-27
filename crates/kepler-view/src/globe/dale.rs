//! The ground round a site: near it the simulation's valley, farther off the planet,
//! and between them a ring in which the planet bends to the valley. Whoever draws the
//! ground there, the planet, a village's own scene or a town, asks [`Round`], so there
//! is one ground and no seam.
//!
//! The valley is the truth. Its hills and its river come from its homeland and its
//! number, not from the globe; the planet knows only that a river passes by. So in the
//! ring the river leaves the planet's course and comes to the valley's by a few bends,
//! and what the planet had there instead is gone.
//!
//! `approximate`: all of the ring. Each end of the valley's river takes the nearer end
//! of the planet's, so it may run the other way there. A river that only passes by keeps
//! its course and is given the valley's; lesser streams join what is nearest. Where the
//! planet has none, the valley's begins and ends as a brook.

use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_3, PI, TAU};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use bevy::math::{DVec2, DVec3};
use kepler_sim::planet::sphere::compass;
use kepler_sim::planet::{Flow, RADIUS_KM, Site, SiteId, Spot, Wet};
use kepler_sim::valley::{Cover, GRID, SIZE_M, Valley};

use super::cube::sim;
use super::data::{River, Terrain};
use super::noise::{rough, smooth};

/// How far from its square a village has its valley, kilometres: its fields and its
/// woodcutters lie within. A town asks for more.
pub const VILLAGE_KM: f64 = 2.8;
/// The width of the ring, and its least share of the valley's radius.
const RING_KM: f64 = 2.7;
const RING_SHARE: f64 = 0.5;
/// Between two sites the nearer one wins, over so many kilometres.
const SOFT_KM: f64 = 0.6;
/// Points of a river's way that is bent lie so close, kilometres.
const STEP_KM: f64 = 0.12;
/// The valley's river at a middling level, kilometres; see `terrain::river`.
const WIDTH_KM: f64 = 0.062;
/// The valley's floor stands at least this much above any water beside it, metres.
const DRY_M: f64 = 2.0;
/// Land beside water rises to this above it before it is bent, metres.
const SHORE_M: f64 = 1.0;
const CELL_KM: f64 = SIZE_M as f64 / 1_000.0 / (GRID - 1) as f64;

/// A river of the planet closer to the valley than this runs through it.
const THROUGH_KM: f64 = 0.3;
/// How far a bend in the ring strays, and how long it is, kilometres.
const STRAY_KM: f64 = 0.42;
const BEND_KM: f64 = 2.1;

/// From one angle to another the short way.
fn sweep(from: f64, to: f64) -> f64 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// Where the valley's river goes on beyond its radius.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Onward {
    /// Along the planet's river, up or down it.
    Up,
    Down,
    /// Into the sea or a lake, or to where the planet's river has its end.
    Mouth,
    /// Nowhere: a brook.
    Brook,
}

/// From the valley's rim outwards.
#[derive(Clone, Debug)]
struct Join {
    way: Vec<DVec2>,
    onward: Onward,
    /// How wide the water is that it comes to, kilometres; none if that is the sea.
    wide: Option<f64>,
}

/// The valley of one site, laid on the planet.
pub struct Dale {
    pub site: SiteId,
    /// Of the valley, and where the planet is only itself; kilometres.
    pub radius: f64,
    pub rim: f64,
    middle: DVec3,
    east: DVec3,
    north: DVec3,
    /// Metres above the sea of the village square.
    pub base: f64,
    /// The valley's own samples out to the rim, row by row from the south: metres above
    /// the square, and the share of forest. The first lies here from the square.
    heights: Vec<f32>,
    wood: Vec<f32>,
    side: usize,
    corner: DVec2,
    /// The sites next to this one, whose ring may begin before this one's ends.
    others: Vec<DVec3>,
    /// Which of the planet's rivers is the valley's, all of its pieces.
    main: Vec<u32>,
    /// The valley's river from where it comes in to where it goes out, kilometres.
    pub river: Vec<DVec2>,
    /// Beyond that: up and down.
    joins: [Join; 2],
    /// Whether the planet's river only passes and keeps its course.
    passes: bool,
    /// Streams of the planet led from the rim to the river, and its other pieces.
    lesser: Vec<(u32, Vec<DVec2>)>,
    flow: Flow,
}

/// Where a line first comes within `radius` and last leaves it, as shares of its
/// points. `None` for an end that lies within.
fn crossings(line: &[DVec2], radius: f64) -> Option<[Option<f64>; 2]> {
    let within = |p: &DVec2| p.length() < radius;
    let first = line.iter().position(within)?;
    let last = line.iter().rposition(within)?;
    let cross = |out: usize, inner: usize| {
        let (a, way) = (line[out], line[inner] - line[out]);
        // Where |a + way * share| is the radius, the first time.
        let (square, half) = (way.length_squared(), -a.dot(way));
        let root = half * half - square * (a.length_squared() - radius * radius);
        let share = (half - root.max(0.0).sqrt()) / square.max(1e-18);
        out as f64 + (inner as f64 - out as f64) * share.clamp(0.0, 1.0)
    };
    let into = first.checked_sub(1).map(|out| cross(out, first));
    let out = (last + 1 < line.len()).then(|| cross(last + 1, last));
    Some([into, out])
}

fn along(line: &[DVec2], at: f64) -> DVec2 {
    let k = (at as usize).min(line.len() - 2);
    line[k].lerp(line[k + 1], at - k as f64)
}

fn angle(p: DVec2) -> f64 {
    p.y.atan2(p.x)
}

/// Points put between, so that none is farther than `step` from the next.
fn close(line: &[DVec2], step: f64) -> Vec<DVec2> {
    let mut out = Vec::new();
    for pair in line.windows(2) {
        let parts = (pair[0].distance(pair[1]) / step).ceil().max(1.0);
        out.extend((0..parts as usize).map(|k| pair[0].lerp(pair[1], k as f64 / parts)));
    }
    out.extend(line.last());
    out
}

/// How far the ground falls away from the level of the middle, metres.
fn drop_m(p: DVec2) -> f64 {
    p.length_squared() / (2.0 * RADIUS_KM) * 1_000.0
}

impl Dale {
    pub fn new(terrain: &Terrain, site: &Site, valley: &Valley, radius: f64) -> Self {
        let middle = DVec3::from(site.place).normalize();
        let (east, north) = compass(sim(middle));
        let rim = radius + RING_KM.max(RING_SHARE * radius);
        let square = DVec2::new(valley.square[0].into(), valley.square[1].into()) / 1_000.0;
        // The samples that cover the disc, none beyond the map's edge.
        let low = ((square - rim) / CELL_KM).floor().max(DVec2::ZERO);
        let side = (2.0 * rim / CELL_KM).ceil() as usize + 2;
        let level = f64::from(valley.height_at(valley.square));
        let (mut heights, mut wood) = (Vec::new(), Vec::new());
        for row in 0..side {
            for column in 0..side {
                let x = (low.x as usize + column).min(GRID - 1);
                let y = (low.y as usize + row).min(GRID - 1);
                let i = y * GRID + x;
                heights.push(valley.heights[i] - level as f32);
                wood.push(f32::from(u8::from(valley.cover[i] == Cover::Forest)));
            }
        }
        let mut dale = Self {
            site: site.id,
            radius,
            rim,
            middle,
            east: DVec3::from(east),
            north: DVec3::from(north),
            base: 0.0,
            heights,
            wood,
            side,
            corner: low * CELL_KM - square,
            others: Vec::new(),
            main: Vec::new(),
            river: Vec::new(),
            joins: [(); 2].map(|()| Join {
                way: Vec::new(),
                onward: Onward::Brook,
                wide: None,
            }),
            passes: false,
            lesser: Vec::new(),
            flow: Flow::Stream,
        };
        dale.base = dale.level(terrain);
        dale.others = terrain.beside(site);

        let own: Vec<DVec2> = valley
            .river
            .iter()
            .map(|p| DVec2::new(p[0].into(), p[1].into()) / 1_000.0 - square)
            .collect();
        let Some(ends) = crossings(&own, radius) else {
            return dale;
        };
        let first = ends[0].unwrap_or(0.0);
        let last = ends[1].unwrap_or((own.len() - 1) as f64);
        dale.river.push(along(&own, first));
        let between = own.iter().enumerate();
        let between = between.filter(|(k, _)| *k as f64 > first && (*k as f64) < last);
        dale.river.extend(between.map(|(_, p)| *p));
        dale.river.push(along(&own, last));

        let (main, course) = dale.course(terrain, rim);
        dale.flow = main
            .iter()
            .map(|k| terrain.rivers[*k as usize].flow)
            .max()
            .unwrap_or(Flow::Stream);
        dale.main = main;
        // As the valley's own map has it, if nothing better is found.
        let before = own.iter().take(first.ceil() as usize).rev();
        let after = own.iter().skip(last.floor() as usize + 1);
        let within = |p: &&DVec2| p.length() < rim;
        dale.joins[0].way.push(dale.river[0]);
        dale.joins[0].way.extend(before.take_while(within));
        dale.joins[1].way.push(dale.river[dale.river.len() - 1]);
        dale.joins[1].way.extend(after.take_while(within));
        dale.join(&close(&course, STEP_KM));
        dale.end_in_water(terrain);
        dale.gather(terrain);
        dale.measure(terrain);
        dale
    }

    /// How wide the planet's rivers are where the valley's is joined to them.
    fn measure(&mut self, terrain: &Terrain) {
        let wide = [0, 1].map(|end: usize| {
            let join = &self.joins[end];
            let to = join.way[join.way.len() - 1];
            let far = |k: &u32| {
                let way = &terrain.rivers[*k as usize].way;
                let parts = way.windows(2).map(|w| {
                    let (a, b) = (self.local(w[0]), self.local(w[1]));
                    let t = (to - a).dot(b - a) / (b - a).length_squared().max(1e-18);
                    a.lerp(b, t.clamp(0.0, 1.0)).distance(to)
                });
                parts.fold(f64::MAX, f64::min)
            };
            let met = self.main.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
            matches!(join.onward, Onward::Up | Onward::Down)
                .then(|| met.map(|k| terrain.rivers[*k as usize].width_km()))
                .flatten()
        });
        for (join, wide) in self.joins.iter_mut().zip(wide) {
            join.wide = wide;
        }
    }

    /// Whether a point is this valley's to bend.
    fn has(&self, p: DVec2) -> bool {
        // Measured as `Round::lie` does it, so that both draw one border.
        let d = self.place(p);
        let far = d.distance(self.middle);
        far * RADIUS_KM < self.rim && self.others.iter().all(|o| d.distance(*o) > far)
    }

    /// Between a point that is not this valley's and one that is: where that changes.
    fn border(&self, mut out: DVec2, mut inner: DVec2) -> DVec2 {
        for _ in 0..40 {
            let between = out.midpoint(inner);
            if self.has(between) {
                inner = between;
            } else {
                out = between;
            }
        }
        out
    }

    /// Lead both ends of the valley's river to the planet's course.
    fn join(&mut self, course: &[DVec2]) {
        let inside = |p: &DVec2| self.has(*p);
        let (Some(first), Some(last)) = (
            course.iter().position(inside),
            course.iter().rposition(inside),
        ) else {
            return;
        };
        let own = [0, 1].map(|end| {
            let line = &self.river;
            let (at, before) = [(0, 1), (line.len() - 1, line.len() - 2)][end];
            (line[at], line[at] - line[before])
        });
        let nearest = course[first..=last].iter().map(|p| p.length());
        if nearest.fold(f64::MAX, f64::min) > self.radius + THROUGH_KM {
            self.passes = true;
            // To where it is nearest; rather as a stream that runs into it.
            let mut best = (f64::MAX, 0, first);
            for (end, (from, _)) in own.iter().enumerate() {
                for (k, p) in course.iter().enumerate().take(last).skip(first.max(1)) {
                    let round = sweep(angle(*from), angle(*p)) * p.length();
                    let far = round.hypot(p.length() - from.length());
                    let far = far + if end == 0 { RING_KM } else { 0.0 };
                    if far < best.0 && self.has(*p) {
                        best = (far, end, k);
                    }
                }
            }
            let (far, end, k) = best;
            if far < f64::MAX {
                let down = (course[(k + 1).min(course.len() - 1)] - course[k - 1]).normalize();
                let along = if end == 0 { -down } else { down };
                let to = course[k];
                let (from, way) = own[end];
                self.joins[end] = Join {
                    way: self.bend(from, way, to, to.normalize() + 0.7 * along),
                    onward: [Onward::Up, Onward::Down][end],
                    wide: None,
                };
            }
            return;
        }
        // Where it comes in and goes out, each with its way outwards.
        let far = |p: DVec2| p.length() > self.radius + THROUGH_KM;
        let into = match first.checked_sub(1) {
            Some(out) => {
                let to = self.border(course[out], course[first]);
                Some((to, course[out] - course[first], Onward::Up))
            }
            None => far(course[0]).then(|| (course[0], course[0], Onward::Mouth)),
        };
        let out = match course.get(last + 1) {
            Some(next) => {
                let to = self.border(*next, course[last]);
                Some((to, *next - course[last], Onward::Down))
            }
            None => far(course[last]).then(|| (course[last], course[last], Onward::Mouth)),
        };
        let turn = |end: usize, to: &Option<(DVec2, DVec2, Onward)>| {
            to.map_or(0.0, |to| sweep(angle(own[end].0), angle(to.0)).powi(2))
        };
        let straight = turn(0, &into) + turn(1, &out);
        let crossed = turn(1, &into) + turn(0, &out);
        let ends = if crossed < straight {
            [out, into]
        } else {
            [into, out]
        };
        for (end, to) in ends.into_iter().enumerate() {
            let Some((to, way_there, onward)) = to else {
                continue;
            };
            let way = self.bend(own[end].0, own[end].1, to, way_there);
            self.joins[end] = Join {
                way,
                onward,
                wide: None,
            };
        }
    }

    /// A river's way about the valley, from one point and direction to another, both
    /// outwards.
    fn bend(&self, from: DVec2, way: DVec2, to: DVec2, way_there: DVec2) -> Vec<DVec2> {
        let (near, far, turn) = (from.length(), to.length(), sweep(angle(from), angle(to)));
        let long = from.distance(to).max(0.5 * (near + far) * turn.abs());
        let slopes = [(from, way), (to, way_there)].map(|(at, way)| {
            let way = way.normalize_or(at.normalize()) * 0.9 * long;
            let out = at.normalize();
            DVec2::new(way.dot(out), way.dot(out.perp()) / at.length())
        });
        let steps = (1.4 * long / STEP_KM).ceil().max(2.0) as usize;
        let mut line: Vec<DVec2> = (0..=steps)
            .map(|k| {
                let t = k as f64 / steps as f64;
                let (t2, t3) = (t * t, t * t * t);
                let at = DVec2::new(far - near, turn) * (3.0 * t2 - 2.0 * t3)
                    + slopes[0] * (t3 - 2.0 * t2 + t)
                    + slopes[1] * (t3 - t2);
                let least = smooth(0.0, 0.2, t) * smooth(0.0, 0.2, 1.0 - t);
                let out = |r: f64| r.max(self.radius + 0.25 * least).min(self.rim.max(far));
                let p = DVec2::from_angle(angle(from) + at.y) * out(near + at.x);
                // It winds as rivers do, the less the shorter its way.
                let wind =
                    [61, 67].map(|salt| rough(self.place(p) * (RADIUS_KM / BEND_KM), 2, salt));
                let stray = STRAY_KM.min(0.12 * long) * (PI * t).sin().powi(2);
                let p = p + DVec2::from(wind) * 2.0 * stray;
                p.normalize() * out(p.length())
            })
            .collect();
        line[0] = from;
        line[steps] = to;
        line
    }

    /// A river that comes to the sea has got there.
    fn end_in_water(&mut self, terrain: &Terrain) {
        let wet = |p: &DVec2| {
            let (height, level) = terrain.bare(self.place(*p));
            level.is_some_and(|l| height < l)
        };
        let rest = [0, 1].map(|end| {
            let join = &self.joins[end];
            let first = join.way.iter().position(wet)?;
            let last = join.way.iter().rposition(wet)?;
            Some((first, join.way[last..].to_vec()))
        });
        for (end, rest) in rest.into_iter().enumerate() {
            let Some((first, rest)) = rest else { continue };
            let join = &mut self.joins[end];
            join.way.truncate(first + 1);
            // The planet's own goes on beyond the water.
            if matches!(join.onward, Onward::Up | Onward::Down) && rest.len() > 1 {
                self.lesser.push((self.main[0], rest));
            }
            join.onward = Onward::Mouth;
        }
    }

    /// Lead the lesser streams that come into the ring to the river.
    fn gather(&mut self, terrain: &Terrain) {
        if self.passes {
            return;
        }
        let river: Vec<DVec2> = self.joins.iter().flat_map(|j| j.way.clone()).collect();
        let mut near: Vec<u32> = Vec::new();
        for k in 0..12 {
            let turn = DVec2::from_angle(f64::from(k) * TAU / 12.0);
            near.extend(terrain.rivers_at(self.place(turn * self.rim)));
        }
        near.sort_unstable();
        near.dedup();
        for k in near.into_iter().filter(|k| !self.main.contains(k)) {
            let way = close(&self.way(&terrain.rivers[k as usize]), STEP_KM);
            if !self.has(way[way.len() - 1]) {
                continue;
            }
            let Some(out) = way.iter().rposition(|p| !self.has(*p)) else {
                continue;
            };
            let from = self.border(way[out], way[out + 1]);
            let far = |p: &DVec2| {
                let round = sweep(angle(*p), angle(from));
                let far = (round * from.length()).hypot(p.length() - from.length());
                (round.abs() < FRAC_PI_3).then_some((far, *p))
            };
            let to = river.iter().filter_map(far);
            if let Some((_, to)) = to.min_by(|a, b| a.0.total_cmp(&b.0)) {
                let led = self.bend(to, to, from, way[out] - way[out + 1]);
                self.lesser.push((k, led));
            }
        }
    }

    /// Where the planet has the site, but the valley's floor above any water there.
    fn level(&self, terrain: &Terrain) -> f64 {
        let (height, water) = terrain.planet.bare(sim(self.middle));
        let own = height.max(water.unwrap_or(f64::MIN));
        let mut highest = water;
        for k in 0..16 {
            let turn = DVec2::from_angle(f64::from(k) * TAU / 16.0);
            for share in [0.4, 0.8, 1.0] {
                let there = terrain
                    .planet
                    .bare(sim(self.place(turn * self.radius * share)));
                highest = [highest, there.1].into_iter().flatten().reduce(f64::max);
            }
        }
        let lowest = |far: f64| {
            let within = (0..self.heights.len()).filter(|i| {
                let at = DVec2::new((i % self.side) as f64, (i / self.side) as f64);
                (self.corner + at * CELL_KM).length() < far
            });
            within
                .map(|i| f64::from(self.heights[i]))
                .fold(0.0, f64::min)
        };
        let own = highest.map_or(own, |water| own.max(water - lowest(self.radius) + DRY_M));
        // The sea may come closer still.
        let by_the_sea = (0..32).any(|k| {
            let turn = DVec2::from_angle(f64::from(k) * TAU / 32.0);
            let far = mix(self.radius, self.rim, f64::from(k % 4) / 3.0);
            let there = terrain.planet.bare(sim(self.place(turn * far)));
            there.1.is_some_and(|l| l < 0.5)
        });
        if by_the_sea {
            own.max(DRY_M - lowest(self.rim))
        } else {
            own
        }
    }

    pub fn middle(&self) -> DVec3 {
        self.middle
    }

    /// East and north at the square.
    pub fn compass(&self) -> (DVec3, DVec3) {
        (self.east, self.north)
    }

    /// Kilometres east and north of the square.
    pub fn local(&self, d: DVec3) -> DVec2 {
        let up = d.dot(self.middle);
        let flat = d - self.middle * up;
        let length = flat.length();
        if length < 1e-12 {
            return DVec2::ZERO;
        }
        let far = length.atan2(up) * RADIUS_KM / length;
        DVec2::new(flat.dot(self.east), flat.dot(self.north)) * far
    }

    pub fn place(&self, p: DVec2) -> DVec3 {
        let far = p.length();
        if far < 1e-9 {
            return self.middle;
        }
        let way = (self.east * p.x + self.north * p.y) / far;
        let (sin, cos) = (far / RADIUS_KM).sin_cos();
        self.middle * cos + way * sin
    }

    /// 1 in the valley, 0 beyond the rim.
    fn hold(&self, far: f64) -> f64 {
        1.0 - smooth(self.radius, self.rim, far)
    }

    fn read(&self, of: &[f32], p: DVec2) -> f64 {
        let at = (p - self.corner) / CELL_KM;
        let cell = |v: f64| {
            let v = v.clamp(0.0, (self.side - 1) as f64);
            let k = (v as usize).min(self.side - 2);
            (k, v - k as f64)
        };
        let ((x, s), (y, t)) = (cell(at.x), cell(at.y));
        let row = |y: usize| {
            let (a, b) = (of[y * self.side + x], of[y * self.side + x + 1]);
            f64::from(a) + f64::from(b - a) * s
        };
        row(y) + (row(y + 1) - row(y)) * t
    }

    /// Of the valley: metres above the sea.
    pub fn height(&self, p: DVec2) -> f64 {
        self.base + self.read(&self.heights, p) + drop_m(p)
    }

    /// The planet's river that is the valley's: its pieces, and its way in kilometres
    /// from the square, as far as `reach` or as it goes.
    fn course(&self, terrain: &Terrain, reach: f64) -> (Vec<u32>, Vec<DVec2>) {
        let near = terrain.rivers_at(self.middle);
        let nearest = |k: &u32| {
            let way: Vec<DVec2> = self.way(&terrain.rivers[*k as usize]);
            let pieces = way.windows(2);
            let far = pieces.map(|w| {
                let (a, ab) = (w[0], w[1] - w[0]);
                let t = (-a.dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                (a + ab * t).length()
            });
            far.fold(f64::MAX, f64::min)
        };
        let size = |k: u32| terrain.rivers[k as usize].m3_s;
        // One that comes through is the valley's before one that only passes.
        let through = near.iter().any(|k| nearest(k) < 0.9 * self.radius);
        let most = if through { 0.9 * self.radius } else { self.rim };
        let passing = near.iter().filter(|k| nearest(k) < most);
        let Some(first) = passing
            .copied()
            .max_by(|a, b| size(*a).total_cmp(&size(*b)))
        else {
            return (Vec::new(), Vec::new());
        };
        let mut chain = vec![first];
        let mut line = self.way(&terrain.rivers[first as usize]);
        // Up along the greatest, down along the only one.
        while line[0].length() < reach && chain.len() < 64 {
            let from = terrain.rivers[chain[0] as usize].way[0];
            let comes = terrain.rivers_at(from).iter().copied().filter(|k| {
                let way = &terrain.rivers[*k as usize].way;
                way[way.len() - 1].distance(from) < 1e-9 && !chain.contains(k)
            });
            let Some(next) = comes.max_by(|a, b| size(*a).total_cmp(&size(*b))) else {
                break;
            };
            let mut before = self.way(&terrain.rivers[next as usize]);
            before.pop();
            before.append(&mut line);
            line = before;
            chain.insert(0, next);
        }
        while line[line.len() - 1].length() < reach && chain.len() < 64 {
            let way = &terrain.rivers[chain[chain.len() - 1] as usize].way;
            let to = way[way.len() - 1];
            let next = terrain.rivers_at(to).iter().copied().find(|k| {
                terrain.rivers[*k as usize].way[0].distance(to) < 1e-9 && !chain.contains(k)
            });
            let Some(next) = next else { break };
            line.extend(self.way(&terrain.rivers[next as usize]).into_iter().skip(1));
            chain.push(next);
        }
        (chain, line)
    }

    fn way(&self, river: &River) -> Vec<DVec2> {
        river.way.iter().map(|p| self.local(*p)).collect()
    }

    /// The valley as its own scene draws it: the simulation's within the radius, and
    /// beyond it the planet to the edge of the map, falling away as the planet does.
    ///
    /// With it come the samples that lie under the sea or a lake.
    pub fn scene(&self, terrain: &Terrain, mut valley: Valley) -> (Valley, Vec<usize>) {
        let mut waters = Vec::new();
        let round = terrain.round(self.middle, f64::from(SIZE_M) / 1_000.0);
        let square = DVec2::new(valley.square[0].into(), valley.square[1].into()) / 1_000.0;
        let level = f64::from(valley.height_at(valley.square));
        for i in 0..GRID * GRID {
            let p = DVec2::new((i % GRID) as f64, (i / GRID) as f64) * CELL_KM - square;
            // What is read between two samples must be the valley's as well.
            if p.length() <= self.radius + 1.5 * CELL_KM && round.alone(self, p) {
                continue;
            }
            let here = round.at(self.place(p));
            valley.heights[i] = (level + here.surface - self.base - drop_m(p)) as f32;
            let ragged = rough(self.place(p) * (RADIUS_KM / 0.6), 2, 47);
            valley.cover[i] = match here.wet {
                Wet::Dry if here.wood > 0.5 + 0.35 * ragged => Cover::Forest,
                // A river has its own line.
                Wet::Dry | Wet::River => Cover::Meadow,
                Wet::Sea | Wet::Lake => Cover::Water,
            };
            if valley.cover[i] == Cover::Water {
                waters.push(i);
            }
        }
        let (_, course) = self.course(terrain, 1.5 * f64::from(SIZE_M) / 1_000.0);
        // From the rim along the planet's.
        let onward = |join: &Join| -> Vec<DVec2> {
            let Some(from) = join.way.last() else {
                return Vec::new();
            };
            let off = |k: &usize| {
                let (a, ab) = (course[*k], course[*k + 1] - course[*k]);
                let t = (*from - a).dot(ab) / ab.length_squared().max(1e-18);
                (a + ab * t.clamp(0.0, 1.0)).distance(*from)
            };
            let pieces = 0..course.len().saturating_sub(1);
            let Some(k) = pieces.min_by(|a, b| off(a).total_cmp(&off(b))) else {
                return Vec::new();
            };
            match join.onward {
                Onward::Up => course[..=k].iter().rev().copied().collect(),
                Onward::Down => course[k + 1..].to_vec(),
                Onward::Mouth | Onward::Brook => Vec::new(),
            }
        };
        let [mut line, down] = [0, 1].map(|end| {
            let mut line = self.joins[end].way[1..].to_vec();
            let mut more: Vec<DVec2> = line.last().copied().into_iter().collect();
            more.extend(onward(&self.joins[end]));
            line.extend(close(&more, STEP_KM).into_iter().skip(1));
            line
        });
        line.reverse();
        line.extend(&self.river);
        line.extend(down);
        let edge = f64::from(SIZE_M) / 1_000.0;
        let on_map = |p: &DVec2| p.min_element() >= 0.0 && p.max_element() <= edge;
        // From the village both ways to where it leaves the map.
        let line: Vec<DVec2> = line.into_iter().map(|p| p + square).collect();
        let home = (0..line.len())
            .min_by(|a, b| {
                line[*a]
                    .distance(square)
                    .total_cmp(&line[*b].distance(square))
            })
            .unwrap_or(0);
        let up = line[..home].iter().rev().take_while(|p| on_map(p)).count();
        let down = line[home..].iter().take_while(|p| on_map(p)).count();
        valley.river = line[home - up..home + down]
            .iter()
            .map(|p| [(p.x * 1_000.0) as f32, (p.y * 1_000.0) as f32])
            .collect();
        (valley, waters)
    }
}

/// What is at one point of the ground.
#[derive(Clone, Copy, Debug)]
pub struct Here {
    /// Metres above the sea: of the ground, and of what is seen from above.
    pub height: f64,
    pub surface: f64,
    pub wet: Wet,
    /// How wooded and how good the soil is, 0 to 1.
    pub wood: f64,
    pub soil: f64,
    /// How much of all this is a valley's and not the planet's.
    pub valley: f64,
}

/// The ground of a stretch of the planet, with the valleys that lie in it.
pub struct Round<'a> {
    pub terrain: &'a Terrain,
    dales: Vec<Arc<Dale>>,
}

/// Of one point: which valley has it, and how much of it.
struct Lie<'a> {
    dale: &'a Dale,
    p: DVec2,
    hold: f64,
    d: DVec3,
}

impl<'a> Round<'a> {
    pub fn new(terrain: &'a Terrain, dales: Vec<Arc<Dale>>) -> Self {
        Self { terrain, dales }
    }

    /// Whether no valley reaches here.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.dales.is_empty()
    }

    /// The nearest valley that reaches here, and how far the next one leaves it alone.
    fn lie(&self, d: DVec3) -> Option<Lie<'_>> {
        let (mut best, mut next): (Option<(&Dale, f64)>, f64) = (None, f64::MAX);
        for dale in &self.dales {
            let far = d.distance(dale.middle) * RADIUS_KM - dale.radius;
            match best {
                Some((_, least)) if far >= least => next = next.min(far),
                _ => {
                    next = best.map_or(next, |b| b.1);
                    best = Some((dale, far));
                }
            }
        }
        let (dale, far) = best?;
        if far >= dale.rim - dale.radius {
            return None;
        }
        let p = dale.local(d);
        let clear = smooth(0.0, SOFT_KM, next - far);
        Some(Lie {
            dale,
            p,
            hold: dale.hold(p.length()) * clear,
            d,
        })
    }

    fn clearance(&self, of: &Dale, p: DVec2) -> f64 {
        let d = of.place(p);
        let others = self.dales.iter().filter(|o| o.site != of.site);
        let far = others.map(|o| d.distance(o.middle) * RADIUS_KM - o.radius);
        let next = far.fold(f64::MAX, f64::min);
        smooth(0.0, SOFT_KM, next - (p.length() - of.radius))
    }

    /// Whether nobody but this valley has a say here.
    fn alone(&self, of: &Dale, p: DVec2) -> bool {
        self.clearance(of, p) >= 1.0
    }

    /// The ground before any water is put on it, and the level of the water that
    /// reaches this far, metres; see `Planet::bare`.
    pub fn bare(&self, d: DVec3) -> (f64, Option<f64>) {
        let Some(lie) = self.lie(d) else {
            return self.terrain.bare(d);
        };
        if lie.hold >= 1.0 {
            return (lie.dale.height(lie.p), None);
        }
        self.laid(&lie)
    }

    /// What is dry on the planet stays dry where a valley bends it down: the planet
    /// knows its waters by the cell, and a flood would end at a cell's edge.
    fn laid(&self, lie: &Lie) -> (f64, Option<f64>) {
        let (height, level) = self.terrain.bare(lie.d);
        let own = mix(height, lie.dale.height(lie.p), lie.hold);
        let least = level.filter(|l| height >= *l);
        let least = least.map_or(f64::MIN, |l| l + (height - l).min(SHORE_M));
        (own.max(least), level)
    }

    /// How the land lies at large, metres.
    pub fn broad(&self, d: DVec3) -> f64 {
        match self.lie(d) {
            None => self.terrain.broad(d),
            Some(lie) if lie.hold >= 1.0 => lie.dale.height(lie.p),
            Some(lie) => {
                let planet = self.terrain.broad(lie.d);
                mix(planet, lie.dale.height(lie.p), lie.hold)
            }
        }
    }

    pub fn by_a_river(&self, d: DVec3) -> bool {
        match self.lie(d) {
            None => self.terrain.by_a_river(d),
            Some(lie) => lie.hold < 1.0 && self.terrain.by_a_river(lie.d),
        }
    }

    pub fn spot(&self, d: DVec3, valleys: bool) -> Spot {
        let Some(lie) = self.lie(d) else {
            return self.terrain.spot(d, valleys);
        };
        let dry = |height: f64| Spot {
            height,
            wet: Wet::Dry,
            surface: height,
        };
        let own = lie.dale.height(lie.p);
        if lie.hold >= 1.0 {
            return dry(own);
        }
        let (height, level) = self.laid(&lie);
        let there = self.terrain.spot(lie.d, valleys);
        match level {
            // A bank at a river's mouth is dry though it lies under the sea's level.
            Some(level) if height < level && matches!(there.wet, Wet::Sea | Wet::Lake) => Spot {
                height,
                wet: there.wet,
                surface: level,
            },
            _ => {
                // The bed of a river that is cut, else the ground.
                let dug = match there.wet {
                    Wet::Sea | Wet::Lake => there.height,
                    Wet::Dry | Wet::River => there.surface,
                };
                // The valley of a river that has left it is filled up.
                let left = if lie.dale.passes {
                    0.0
                } else {
                    smooth(0.0, 0.35, lie.hold)
                };
                let ground = mix(mix(dug, height, left), own, lie.hold);
                let bed = there.wet == Wet::River;
                dry(level.map_or(ground, |l| if bed { ground } else { ground.max(l) }))
            }
        }
    }

    /// Everything at one point.
    pub fn at(&self, d: DVec3) -> Here {
        let spot = self.spot(d, true);
        let around = self.terrain.planet.sphere.around(sim(d));
        let of = |of: fn(&super::data::Growth) -> f64| -> f64 {
            let cells = around.iter();
            cells
                .map(|(c, s)| of(&self.terrain.growth[c.index()]) * s)
                .sum()
        };
        Here {
            height: spot.height,
            surface: spot.surface,
            wet: spot.wet,
            wood: self.wood(d, of(|g| g.wood)),
            soil: of(|g| g.soil),
            valley: self.lie(d).map_or(0.0, |lie| lie.hold),
        }
    }

    /// How wooded it is where the planet alone would be so much.
    pub fn wood(&self, d: DVec3, planet: f64) -> f64 {
        self.lie(d).map_or(planet, |lie| {
            mix(planet, lie.dale.read(&lie.dale.wood, lie.p), lie.hold)
        })
    }

    /// The planet's rivers about here as they run past the valleys, and the valleys'
    /// own.
    pub fn rivers(&self, middle: DVec3, reach: f64) -> Vec<River> {
        let mut out = Vec::new();
        let near =
            |r: &River, more: f64| r.middle.distance(middle) <= reach + r.reach + more / RADIUS_KM;
        for (k, river) in self.terrain.rivers.iter().enumerate() {
            if !near(river, 1.5 + river.width_km()) {
                continue;
            }
            let touches = |dale: &&Arc<Dale>| {
                river.middle.distance(dale.middle) * RADIUS_KM < river.reach * RADIUS_KM + dale.rim
            };
            if self.dales.iter().any(|dale| touches(&dale)) {
                self.led(k as u32, river, &mut out);
            } else {
                out.push(river.clone());
            }
        }
        for dale in &self.dales {
            let place = |line: &[DVec2]| line.iter().map(|p| dale.place(*p)).collect();
            let (narrow, m3_s) = dale.breadth(self.terrain);
            let own = River::new(dale.flow, m3_s, place(&dale.river), narrow);
            out.push(own);
            for join in &dale.joins {
                let brook = join.onward == Onward::Brook;
                // As wide at its end as the river it comes to.
                let outer = join.wide.map_or(1.0, |wide| wide * narrow / WIDTH_KM);
                for (k, part) in thinned(&join.way).enumerate() {
                    let hold = dale.hold(part[part.len() / 2].length());
                    // Along the way, as a neighbour's ground may end it within the ring.
                    let gone = (k * PART + part.len() / 2) as f64 / join.way.len() as f64;
                    let thin = if brook {
                        narrow * hold
                    } else {
                        mix(narrow, outer, smooth(0.0, 0.8, gone))
                    };
                    out.push(River::new(dale.flow, m3_s, place(part), thin));
                }
            }
            for (k, way) in &dale.lesser {
                let of = &self.terrain.rivers[*k as usize];
                out.push(River::new(of.flow, of.m3_s, place(way), 1.0));
            }
        }
        out.retain(|r| r.way.len() > 1 && near(r, 1.5 + r.width_km()));
        out
    }

    /// One of the planet's rivers, as far as the valleys leave it its course.
    fn led(&self, k: u32, river: &River, out: &mut Vec<River>) {
        let mut way: Vec<DVec3> = Vec::new();
        let mut last = 1.0;
        let mut put = |way: &mut Vec<DVec3>, thin: f64| {
            if way.len() > 1 {
                let whole = std::mem::take(way);
                way.extend(whole.last());
                out.push(River::new(river.flow, river.m3_s, whole, thin));
            }
        };
        let mut before: Option<(DVec3, Option<&Dale>)> = None;
        for d in close_by(&river.way) {
            let lie = self.lie(d);
            let leads = lie
                .as_ref()
                .map(|lie| lie.dale)
                .filter(|dale| dale.leads(k));
            // It goes to the very border, where a valley takes it over or gives it back.
            if let Some((other, led)) = before
                && led.map(|dale| dale.site) != leads.map(|dale| dale.site)
            {
                let border = |dale: &Dale, out: DVec3, inner: DVec3| {
                    dale.place(dale.border(dale.local(out), dale.local(inner)))
                };
                way.extend(led.map(|dale| border(dale, d, other)));
                if let Some(dale) = leads {
                    way.push(border(dale, other, d));
                    put(&mut way, last);
                    way.clear();
                }
            }
            before = Some((d, leads));
            if leads.is_some() {
                continue;
            }
            // One that is not the valley's ends before it.
            let thin = match &lie {
                Some(lie) if !lie.dale.main.contains(&k) => 1.0 - lie.hold,
                _ => 1.0,
            };
            if lie.is_some_and(|lie| lie.p.length() < lie.dale.radius) {
                put(&mut way, last);
                way.clear();
                continue;
            }
            way.push(d);
            if (thin - last).abs() > 0.08 {
                put(&mut way, thin);
                last = thin;
            }
        }
        put(&mut way, last);
    }
}

/// Steps of a line that have one width.
const PART: usize = 4;

/// A line in short parts that meet, each of which has one width.
fn thinned(line: &[DVec2]) -> impl Iterator<Item = &[DVec2]> {
    (0..line.len().saturating_sub(1))
        .step_by(PART)
        .map(|k| &line[k..(k + PART + 1).min(line.len())])
}

/// The points of a river's way and some between them.
fn close_by(way: &[DVec3]) -> Vec<DVec3> {
    let mut out: Vec<DVec3> = Vec::new();
    for pair in way.windows(2) {
        let parts = (pair[0].distance(pair[1]) * RADIUS_KM / STEP_KM)
            .ceil()
            .max(1.0);
        let between = (0..parts as usize).map(|k| pair[0].lerp(pair[1], k as f64 / parts));
        out.extend(between.map(DVec3::normalize));
    }
    out.extend(way.last());
    out
}

impl Dale {
    /// Whether this valley has another way for that river of the planet.
    fn leads(&self, k: u32) -> bool {
        !self.passes && (self.main.contains(&k) || self.lesser.iter().any(|l| l.0 == k))
    }

    /// By how much the planet's river is narrowed to be the valley's, and its water.
    fn breadth(&self, terrain: &Terrain) -> (f64, f64) {
        let sizes = self.main.iter().map(|k| terrain.rivers[*k as usize].m3_s);
        let m3_s = sizes.fold(0.0, f64::max).max(1.0);
        let whole = kepler_sim::planet::water::width_m(m3_s) / 1_000.0;
        (WIDTH_KM / whole.max(1e-6), m3_s)
    }
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The valleys made so far, each once and by whoever asks first.
#[derive(Default)]
pub struct Dales(Mutex<BTreeMap<SiteId, Arc<OnceLock<Arc<Dale>>>>>);

impl Dales {
    fn slot(&self, site: SiteId) -> Arc<OnceLock<Arc<Dale>>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.entry(site).or_default().clone()
    }

    pub fn of(&self, terrain: &Terrain, site: &Site) -> Arc<Dale> {
        let make = || {
            let valley = Valley::generate_in(site.homeland, terrain.seed_of(site.id));
            Arc::new(Dale::new(terrain, site, &valley, VILLAGE_KM))
        };
        self.slot(site.id).get_or_init(make).clone()
    }

    /// Those of these sites that are made already: nobody waits for it.
    pub fn made(&self, sites: impl Iterator<Item = SiteId>) -> Vec<Arc<Dale>> {
        let Ok(all) = self.0.try_lock() else {
            return Vec::new();
        };
        sites.filter_map(|s| all.get(&s)?.get().cloned()).collect()
    }
}

#[cfg(test)]
mod tests;
