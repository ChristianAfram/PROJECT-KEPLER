//! The ground round a site: near it the simulation's valley, farther off the planet,
//! and between them a ring in which the planet bends to the valley. Whoever draws the
//! ground there, the planet, a village's own scene or a town, asks [`Round`], so there
//! is one ground and no seam.
//!
//! The valley is the truth. Its hills and its river come from its homeland and its
//! number, not from the globe; the planet knows only that a river passes by. So the
//! ring turns about the site until the planet's river comes in and goes out where the
//! valley's does, and everything else in it turns along.
//!
//! `approximate`: all of the ring. Lesser streams end in it, and where no river of the
//! planet passes the site, the valley's rises and ends there. About 7 of 100 sites.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};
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
const WIDTH_KM: f64 = 0.05;
/// The valley's floor stands at least this much above any water beside it, metres.
const DRY_M: f64 = 2.0;
/// Land beside water rises to this above it before it is bent, metres.
const SHORE_M: f64 = 1.0;
const CELL_KM: f64 = SIZE_M as f64 / 1_000.0 / (GRID - 1) as f64;

/// How the ring turns, by angles counter-clockwise from east: where the planet's river
/// crosses the valley's rim, and by how much it is turned there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Twist {
    None,
    One(f64),
    Two([(f64, f64); 2]),
}

fn turns(a: f64) -> f64 {
    a.rem_euclid(TAU)
}

impl Twist {
    /// `of` the planet's river `to` the valley's: where they come in and go out.
    fn new(of: [Option<f64>; 2], to: [Option<f64>; 2]) -> Self {
        let near = |a: f64| turns(a + PI) - PI;
        let pairs = [0, 1].map(|k| of[k].zip(to[k]));
        match pairs {
            [Some((a, x)), Some((b, y))] => {
                let first = near(x - a);
                let second = first + turns(y - x) - turns(b - a);
                // Both may go once round the other way, if that is less in all.
                let least = [0.0, TAU, -TAU].into_iter().min_by(|p, q| {
                    let most = |t: f64| (first + t).abs().max((second + t).abs());
                    most(*p).total_cmp(&most(*q))
                });
                let more = least.unwrap_or(0.0);
                Self::Two([(a, first + more), (b, second + more)])
            }
            [Some((a, x)), None] | [None, Some((a, x))] => Self::One(near(x - a)),
            [None, None] => Self::None,
        }
    }

    /// Where the planet's angle comes to lie, with so much of the turn made; or back.
    fn turn(self, angle: f64, share: f64, back: bool) -> f64 {
        match self {
            Self::None => angle,
            Self::One(by) if back => angle - share * by,
            Self::One(by) => angle + share * by,
            Self::Two([(a, by_a), (b, by_b)]) => {
                let (mut from, mut to) = ([a, b], [a + share * by_a, b + share * by_b]);
                let mut arc = turns(b - a);
                let mut other = arc + share * (by_b - by_a);
                if back {
                    std::mem::swap(&mut from, &mut to);
                    std::mem::swap(&mut arc, &mut other);
                }
                let along = turns(angle - from[0]);
                if along <= arc {
                    to[0] + along * other / arc
                } else {
                    to[0] + other + (along - arc) * (TAU - other) / (TAU - arc)
                }
            }
        }
    }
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
    twist: Twist,
    /// Which of the planet's rivers is the valley's, all of its pieces.
    main: Vec<u32>,
    /// The valley's river from where it comes in to where it goes out, kilometres.
    pub river: Vec<DVec2>,
    /// Beyond that, where the planet has none that goes on: up and down.
    stubs: [Vec<DVec2>; 2],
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
            twist: Twist::None,
            main: Vec::new(),
            river: Vec::new(),
            stubs: [Vec::new(), Vec::new()],
            flow: Flow::Stream,
        };
        dale.base = dale.level(terrain);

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
        let theirs = crossings(&course, radius).unwrap_or([None; 2]);
        dale.flow = main
            .iter()
            .map(|k| terrain.rivers[*k as usize].flow)
            .max()
            .unwrap_or(Flow::Stream);
        dale.main = main;
        let of = theirs.map(|at| at.map(|at| angle(along(&course, at))));
        let to = ends.map(|at| at.map(|at| angle(along(&own, at))));
        dale.twist = Twist::new(of, to);
        if of[0].is_none() {
            let before = own.iter().take(first.ceil() as usize).rev();
            let mut stub = vec![along(&own, first)];
            stub.extend(before.take_while(|p| p.length() < rim));
            stub.reverse();
            dale.stubs[0] = stub;
        }
        if of[1].is_none() {
            let after = own.iter().skip(last.floor() as usize + 1);
            dale.stubs[1].push(along(&own, last));
            dale.stubs[1].extend(after.take_while(|p| p.length() < rim));
        }
        dale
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
        let passing = near.iter().filter(|k| nearest(k) < 0.9 * self.radius);
        let size = |k: u32| terrain.rivers[k as usize].m3_s;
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

    /// How far the ring has turned here, 0 at the rim.
    fn share(&self, p: DVec2, clear: f64) -> f64 {
        self.hold(p.length()) * clear
    }

    /// Where a point of the planet comes to lie, or `back` from there.
    fn turned(&self, p: DVec2, clear: f64, back: bool) -> DVec2 {
        let share = self.share(p, clear);
        if share <= 0.0 || self.twist == Twist::None {
            return p;
        }
        DVec2::from_angle(self.twist.turn(angle(p), share, back)) * p.length()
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
        let ends = crossings(&course, self.radius).unwrap_or([None; 2]);
        let bend = |part: &[DVec2]| -> Vec<DVec2> {
            // The ring draws a way out to several times its length.
            let fine = close(part, STEP_KM / 6.0);
            let bent = fine
                .iter()
                .map(|p| self.turned(*p, round.clearance(self, *p), false));
            let mut out: Vec<DVec2> = Vec::new();
            for p in bent {
                if out.last().is_none_or(|l| l.distance(p) >= STEP_KM) {
                    out.push(p);
                }
            }
            out
        };
        let mut line = match ends[0] {
            Some(at) => bend(&course[..=at as usize]),
            None => self.stubs[0].clone(),
        };
        line.extend(&self.river);
        match ends[1] {
            Some(at) => line.extend(bend(&course[at.ceil() as usize..])),
            None => line.extend(&self.stubs[1]),
        }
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

/// Of one point: which valley has it, how much of it, and the point of the planet that
/// comes to lie there.
struct Lie<'a> {
    dale: &'a Dale,
    p: DVec2,
    hold: f64,
    planet: DVec3,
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
            hold: dale.share(p, clear),
            planet: dale.place(dale.turned(p, clear, true)),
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
        let (height, level) = self.terrain.bare(lie.planet);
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
                let planet = self.terrain.broad(lie.planet);
                mix(planet, lie.dale.height(lie.p), lie.hold)
            }
        }
    }

    pub fn by_a_river(&self, d: DVec3) -> bool {
        match self.lie(d) {
            None => self.terrain.by_a_river(d),
            Some(lie) => lie.hold < 1.0 && self.terrain.by_a_river(lie.planet),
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
        let there = self.terrain.spot(lie.planet, valleys);
        match level {
            // A bank at a river's mouth is dry though it lies under the sea's level.
            Some(level) if height < level && matches!(there.wet, Wet::Sea | Wet::Lake) => Spot {
                height,
                wet: there.wet,
                surface: level,
            },
            _ => {
                // The bed of a river that is cut, else the ground.
                let ground = match there.wet {
                    Wet::Sea | Wet::Lake => there.height,
                    Wet::Dry | Wet::River => there.surface,
                };
                let ground = mix(ground, own, lie.hold);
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
            let [up, down] = &dale.stubs;
            let own = River::new(dale.flow, m3_s, place(&dale.river), narrow);
            out.push(own);
            for stub in [up, down] {
                for pair in stub.windows(2) {
                    let thin = narrow * dale.hold(pair[0].midpoint(pair[1]).length());
                    out.push(River::new(dale.flow, m3_s, place(pair), thin));
                }
            }
        }
        out.retain(|r| r.way.len() > 1 && near(r, 1.5 + r.width_km()));
        out
    }

    /// One of the planet's rivers, led round the ring to where the valley has it.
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
        for pair in river.way.windows(2) {
            let parts = (pair[0].distance(pair[1]) * RADIUS_KM / STEP_KM)
                .ceil()
                .max(1.0);
            for part in 0..=parts as usize {
                if part == 0 && !way.is_empty() {
                    continue;
                }
                let d = pair[0].lerp(pair[1], part as f64 / parts).normalize();
                let Some(lie) = self.lie(d) else {
                    if last != 1.0 {
                        put(&mut way, last);
                        last = 1.0;
                    }
                    way.push(d);
                    continue;
                };
                let hold = lie.hold;
                if lie.p.length() < lie.dale.radius {
                    put(&mut way, last);
                    way.clear();
                    continue;
                }
                let thin = if lie.dale.main.contains(&k) {
                    mix(1.0, lie.dale.breadth(self.terrain).0, hold)
                } else {
                    // One that is not the valley's ends before it.
                    1.0 - hold
                };
                let clear = self.clearance(lie.dale, lie.p);
                way.push(lie.dale.place(lie.dale.turned(lie.p, clear, false)));
                if (thin - last).abs() > 0.08 {
                    put(&mut way, thin);
                    last = thin;
                }
            }
        }
        put(&mut way, last);
    }
}

impl Dale {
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
