//! Where every house of a settlement stands: [`City::place`].
//!
//! A [`City`] is laid out by going through its past in order: a way comes, a
//! quarter begins, a wall is built. Each only takes ground that nobody had, so what
//! comes later moves nothing that stood. Of the counts of a quarter nothing is read
//! here. House `n` of a quarter is the `n`th place of an order that is fixed when
//! the quarter begins, and each place is only held against those before it.
//!
//! Ways first: the lanes of the founders' village run on into the land, forks leave
//! them for other places, and the fields lie between. Then the fields are built
//! over, those nearest to where a quarter begins first, and lanes between fields
//! become its streets.
//!
//! `approximate`: how many houses there are is counted, where they stand is not.

use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use kepler_sim::Homeland;
use kepler_sim::dice::Dice;
use kepler_sim::growth::{By, Era, Grown, Growth, MarkKind, NEVER, radians};
use kepler_sim::valley::{Cover, GRID, SIZE_M, Valley};

use super::faces::{BORDER, Cut, Face, Ground, Kind, Owner, Way};
use super::geo::{Line, Luck, P, Slab, number, off_line, p, turn};
use super::lots::{self, Around, Block, Built, Lot, Roof, Use};
use super::woods;

/// Ground farther out than this is not looked at, metres.
const WORLD_M: f64 = 24_000.0;
/// How much the age of a house has to say in when it is rebuilt; the rest is luck.
const BY_AGE: f64 = 0.45;
/// Years in which a burnt quarter shows its fire, and the houses it may begin in.
const BURNING_YEARS: u16 = 40;
const OLDEST: usize = 60;
/// House places that a quarter's ground should have for each that it must have.
const SPARE: f64 = 1.25;
/// Steps in which a way is drawn, metres.
const STEP_M: f64 = 30.0;
/// Steeper than this nobody builds.
const STEEP: f64 = 0.13;
/// From the water at its usual level to a wall, metres.
const BANK_M: f64 = 9.0;
/// Half of a way out, of a lane between fields, of the ground at a town wall.
const ARM_HALF_M: f64 = 7.5;
const LANE_HALF_M: f64 = 4.0;
const RAIL_HALF_M: f64 = 13.0;
const WALL_HALF_M: f64 = 15.0;
/// How far round the old square ground is dearest, metres.
const CENTRE_M: f64 = 950.0;
/// Floors that a house can carry for each metre of its thinner side, and at most.
const HIGHEST_A_METRE: f64 = 2.1;
const MOST_FLOORS: f64 = 44.0;
/// Halts by the rail and villages by the ways lie so far from each other, metres.
const HALTS_M: (f64, f64) = (1_500.0, 2_300.0);
const HAMLETS_M: (f64, f64) = (1_700.0, 3_100.0);
const HAMLETS_TO_M: f64 = 13_000.0;
/// Share of a quarter's houses that stand in ribbons along the ways out, and the
/// length of way that each takes there, metres.
const RIBBONS: f64 = 0.09;
const RIBBON_FRONT_M: f64 = 14.0;
/// How far along the bank from the landing the first quay reaches, metres.
const QUAY_M: f64 = 190.0;
/// How deep the ground is that ribbons of houses take along a way, metres.
const RIBBON_M: f64 = 42.0;
/// How far round the last houses a wall is drawn, metres.
const WALL_OUT_M: f64 = 26.0;

/// The ground a settlement stands on, metres from its square.
pub struct Site {
    pub seed: u64,
    pub land: Homeland,
    /// The founders' house places, best first, and what else stands among them.
    pub homes: Vec<P>,
    pub taken: Vec<P>,
    /// The lanes those houses stand at.
    pub lanes: Vec<Vec<P>>,
    /// The middle of the river with half the width of its water.
    pub river: Vec<(P, f64)>,
    pub low: P,
    pub high: P,
    valley: Valley,
}

impl Site {
    pub fn of(valley: &Valley) -> Arc<Self> {
        let square = valley.square;
        let here = move |at: &[f32; 2]| {
            p(
                f64::from(at[0]) - f64::from(square[0]),
                f64::from(at[1]) - f64::from(square[1]),
            )
        };
        let taken = valley
            .workshops
            .iter()
            .chain(&valley.sites)
            .chain(&valley.shrines);
        let river: Vec<P> = valley.river.iter().map(here).collect();
        let last = river.len().max(2) as f64 - 1.0;
        let size = f64::from(SIZE_M);
        let edge = |at: f32| -f64::from(at) + 150.0;
        Arc::new(Self {
            seed: valley.seed,
            land: valley.homeland,
            homes: valley.homes.iter().map(here).collect(),
            taken: taken.map(here).filter(|q| q.len() < 520.0).collect(),
            lanes: village_lanes(valley.seed),
            // As wide as the viewer draws it at the usual level, and a little more.
            river: (0..river.len())
                .map(|i| (river[i], 1.2 * (16.0 + 20.0 * i as f64 / last)))
                .collect(),
            low: p(edge(square[0]), edge(square[1])),
            high: p(
                edge(square[0]) + size - 300.0,
                edge(square[1]) + size - 300.0,
            ),
            valley: valley.clone(),
        })
    }

    pub fn height(&self, at: P) -> f64 {
        let square = self.valley.square;
        let here = [at.x as f32 + square[0], at.y as f32 + square[1]];
        f64::from(self.valley.height_at(here))
    }

    /// Share of the first forest about a point.
    fn cover(&self, at: P) -> f64 {
        const CELL: f64 = SIZE_M as f64 / (GRID - 1) as f64;
        let most = (GRID - 1) as f64;
        let x = ((at.x + f64::from(self.valley.square[0])) / CELL).clamp(0.0, most);
        let y = ((at.y + f64::from(self.valley.square[1])) / CELL).clamp(0.0, most);
        let (i, j) = ((x as usize).min(GRID - 2), (y as usize).min(GRID - 2));
        let (fx, fy) = (x - i as f64, y - j as f64);
        let is = |dx: usize, dy: usize| {
            f64::from(u8::from(
                self.valley.cover[(j + dy) * GRID + i + dx] == Cover::Forest,
            ))
        };
        let low = is(0, 0) * (1.0 - fx) + is(1, 0) * fx;
        let high = is(0, 1) * (1.0 - fx) + is(1, 1) * fx;
        low * (1.0 - fy) + high * fy
    }

    /// Whether trees stand here while the land is farmed so far, see [`woods`].
    pub fn is_wood(&self, at: P, farmed: f64) -> bool {
        let depth = woods::depth(self.seed, at, &|q| self.cover(q));
        depth > 0.4 && woods::stands(depth, at.len(), farmed, self.steep(at) >= STEEP)
    }

    fn steep(&self, at: P) -> f64 {
        const D: f64 = 120.0;
        let h = |x: f64, y: f64| self.height(at + p(x, y));
        p(h(D, 0.0) - h(-D, 0.0), h(0.0, D) - h(0.0, -D)).len() / (2.0 * D)
    }
}

/// The lanes along which `Valley` strings the founders' houses: the same dice in the
/// same order as in its `place_homes`, which keeps only the houses. A test holds
/// the two together.
fn village_lanes(seed: u64) -> Vec<Vec<P>> {
    let mut dice = Dice::new(seed, "valley-homes", 0);
    let count = 4 + dice.below(3);
    let start = dice.range(0.0, TAU);
    let mut lanes = Vec::new();
    for lane in 0..count {
        let mut heading = start + lane as f64 / count as f64 * TAU + dice.range(-0.3, 0.3);
        let mut tip = P::polar(heading, 40.0);
        let mut bend = dice.range(-0.1, 0.1);
        let mut line = vec![P::default(), tip];
        for _ in 0..11 {
            bend = (bend + dice.range(-0.08, 0.08)).clamp(-0.16, 0.16);
            heading += bend;
            tip = tip + P::polar(heading, 30.0);
            line.push(tip);
            dice.range(13.0, 30.0);
            dice.range(13.0, 30.0);
        }
        lanes.push(line);
    }
    lanes
}

/// A house as it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct House {
    /// Metres from the square, east and north.
    pub at: [f32; 2],
    /// Where the front looks, radians, 0 is east.
    pub facing: f32,
    /// Breadth of the front, and depth.
    pub size: [f32; 2],
    pub floors: u8,
    pub roof: Roof,
    pub era: Era,
}

/// What became of a house place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    LivedIn,
    Empty,
    /// Walls stand, the roof has fallen in or burnt.
    Roofless,
    /// Grass over the footings.
    Gone,
}

/// Something apart from the houses, where it really found room.
#[derive(Clone, Debug)]
pub enum Apart {
    /// Round the town, a gate where a way goes through. It stood until the year.
    Wall {
        lines: Vec<Vec<P>>,
        gates: Vec<P>,
        since: u16,
        until: u16,
    },
    Bridge {
        from: P,
        to: P,
        since: u16,
    },
    Quay {
        line: Vec<P>,
        since: u16,
    },
    Stop {
        at: P,
        towards: f64,
        since: u16,
    },
    /// Its own ground, by number of the face.
    Seat {
        kind: MarkKind,
        face: Face,
        since: u16,
    },
}

/// What is fixed when a quarter begins.
struct Start {
    id: u8,
    first: Era,
    founded: u16,
    from: P,
    reach: f64,
    arm: Vec<P>,
}

/// A quarter with its ground and all houses it will ever have room for.
struct Quarter {
    start: Start,
    fields: Vec<Face>,
    built: Built,
    /// The streets it laid itself, numbered on from `shared`.
    streets: Vec<Way>,
    shared: usize,
}

pub struct City {
    pub site: Arc<Site>,
    /// Free ground and the ways that no quarter laid.
    pub ground: Ground,
    pub apart: Vec<Apart>,
    /// The way each arm goes out by, and where it begins to be its own.
    pub arms: Vec<u32>,
    quarters: Vec<Quarter>,
    stops: Vec<(P, u16)>,
    /// Which of them are the ends of lines.
    termini: Vec<usize>,
    /// Old villages and inns by the ways out, which a town grows round later.
    hamlets: Vec<P>,
    /// Landings that nobody lives at yet, and how far along the bank they reach.
    quays: Vec<(u16, f64)>,
    /// Faces that hold one row of houses at a way.
    strips: BTreeSet<u64>,
    /// What the village keeps open: its green, and the common before it.
    green: Option<Face>,
    common: Option<Face>,
    /// How much of the past is laid out: arms, marks, quarters, and the last of it.
    done: ([usize; 3], (u16, u8)),
    /// The founders' lanes come first, then arms, as they came.
    roads: Vec<u32>,
    old: Vec<Slab>,
    ford: Option<(P, P)>,
    /// The middle of the river, and half its water and banks.
    river: Vec<P>,
    wide: Vec<f64>,
}

impl City {
    /// Lays out all quarters. Reads nothing that changes later.
    pub fn new(site: &Arc<Site>, growth: &Growth) -> Self {
        let mut city = Self {
            site: site.clone(),
            ground: Ground::new(
                p(site.low.x.max(-WORLD_M), site.low.y.max(-WORLD_M)),
                p(site.high.x.min(WORLD_M), site.high.y.min(WORLD_M)),
            ),
            apart: Vec::new(),
            arms: Vec::new(),
            quarters: Vec::new(),
            stops: Vec::new(),
            termini: Vec::new(),
            hamlets: Vec::new(),
            strips: BTreeSet::new(),
            quays: Vec::new(),
            green: None,
            common: None,
            done: ([0, 0, 1], (0, 0)),
            roads: Vec::new(),
            old: homes(site),
            ford: None,
            river: Vec::new(),
            wide: Vec::new(),
        };
        city.lay_water();
        city.lay_lanes();
        city.settle_village(growth.quarters.first());
        city.grow(growth);
        city
    }

    /// Lays out what is new in the growth and leaves alone what is laid. Only if
    /// something older than the last known came in between, all is laid anew.
    /// Returns how many quarters are new.
    pub fn grow(&mut self, growth: &Growth) -> usize {
        let [arms, marks, quarters] = self.done.0;
        // The past in order. In one year a way comes before those who follow it.
        let mut past: Vec<(u16, u8, usize)> = Vec::new();
        let new = |i: &usize, from: usize| *i >= from;
        let all = growth.arms.iter().enumerate();
        past.extend(
            all.filter(|(i, _)| new(i, arms))
                .map(|(i, a)| (a.since, 0, i)),
        );
        let all = growth.marks.iter().enumerate();
        past.extend(
            all.filter(|(i, _)| new(i, marks))
                .map(|(i, m)| (m.since, 1, i)),
        );
        let all = growth.quarters.iter().enumerate();
        past.extend(
            all.filter(|(i, _)| new(i, quarters))
                .map(|(i, q)| (q.founded, 2, i)),
        );
        past.sort_unstable();
        if past.first().is_some_and(|e| (e.0, e.1) < self.done.1) {
            *self = Self::new(&self.site, growth);
            return self.quarters.len();
        }
        self.arms.resize(growth.arms.len(), BORDER);
        let before = self.quarters.len();
        for (year, what, i) in past {
            match what {
                0 => self.lay_arm(growth, i),
                1 => self.set_mark(growth, i, year),
                _ => self.begin(&growth.quarters[i]),
            }
            self.done.1 = (year, what);
        }
        self.done.0 = [
            growth.arms.len(),
            growth.marks.len(),
            growth.quarters.len().max(1),
        ];
        for wall in &mut self.apart {
            if let Apart::Wall { since, until, .. } = wall {
                *until = taken_down(growth, *since);
            }
        }
        self.quarters.len() - before
    }

    /// Where house `n` of a quarter stands, or none if there is no room for so many.
    pub fn place(&self, growth: &Growth, quarter: usize, n: usize) -> Option<House> {
        let lot = self.lots(quarter).get(n)?;
        let q = &growth.quarters[quarter];
        let turn = self.turn(growth, quarter, n);
        let era = if turn < u64::from(q.renewed) {
            q.era
        } else {
            q.older()
        };
        let floors = match (era, q.first) {
            (Era::Brick, Era::Wood | Era::Stone) => (lot.floors + 1).min(6),
            (Era::Rail, Era::Wood | Era::Stone | Era::Brick) => (lot.floors + 2).min(6),
            (Era::Wires, _) => self.with_lifts(lot, turn),
            _ => lot.floors,
        };
        Some(House {
            at: [lot.slab.at.x as f32, lot.slab.at.y as f32],
            facing: lot.facing as f32,
            size: [2.0 * lot.slab.half.x as f32, 2.0 * lot.slab.half.y as f32],
            floors,
            roof: lot.roof,
            era,
        })
    }

    /// Its place in the order of rebuilding, 0 to 254: the oldest houses and those
    /// that burnt are rebuilt before the others. It sinks as the quarter grows, so
    /// that nothing new grows old again, unless a second fire makes the first
    /// forgotten.
    fn turn(&self, growth: &Growth, quarter: usize, n: usize) -> u64 {
        let q = &growth.quarters[quarter];
        let luck = Luck::of(&[self.site.seed, quarter as u64, n as u64, 9]).unit();
        let old = if self.has_burnt(growth, quarter, n) {
            0.0
        } else {
            (n as f64 / f64::from(q.houses.max(1))).min(1.0)
        };
        let late = (1.0 - BY_AGE) * luck + BY_AGE * old;
        // As many come before it as the counted share says: the two together are
        // spread like the sum of two throws.
        let (low, high) = (BY_AGE.min(1.0 - BY_AGE), BY_AGE.max(1.0 - BY_AGE));
        let before = if late < low {
            late * late / (2.0 * low * high)
        } else if late < high {
            (late - low / 2.0) / high
        } else {
            1.0 - (1.0 - late).powi(2) / (2.0 * low * high)
        };
        (before * 254.99) as u64
    }

    /// Where the last fire of a quarter began, among its oldest houses.
    fn hearth(&self, growth: &Growth, quarter: usize) -> P {
        let q = &growth.quarters[quarter];
        let fire = Luck::of(&[self.site.seed, quarter as u64, u64::from(q.burnt)]).unit();
        let count = usize::from(q.houses).min(self.lots(quarter).len());
        let began = (fire * count.min(OLDEST) as f64) as usize;
        self.lots(quarter)
            .get(began)
            .map_or(P::default(), |lot| lot.slab.at)
    }

    /// Whether the last fire took the house here, and it is long rebuilt.
    fn has_burnt(&self, growth: &Growth, quarter: usize, n: usize) -> bool {
        let q = &growth.quarters[quarter];
        if q.burnt == NEVER || growth.year < q.burnt.saturating_add(BURNING_YEARS) {
            return false;
        }
        let share = f64::from(q.burnt_share) / 255.0;
        let reach = self.quarters[quarter].start.reach * share.sqrt();
        let lot = &self.lots(quarter)[n];
        lot.slab.at.to(self.hearth(growth, quarter)) < reach
    }

    /// How much a place is worth, 0 to 1: at the old square, where the rail stops
    /// and where a village was before the town came.
    pub fn worth(&self, at: P) -> f64 {
        let near = |to: P, wide: f64| (-(at.to(to) / wide).powi(2)).exp();
        let mut most = near(P::default(), CENTRE_M);
        for (i, stop) in self.stops.iter().enumerate() {
            // The first of each line is where the ways meet.
            let share = if self.termini.contains(&i) { 0.95 } else { 0.5 };
            most = most.max(share * near(stop.0, 520.0));
        }
        for hamlet in &self.hamlets {
            most = most.max(0.45 * near(*hamlet, 300.0));
        }
        most
    }

    /// Floors of a house that was built or rebuilt since there are lifts: as many as
    /// the ground is worth and the house is broad enough for.
    fn with_lifts(&self, lot: &Lot, turn: u64) -> u8 {
        let thin = 2.0 * lot.slab.half.x.min(lot.slab.half.y);
        let worth = self.worth(lot.slab.at);
        // Not every owner builds as high as he may.
        let bold = 0.45 + 0.55 * (turn as f64 / 255.0 * 7.0).fract();
        let high = worth.powf(1.4) * bold * (thin * HIGHEST_A_METRE);
        let least = f64::from(lot.floors) + if lot.behind { 0.0 } else { 2.0 * worth };
        least.max(high).min(MOST_FLOORS) as u8
    }

    /// What became of each house place of a quarter, as many of each as are counted.
    pub fn states(&self, growth: &Growth, quarter: usize) -> Vec<State> {
        let q = &growth.quarters[quarter];
        let count = usize::from(q.houses).min(self.lots(quarter).len());
        let lots = &self.lots(quarter)[..count];
        let burning = q.burnt != NEVER && growth.year < q.burnt.saturating_add(BURNING_YEARS);
        // A fire begins in one house and takes those around it.
        let began = self.hearth(growth, quarter);
        let mut order: Vec<(f64, usize)> = lots
            .iter()
            .enumerate()
            .map(|(n, l)| {
                let luck = number(&[self.site.seed, quarter as u64, n as u64, 13]) as f64
                    / u64::MAX as f64;
                let leaves = if burning {
                    1.0 - l.slab.at.to(began) / (2.0 * self.quarters[quarter].start.reach)
                        + 0.05 * luck
                } else {
                    // The last built and worst placed are left first.
                    0.45 * n as f64 / count.max(1) as f64 + 0.55 * luck
                };
                (leaves, n)
            })
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let lived = usize::from(q.lived_in).min(count);
        let empty = usize::from(q.empty).min(count - lived);
        let fallen = count - lived - empty;
        let mut states = vec![State::LivedIn; count];
        for (rank, (_, n)) in order.into_iter().enumerate() {
            states[n] = if rank < lived {
                State::LivedIn
            } else if rank < lived + empty {
                State::Empty
            } else if burning || rank < lived + empty + fallen / 3 {
                State::Roofless
            } else {
                State::Gone
            };
        }
        states
    }

    /// All house places of a quarter in the order in which they are built.
    pub fn lots(&self, quarter: usize) -> &[Lot] {
        &self.quarters[quarter].built.lots
    }

    pub fn blocks(&self, quarter: usize) -> &[Block] {
        &self.quarters[quarter].built.blocks
    }

    pub fn halls(&self, quarter: usize) -> &[Slab] {
        &self.quarters[quarter].built.halls
    }

    /// A way by the number that lots, blocks and streets of a quarter call it.
    pub fn way(&self, quarter: usize, number: u32) -> &Way {
        let q = &self.quarters[quarter];
        match (number as usize).checked_sub(q.shared) {
            Some(own) => &q.streets[own],
            None => &self.ground.ways[number as usize],
        }
    }

    /// From which number on the ways of a quarter are its own.
    pub fn own_from(&self, quarter: usize) -> usize {
        self.quarters[quarter].shared
    }

    pub fn quarters(&self) -> usize {
        self.quarters.len()
    }

    /// The fields a quarter was given.
    pub fn fields(&self, quarter: usize) -> &[Face] {
        &self.quarters[quarter].fields
    }

    pub fn old_homes(&self) -> &[Slab] {
        &self.old
    }

    /// Lays the streets of a quarter in its fields and finds its house places.
    fn build(&self, start: Start, mut fields: Vec<Face>, ribbons: &[(Face, u32)]) -> Quarter {
        for face in &mut fields {
            face.owner = Owner::Quarter(start.id);
        }
        let shared = self.ground.ways.len();
        let mut ground = Ground {
            faces: Vec::new(),
            ways: self.ground.ways.clone(),
        };
        let stops = self.stops_by(start.founded);
        let old: &[Slab] = if start.id == 0 { &self.old } else { &[] };
        let ribbons: Vec<(u64, u32)> = ribbons.iter().map(|r| (r.0.name, r.1)).collect();
        let around = Around {
            ribbons: &ribbons,
            ..self.around(&start, &stops, old)
        };
        let mut built = lots::build(&mut ground, fields.clone(), &around);
        if start.id == 0 {
            self.founders_first(&mut built);
        }
        let streets = ground.ways.split_off(shared);
        Quarter {
            start,
            fields,
            built,
            streets,
            shared,
        }
    }

    fn stops_by(&self, year: u16) -> Vec<P> {
        self.stops
            .iter()
            .filter(|s| s.1 <= year)
            .map(|s| s.0)
            .collect()
    }

    fn around<'b>(&'b self, start: &'b Start, stops: &'b [P], old: &'b [Slab]) -> Around<'b> {
        Around {
            land: self.site.land,
            seed: self.site.seed,
            quarter: start.id,
            first: start.first,
            from: start.from,
            reach: start.reach,
            arm: &start.arm,
            stops,
            hamlets: &self.hamlets,
            ribbons: &[],
            old,
        }
    }

    /// The founders' places come before all that fill the gaps between them.
    fn founders_first(&self, built: &mut Built) {
        let homes = &self.old[..self.site.homes.len()];
        let roads = &self.roads;
        let lot = |s: &Slab| {
            let way = roads
                .iter()
                .min_by(|a, b| {
                    let near = |w: u32| off_line(s.at, &self.ground.ways[w as usize].line);
                    near(**a).total_cmp(&near(**b))
                })
                .copied()
                .unwrap_or(BORDER);
            Lot::founders(*s, way)
        };
        let mut lots: Vec<Lot> = homes.iter().map(lot).collect();
        lots.append(&mut built.lots);
        built.lots = lots;
    }

    // ---- the ground before anybody built ------------------------------------

    fn lay_water(&mut self) {
        let river = &self.site.river;
        if river.len() < 2 {
            return;
        }
        let points: Vec<P> = river.iter().map(|r| r.0).collect();
        let (middle, wide) = smooth(&points, &river.iter().map(|r| r.1).collect::<Vec<_>>());
        self.river = points;
        self.wide = river.iter().map(|r| r.1 + BANK_M).collect();
        let mut banks = Vec::new();
        for side in [1.0, -1.0] {
            let at = |i: usize| {
                let (a, b) = (middle[i.max(1) - 1], middle[(i + 1).min(middle.len() - 1)]);
                middle[i] + (b - a).unit().left() * (side * (wide[i] + BANK_M))
            };
            let line: Vec<P> = (0..middle.len()).map(at).collect();
            banks.push(self.ground.add(line, Kind::Bank, 1.0));
        }
        for bank in &banks {
            self.ground.cut(*bank);
        }
        for face in &mut self.ground.faces {
            let has = |w: &u32| face.ways.contains(w);
            if banks.iter().all(has) && off_line(some_ground(face), &middle) < 400.0 {
                let q = some_ground(face);
                let near = (0..middle.len())
                    .min_by(|a, b| middle[*a].to(q).total_cmp(&middle[*b].to(q)))
                    .unwrap_or(0);
                if off_line(q, &middle) < wide[near] + BANK_M {
                    face.owner = Owner::Water;
                }
            }
        }
        // People cross where the water is nearest to the village.
        let i = (1..middle.len() - 1)
            .min_by(|a, b| middle[*a].len().total_cmp(&middle[*b].len()))
            .unwrap_or(0);
        let across = (middle[(i + 1).min(middle.len() - 1)] - middle[i.max(1) - 1])
            .unit()
            .left();
        let across = if across.dot(middle[i]) < 0.0 {
            -across
        } else {
            across
        };
        let half = wide[i] + BANK_M + 1.0;
        self.ford = Some((middle[i] - across * half, middle[i] + across * half));
    }

    /// The middle of the river as it is drawn, with half its width.
    pub fn river_line(&self) -> (Vec<P>, Vec<f64>) {
        let river = &self.site.river;
        let points: Vec<P> = river.iter().map(|r| r.0).collect();
        smooth(&points, &river.iter().map(|r| r.1).collect::<Vec<_>>())
    }

    fn wet(&self, at: P) -> bool {
        let near = self.river.windows(2).zip(&self.wide);
        near.into_iter()
            .any(|(s, wide)| super::geo::off(at, s[0], s[1]) < *wide)
    }

    /// How often a straight way would have to cross the water.
    fn crossings(&self, a: P, b: P) -> usize {
        let over = |s: &&[P]| super::geo::meet(a, b, s[0], s[1]).is_some();
        self.river.windows(2).filter(over).count()
    }

    fn lay_lanes(&mut self) {
        let lanes = self.site.lanes.clone();
        let ends: Vec<P> = lanes.iter().map(|l| l[l.len() - 1]).collect();
        // The lane that looks most to the water leads down to the ford.
        let to_ford = self.ford.and_then(|(near, _)| {
            (0..ends.len()).min_by(|a, b| {
                let off = |i: usize| turn(ends[i].angle(), near.angle()).abs();
                off(*a).total_cmp(&off(*b))
            })
        });
        let mut long: Vec<Vec<P>> = Vec::new();
        for (i, lane) in lanes.iter().enumerate() {
            let mut luck = Luck::of(&[self.site.seed, i as u64, 21]);
            // Away from both neighbours, or two lanes would soon share one field.
            let others = (0..ends.len()).filter(|k| *k != i);
            let push: f64 = others
                .map(|k| turn(ends[k].angle(), ends[i].angle()))
                .map(|t| t.signum() * (0.9 - t.abs()).max(0.0) * 0.5)
                .sum();
            let bearing = ends[i].angle() + push.clamp(-0.6, 0.6);
            let goals = match self.ford {
                Some((near, far)) if to_ford == Some(i) => vec![near, far],
                _ => Vec::new(),
            };
            let out = self.wander(lane, &goals, bearing, &mut luck);
            long.push(out);
        }
        // Two that leave opposite each other are one way through the village.
        let first = 0;
        let across = (1..long.len()).max_by(|a, b| {
            let t = |i: usize| turn(ends[first].angle(), ends[i].angle()).abs();
            t(*a).total_cmp(&t(*b))
        });
        let through = across.unwrap_or(0);
        let mut line: Vec<P> = long[first].iter().rev().copied().collect();
        line.extend(long[through].iter().skip(1));
        let mut made = vec![(first, line)];
        made.extend(
            (0..long.len())
                .filter(|i| *i != first && *i != through)
                .map(|i| (i, long[i].clone())),
        );
        for (_, line) in made {
            let way = self.ground.add(line, Kind::Lane, ARM_HALF_M);
            self.ground.cut(way);
            self.roads.push(way);
        }
    }

    /// A way grown out of `start` by one who walks to the goals and then on in a
    /// direction, up to the border, or to water unless it was a goal to cross it.
    fn wander(&self, start: &[P], goals: &[P], bearing: f64, luck: &mut Luck) -> Vec<P> {
        let mut line = start.to_vec();
        let mut at = line[line.len() - 1];
        let mut heading = (at - line[line.len() - 2]).angle();
        let (w1, w2) = (luck.range(500.0, 900.0), luck.range(1_900.0, 3_300.0));
        let (f1, f2) = (luck.range(0.0, TAU), luck.range(0.0, TAU));
        let mut gone = 0.0;
        for goal in goals {
            let first = goal.to(at) > 1.5 * STEP_M;
            while first && at.to(*goal) > 1.2 * STEP_M && gone < 4_000.0 {
                let sway = 0.25 * (gone / w1 * TAU + f1).sin() * (at.to(*goal) / 500.0).min(1.0);
                let want = (*goal - at).angle() + sway;
                heading += turn(heading, want).clamp(-0.3, 0.3);
                at = at + P::polar(heading, STEP_M);
                gone += STEP_M;
                line.push(at);
            }
            at = *goal;
            line.push(at);
        }
        if goals.len() > 1 {
            heading = (goals[goals.len() - 1] - goals[goals.len() - 2]).angle();
        }
        let edge = &self.ground.faces;
        let water: Vec<&Face> = edge.iter().filter(|f| f.owner == Owner::Water).collect();
        while at.len() < 2.0 * WORLD_M {
            let calm = 1.0 / (1.0 + gone / 9_000.0);
            let sway =
                calm * (0.24 * (gone / w1 * TAU + f1).sin() + 0.2 * (gone / w2 * TAU + f2).sin());
            heading += turn(heading, bearing + sway).clamp(-0.11, 0.11);
            let next = at + P::polar(heading, STEP_M);
            gone += STEP_M;
            if self.wet(next)
                && let Some(face) = water.iter().find(|f| f.holds(next))
            {
                // Ends on the bank itself.
                let hit = face
                    .edges()
                    .filter_map(|(a, b, _)| super::geo::meet(at, next, a, b).map(|m| m.0))
                    .fold(1.0, f64::min);
                line.push(at.mix(next, hit));
                return line;
            }
            at = next;
            line.push(at);
            let (lo, hi) = (self.site.low, self.site.high);
            if at.x < lo.x.max(-WORLD_M)
                || at.y < lo.y.max(-WORLD_M)
                || at.x > hi.x.min(WORLD_M)
                || at.y > hi.y.min(WORLD_M)
            {
                break;
            }
        }
        line
    }

    // ---- the past, one event at a time --------------------------------------

    /// The ground within the ring of the founders' houses.
    fn settle_village(&mut self, village: Option<&Grown>) {
        let far = |angle: f64| {
            let near = self.site.homes.iter().map(|h| {
                let t = turn(angle, h.angle()).abs();
                h.len() * (1.0 - (t / 0.55).powi(2)).max(0.0).powf(0.35)
            });
            near.fold(230.0, f64::max) + 24.0
        };
        const ROUND: usize = 72;
        let raw: Vec<f64> = (0..ROUND)
            .map(|k| far(k as f64 / ROUND as f64 * TAU))
            .collect();
        // Twice round, so that every wedge sees a whole stretch of it.
        let ring: Vec<P> = (0..=2 * ROUND)
            .map(|k| {
                let mean: f64 = (0..5)
                    .map(|d| raw[(k + ROUND + d - 2) % ROUND])
                    .sum::<f64>()
                    / 5.0;
                // Yards end where the neighbour's do, not at a circle.
                let yards = Luck::of(&[self.site.seed, (k % ROUND / 4) as u64, 61]).unit();
                P::polar(k as f64 / ROUND as f64 * TAU, mean + 46.0 * yards)
            })
            .collect();
        let round = ring[..=ROUND].to_vec();
        let way = self.ground.add(ring, Kind::Lane, LANE_HALF_M);
        self.ground.cut(way);
        self.ground.ways[way as usize].line = Arc::new(round.clone());
        self.roads.push(way);
        let outline = Face::new(0, round[..ROUND].to_vec(), vec![way; ROUND], Owner::Nobody);
        let mut fields = Vec::new();
        for face in &mut self.ground.faces {
            if face.owner == Owner::Nobody && outline.holds(some_ground(face)) {
                face.owner = Owner::Quarter(0);
                fields.push(face.clone());
            }
        }
        // All lanes in one line, out and back.
        let lanes = self
            .site
            .lanes
            .iter()
            .flat_map(|l| l.iter().chain(l.iter().rev()));
        let start = Start {
            id: 0,
            first: village.map_or(Era::Wood, |v| v.first),
            founded: 0,
            from: P::default(),
            reach: 450.0,
            arm: lanes.copied().collect(),
        };
        let mut village = self.build(start, fields, &[]);
        self.green = self.keep_green(&mut village.built);
        self.quarters.push(village);
        self.common = self.keep_common(way);
    }

    /// The village green: a block near the square on which no founder built.
    fn keep_green(&self, built: &mut Built) -> Option<Face> {
        let free = |b: &Block| {
            (900.0..5_500.0).contains(&b.face.area)
                && !self
                    .old
                    .iter()
                    .any(|h| b.face.away(h.at) < 12.0 && b.face.holds(h.at))
        };
        let far = |b: &Block| (b.face.middle().len() - 90.0).max(0.0);
        let i = (0..built.blocks.len())
            .filter(|i| free(&built.blocks[*i]))
            .min_by(|a, b| far(&built.blocks[*a]).total_cmp(&far(&built.blocks[*b])))?;
        built.blocks[i].used = Use::Open;
        built.lots.retain(|l| l.block != i as u32);
        Some(built.blocks[i].face.clone())
    }

    /// The common: a meadow before the last yards that is nobody's own.
    fn keep_common(&mut self, ring: u32) -> Option<Face> {
        self.part_fields(P::default(), 620.0, 3.4);
        let ford = self.ford.map(|f| f.0);
        let rank = |f: &Face| {
            let to_water = ford.map_or(0.0, |w| (900.0 - w.to(f.middle())).max(0.0));
            f.middle().len() + 0.8 * to_water + (number(&[f.name, 6]) % 200) as f64
        };
        let fit = |f: &Face| {
            (14_000.0..60_000.0).contains(&f.area) && f.ways.contains(&ring) && self.is_fit(f)
        };
        let i = (0..self.ground.faces.len())
            .filter(|i| fit(&self.ground.faces[*i]))
            .min_by(|a, b| rank(&self.ground.faces[*a]).total_cmp(&rank(&self.ground.faces[*b])))?;
        self.ground.faces[i].owner = Owner::Common;
        Some(self.ground.faces[i].clone())
    }

    fn is_built(&self, at: P) -> bool {
        let taken =
            |f: &Face| matches!(f.owner, Owner::Quarter(_) | Owner::Mark(_) | Owner::Common);
        self.ground.faces.iter().any(|f| taken(f) && f.holds(at))
    }

    /// Where a straight line from the square leaves the last built ground.
    fn edge_of_town(&self, bearing: f64) -> P {
        let mut last = 380.0;
        let mut r = last;
        while r < WORLD_M {
            if self.is_built(P::polar(bearing, r)) {
                last = r;
            }
            if r - last > 2_500.0 {
                break;
            }
            r += 40.0;
        }
        P::polar(bearing, last + 60.0)
    }

    fn lay_arm(&mut self, growth: &Growth, i: usize) {
        let arm = &growth.arms[i];
        let bearing = f64::from(radians(arm.bearing));
        let mut luck = Luck::of(&[self.site.seed, u64::from(arm.to), 31]);
        match arm.by {
            // Boats leave no way on land.
            By::Water => {}
            By::Rail => {
                let from = self.edge_of_town(bearing);
                let from = if self.wet(from) {
                    from + P::polar(bearing, 160.0)
                } else {
                    from
                };
                let mut heading = bearing;
                let mut line = vec![from];
                let mut at = from;
                let wave = luck.range(5_000.0, 9_000.0);
                while at.len() < 1.5 * WORLD_M {
                    heading += turn(heading, bearing + 0.12 * (at.len() / wave * TAU).sin())
                        .clamp(-0.02, 0.02);
                    at = at + P::polar(heading, 60.0);
                    line.push(at);
                }
                let way = self.ground.add(line, Kind::Rail, RAIL_HALF_M);
                self.ground.cut(way);
                self.arms[i] = way;
                self.termini.push(self.stops.len());
                self.stops.push((from, arm.since));
                let rails = Line::new(self.ground.ways[way as usize].line.to_vec());
                let mut s = luck.range(HALTS_M.0, HALTS_M.1);
                while s < rails.len().min(HAMLETS_TO_M) {
                    self.stops.push((rails.point(s), arm.since));
                    s += luck.range(HALTS_M.0, HALTS_M.1);
                }
                self.apart.push(Apart::Stop {
                    at: from,
                    towards: bearing,
                    since: arm.since,
                });
            }
            By::Land => {
                let way = self.fork(bearing, &mut luck);
                self.ground.ways[way as usize].kind = Kind::Arm;
                self.arms[i] = way;
                if !self.roads.contains(&way) {
                    self.roads.push(way);
                }
                self.know_hamlets(way, &mut luck);
            }
        }
    }

    /// Where a way passes the villages that lay there before.
    fn know_hamlets(&mut self, way: u32, luck: &mut Luck) {
        let line = Line::new(self.ground.ways[way as usize].line.to_vec());
        let mut s = 0.0;
        while s < line.len() {
            s += luck.range(HAMLETS_M.0, HAMLETS_M.1);
            let at = line.point(s.min(line.len()));
            if (1_900.0..HAMLETS_TO_M).contains(&at.len())
                && !self.wet(at)
                && self.site.steep(at) < STEEP
                && self.hamlets.iter().all(|h| h.to(at) > 1_100.0)
            {
                self.hamlets.push(at);
            }
        }
    }

    /// The way out in a direction: one there is, or a fork off the best of them.
    fn fork(&mut self, bearing: f64, luck: &mut Luck) -> u32 {
        let goal = P::polar(bearing, 9_000.0);
        // How much a way out and a place on it would have to turn, and the cost.
        let mut best: Option<(f64, u32, usize, f64)> = None;
        for &w in &self.roads {
            let line = Line::new(self.ground.ways[w as usize].line.to_vec());
            let steps = (line.len() / 90.0) as usize;
            for k in 1..steps {
                let s = k as f64 * 90.0;
                let at = line.point(s);
                if !(500.0..5_000.0).contains(&at.len()) || at.to(goal) > 9_200.0 {
                    continue;
                }
                let ahead = (line.point(s + 60.0) - line.point(s - 60.0)).unit();
                let out = if ahead.dot(at) < 0.0 { -ahead } else { ahead };
                let need = turn(out.angle(), (goal - at).angle());
                if need.abs() > 1.35 || self.is_built(at) || self.wet(at) {
                    continue;
                }
                let already = self.ground.ways[w as usize].kind == Kind::Arm;
                let cost = (need.abs() - 0.45).abs() * 900.0
                    + at.len() * 0.9
                    + if already { 0.0 } else { 250.0 }
                    + self.crossings(at, goal) as f64 * 1_600.0;
                if best.is_none_or(|b| cost < b.0) {
                    best = Some((cost, w, k, need));
                }
            }
        }
        // A way that goes there anyway is taken as it is.
        for &w in &self.roads {
            let way = &self.ground.ways[w as usize];
            let near = |q: &P| turn(q.angle(), bearing).abs() < 0.16;
            if way.kind == Kind::Lane
                && way
                    .line
                    .iter()
                    .any(|q| (4_000.0..4_100.0).contains(&q.len()) && near(q))
            {
                return w;
            }
        }
        let Some((_, w, k, need)) = best else {
            return self.roads[0];
        };
        let line = Line::new(self.ground.ways[w as usize].line.to_vec());
        let s = k as f64 * 90.0;
        let at = line.point(s);
        let ahead = (line.point(s + 60.0) - line.point(s - 60.0)).unit();
        let out = if ahead.dot(at) < 0.0 { -ahead } else { ahead };
        let leave = out.angle() + need.signum() * need.abs().max(0.5);
        let start = [at, at + P::polar(leave, STEP_M)];
        let path = self.wander(&start, &[], bearing, luck);
        let way = self.ground.add(path, Kind::Arm, ARM_HALF_M);
        self.ground.ways[way as usize].ends = [w, BORDER];
        self.ground.cut(way);
        way
    }

    /// Parts free ground near a point until no field is larger than it should be.
    fn part_fields(&mut self, near: P, within: f64, hectares: f64) {
        let side = (hectares * 10_000.0 / 1.45).sqrt();
        let cut = Cut {
            size: p(side * 1.45, side),
            loose: 0.17,
            bends: true,
            kind: Kind::Lane,
            half: LANE_HALF_M,
            along: None,
        };
        let faces = std::mem::take(&mut self.ground.faces);
        let mut done = Vec::with_capacity(faces.len() + 64);
        let mut open = Vec::new();
        for face in faces {
            if face.owner == Owner::Nobody && face.away(near) < within {
                open.push(face);
            } else {
                done.push(face);
            }
        }
        while let Some(face) = open.pop() {
            if face.away(near) >= within {
                done.push(face);
                continue;
            }
            match self.ground.halve(&face, &cut, &|_| f64::MAX) {
                Some(two) => open.extend(two),
                None => done.push(face),
            }
        }
        self.ground.faces = done;
    }

    /// Whether somebody can live on this ground at all.
    fn is_fit(&self, face: &Face) -> bool {
        face.owner == Owner::Nobody && face.area > 700.0 && self.site.steep(face.middle()) < STEEP
    }

    fn begin(&mut self, q: &Grown) {
        let bearing = f64::from(radians(q.bearing));
        let (from_m, to_m) = (f64::from(q.from_m), f64::from(q.to_m));
        let reach = (to_m - from_m).max(60.0);
        let along = self
            .arms
            .get(usize::from(q.along))
            .copied()
            .unwrap_or(BORDER);
        let line = self.ground.ways[along as usize].line.to_vec();
        let mut from = P::polar(bearing, from_m);
        if along != BORDER {
            // The arm bends; the quarter begins where it really runs.
            let on = line.iter().filter(|a| (a.len() - from_m).abs() < STEP_M);
            if let Some(near) = on.min_by(|a, b| a.to(from).total_cmp(&b.to(from)))
                && near.to(from) < 0.45 * from_m
            {
                from = *near;
            }
        }
        let mut line = line;
        let mut along = along;
        // At the water: all along the lane that leads there from the square.
        let landing = self.ford.map(|f| f.0);
        let landing = landing.filter(|w| {
            to_m > w.len() - 90.0 && turn(w.angle(), bearing).abs() < 0.3 && from_m < w.len()
        });
        if let Some(water) = landing {
            let near = |w: &&u32| off_line(water, &self.ground.ways[**w as usize].line);
            if let Some(way) = self.roads.iter().min_by(|a, b| near(a).total_cmp(&near(b))) {
                along = *way;
                let way = &self.ground.ways[along as usize].line;
                let here = |q: &&P| self.crossings(p(0.0, 0.0), **q) == 0 && q.len() < 2_000.0;
                line = way
                    .iter()
                    .filter(here)
                    .filter(|q| q.dot(water) > 0.0)
                    .copied()
                    .collect();
                from = water.mix(P::default(), (0.3 * reach / water.len()).min(0.4));
            }
        }
        // Next to the last house, and not where the count thinks the edge is.
        for _ in 0..if landing.is_some() { 0 } else { 20 } {
            let nearer = P::polar(from.angle(), from.len() - 30.0);
            if nearer.len() < 200.0 || self.is_built(nearer) || from_m - nearer.len() > reach {
                break;
            }
            from = nearer;
        }
        // Nobody begins on the far bank where no way leads over.
        let bridged = self.arms.iter().any(|w| {
            let l = &self.ground.ways[*w as usize].line;
            *w != BORDER
                && l.iter()
                    .any(|a| a.len() < 6_000.0 && self.crossings(p(0.0, 0.0), *a) == 1)
        });
        while !bridged && from.len() > 300.0 && self.crossings(p(0.0, 0.0), from) > 0 {
            from = P::polar(from.angle(), from.len() - 40.0);
        }
        // As wide as the town would be if it were round. Gaps within are filled first.
        let built = |f: &&Face| matches!(f.owner, Owner::Quarter(_));
        let town: f64 = self.ground.faces.iter().filter(built).map(|f| f.area).sum();
        let round = (town / std::f64::consts::PI).sqrt();
        let start = Start {
            id: q.id as u8,
            first: q.first,
            founded: q.founded,
            from,
            reach,
            arm: if along == BORDER {
                vec![from, from * 1.2]
            } else {
                near_part(&line, from, 2.0 * reach)
            },
        };
        let field_ha = (f64::from(q.hectares()) / 14.0).clamp(1.6, 9.0);
        let line = if along == BORDER {
            None
        } else {
            Some(line.as_slice())
        };
        let new = self.settle(start, q.room() as usize, round, field_ha, line);
        for face in &mut self.ground.faces {
            if new.fields.iter().any(|t| t.name == face.name) {
                face.owner = Owner::Quarter(new.start.id);
            }
        }
        self.quarters.push(new);
        self.lay_quays(q.founded);
    }

    /// Takes as many fields as so many houses need, and builds on them.
    fn settle(
        &mut self,
        mut start: Start,
        room: usize,
        round: f64,
        field_ha: f64,
        line: Option<&[P]>,
    ) -> Quarter {
        let stops = self.stops_by(start.founded);
        let mut want = room as f64 * SPARE;
        let ribbons = self.ribbons(&start, field_ha, room as f64 * RIBBONS);
        // Farther and farther, if water and hills take much of the ground.
        let mut more = 1.2;
        loop {
            let order = self.fields_by_choice(&start, more, round, field_ha, line);
            let around = self.around(&start, &stops, &[]);
            let mut sum = 0.0;
            let mut taken: Vec<Face> = Vec::new();
            for i in order {
                if sum >= want {
                    break;
                }
                let face = &self.ground.faces[i];
                sum += face.area / 10_000.0 * lots::fabric(&around, face).places_per_ha();
                taken.push(face.clone());
            }
            if sum < want && more < 9.0 {
                more *= 1.7;
                continue;
            }
            taken.extend(ribbons.iter().map(|r| r.0.clone()));
            let quarter = self.build(start, taken, &ribbons);
            let lots = quarter.built.lots.len();
            // Fields differ: if these are narrow, more of them are needed.
            if lots >= room || more >= 9.0 {
                return quarter;
            }
            want *= (room as f64 / lots.max(1) as f64).clamp(1.05, 2.0) * 1.05;
            start = quarter.start;
        }
    }

    /// Ground for single rows of houses along the ways out, before the last field
    /// that is built over: the face, and the way its houses are at.
    fn ribbons(&mut self, start: &Start, field_ha: f64, houses: f64) -> Vec<(Face, u32)> {
        let (near, far) = (0.6 * start.reach, 2.2 * start.reach + 250.0);
        self.part_fields(start.from, far, field_ha.max(6.0));
        let is_main = |w: u32| {
            let way = &self.ground.ways[w as usize];
            matches!(way.kind, Kind::Arm | Kind::Lane) && way.half > LANE_HALF_M
        };
        let mut found: Vec<(f64, u64, u32)> = Vec::new();
        for face in &self.ground.faces {
            let away = face.middle().to(start.from);
            if away < near || away > far || !self.is_fit(face) {
                continue;
            }
            if let Some((way, _)) = longest_run(face, &is_main) {
                let luck = number(&[face.name, 15]) as f64 / u64::MAX as f64;
                // Outwards, and not back into what is built.
                let back = (start.from.len() - face.middle().len()).max(0.0);
                found.push((away + back + 0.6 * start.reach * luck, face.name, way));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = Vec::new();
        let mut sum = 0.0;
        for (_, name, way) in found {
            if sum >= houses {
                break;
            }
            let Some(i) = self.ground.faces.iter().position(|f| f.name == name) else {
                continue;
            };
            let Some((_, run)) = longest_run(&self.ground.faces[i], &|w| w == way) else {
                continue;
            };
            let long = Line::new(run.clone()).len();
            let parts = self
                .ground
                .slice(i, beside(&run, RIBBON_M), Kind::Lane, 1.5);
            let at = run[run.len() / 2].mix(run[run.len() / 2 - 1], 0.5);
            let strip = parts.into_iter().filter(|k| {
                let f = &self.ground.faces[*k];
                f.ways.contains(&way) && f.area < 1.6 * RIBBON_M * long
            });
            let to = |k: &usize| self.ground.faces[*k].nearest_edge(at).1;
            if let Some(k) = strip.min_by(|a, b| to(a).total_cmp(&to(b))) {
                self.ground.faces[k].owner = Owner::Quarter(start.id);
                self.strips.insert(self.ground.faces[k].name);
                out.push((self.ground.faces[k].clone(), way));
                sum += long / RIBBON_FRONT_M;
            }
        }
        out
    }

    /// Free fields near where a quarter begins, the one built on first at the front.
    fn fields_by_choice(
        &mut self,
        start: &Start,
        more: f64,
        round: f64,
        field_ha: f64,
        line: Option<&[P]>,
    ) -> Vec<usize> {
        let (from, reach) = (start.from, start.reach);
        self.part_fields(from, reach * more, field_ha);
        let mut order: Vec<(f64, usize)> = Vec::new();
        // Whoever rides lives near where he gets in; before, near the way.
        let (rides, frays) = match start.first {
            Era::Wood | Era::Stone | Era::Brick => (0.4, 0.14),
            Era::Rail => (0.55, 0.24),
            Era::Wires => (0.95, 0.34),
        };
        let mut near: Vec<Vec<P>> = Vec::new();
        if start.first >= Era::Rail {
            let all = self.roads.iter().map(|w| &self.ground.ways[*w as usize]);
            near.extend(
                all.filter(|w| w.kind == Kind::Arm)
                    .map(|w| near_part(&w.line, from, reach * (more + 1.0))),
            );
        }
        let is_bank = |w: &u32| self.ground.ways[*w as usize].kind == Kind::Bank;
        for (i, face) in self.ground.faces.iter().enumerate() {
            if face.away(from) > reach * more || !self.is_fit(face) {
                continue;
            }
            let at = face.middle();
            let straight = from.to(at);
            let over = match self.ford {
                Some((a, b)) if self.crossings(from, at) % 2 == 1 => {
                    let mid = a.mix(b, 0.5);
                    (from.to(mid) + mid.to(at)).max(straight) + 400.0
                }
                _ => straight,
            };
            let mut beside = line.map_or(0.0, |l| off_line(at, l));
            for way in &near {
                beside = beside.min(off_line(at, way));
            }
            if start.first >= Era::Rail {
                let halts = self
                    .stops
                    .iter()
                    .map(|s| s.0)
                    .chain(self.hamlets.iter().copied());
                beside = beside.min(halts.map(|h| 0.7 * h.to(at)).fold(f64::MAX, f64::min));
            }
            // The bank is dear: boats land there, and dyers and tanners want it.
            let bank = if face.ways.iter().any(is_bank) {
                0.35 * reach
            } else {
                0.0
            };
            // Near the middle of the town is better than far from it.
            let inward = (at.len() - from.len()) * 0.3 - 0.9 * (round - at.len()).max(0.0);
            let luck = number(&[face.name, 4]) as f64 / u64::MAX as f64 * frays * reach;
            order.push((over + rides * beside + inward + luck - bank, i));
        }
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        order.into_iter().map(|o| o.1).collect()
    }

    fn set_mark(&mut self, growth: &Growth, i: usize, year: u16) {
        let mark = &growth.marks[i];
        let at = P::polar(f64::from(radians(mark.bearing)), f64::from(mark.metres));
        match mark.kind {
            MarkKind::Wall => self.wall(growth, i, year),
            // Read when the wall was built; the rail brings its own stop.
            MarkKind::WallDown | MarkKind::Stop => {}
            MarkKind::Bridge => {
                let way = self
                    .arms
                    .get(usize::from(mark.of))
                    .copied()
                    .unwrap_or(BORDER);
                let near = self.over_water(way).or(self.ford);
                if let Some((from, to)) = near {
                    self.apart.push(Apart::Bridge {
                        from,
                        to,
                        since: year,
                    });
                }
            }
            MarkKind::Quay => {
                let quays = growth.marks[..i].iter();
                let before = quays.filter(|m| m.kind == MarkKind::Quay).count();
                self.quays.push((year, QUAY_M * (1.0 + before as f64)));
                self.lay_quays(year);
            }
            MarkKind::Shrine if self.green.is_some() => {
                // On the village green, as the oldest ones do.
                if let Some(face) = self.green.take() {
                    self.apart.push(Apart::Seat {
                        kind: mark.kind,
                        face,
                        since: year,
                    });
                }
            }
            MarkKind::Palace if self.common.is_some() => {
                // On the common, before the oldest gate.
                if let Some(face) = self.common.take() {
                    self.apart.push(Apart::Seat {
                        kind: mark.kind,
                        face,
                        since: year,
                    });
                }
            }
            MarkKind::Shrine | MarkKind::Palace => {
                let hectares = if mark.kind == MarkKind::Palace {
                    5.0
                } else {
                    0.5
                };
                self.part_fields(at, 260.0, hectares);
                let near = (0..self.ground.faces.len())
                    .filter(|k| self.is_fit(&self.ground.faces[*k]))
                    .min_by(|a, b| {
                        let to = |k: usize| self.ground.faces[k].middle().to(at);
                        to(*a).total_cmp(&to(*b))
                    });
                if let Some(k) = near {
                    self.ground.faces[k].owner = Owner::Mark(i as u8);
                    let face = self.ground.faces[k].clone();
                    self.apart.push(Apart::Seat {
                        kind: mark.kind,
                        face,
                        since: year,
                    });
                }
            }
        }
    }

    /// Where boats land, and farther along the bank with every new one. One that
    /// comes before anybody lives at the water waits for them.
    fn lay_quays(&mut self, year: u16) {
        let Some((landing, _)) = self.ford else {
            return;
        };
        let is_bank = |w: u32| self.ground.ways[w as usize].kind == Kind::Bank;
        let mut waiting = Vec::new();
        for (since, far) in std::mem::take(&mut self.quays) {
            let mut lines: Vec<Vec<P>> = Vec::new();
            for face in &self.ground.faces {
                if matches!(face.owner, Owner::Quarter(_))
                    && let Some((_, line)) = longest_run(face, &is_bank)
                    && off_line(landing, &line) < far
                {
                    lines.push(line);
                }
            }
            if lines.is_empty() {
                waiting.push((since, far));
            }
            let since = since.max(year);
            self.apart
                .extend(lines.into_iter().map(|line| Apart::Quay { line, since }));
        }
        self.quays = waiting;
    }

    /// Where a way goes over water: from bank to bank.
    fn over_water(&self, way: u32) -> Option<(P, P)> {
        let line = &self.ground.ways[way as usize].line;
        let wet = |s: &[P]| self.wet(s[0].mix(s[1], 0.5));
        let first = line.windows(2).position(wet)?;
        let over = line[first..].windows(2).take_while(|s| wet(s)).count();
        Some((line[first], line[first + over]))
    }

    /// Round all ground built on by now, in the fewest straight lines, for every
    /// metre of a wall is paid for.
    fn wall(&mut self, growth: &Growth, i: usize, year: u16) {
        let mut points: Vec<P> = Vec::new();
        for face in &self.ground.faces {
            // A row of houses along a way is left outside.
            let is_ribbon = self.strips.contains(&face.name);
            if matches!(face.owner, Owner::Quarter(_)) && !is_ribbon {
                points.extend(&face.at);
            }
        }
        let round = hull(points);
        if round.len() < 3 {
            return;
        }
        let mut luck = Luck::of(&[self.site.seed, i as u64, 51]);
        let closed = rounded(&round, WALL_OUT_M, &mut luck);
        let mut gates = Vec::new();
        let lines = self.on_town_side(closed);
        for line in &lines {
            for w in &self.roads {
                for s in self.ground.ways[*w as usize].line.windows(2) {
                    let hits = line
                        .windows(2)
                        .filter_map(|t| super::geo::meet(s[0], s[1], t[0], t[1]));
                    gates.extend(hits.map(|(k, _)| s[0].mix(s[1], k)));
                }
            }
        }
        for line in &lines {
            let way = self.ground.add(line.clone(), Kind::Wall, WALL_HALF_M);
            self.ground.cut(way);
            self.roads.push(way);
        }
        self.apart.push(Apart::Wall {
            lines,
            gates,
            since: year,
            until: taken_down(growth, year),
        });
    }

    /// The stretches of a ring that people would build: where the town is on one bank
    /// only, the river is the wall on that side.
    fn on_town_side(&self, ring: Vec<P>) -> Vec<Vec<P>> {
        let home = p(0.0, 0.0);
        let over = |f: &&Face| {
            matches!(f.owner, Owner::Quarter(_)) && self.crossings(home, f.middle()) % 2 == 1
        };
        let n = ring.len();
        let mut closed = ring.clone();
        closed.extend([ring[0], ring[1]]);
        if self.ground.faces.iter().filter(over).count() > 3 {
            return vec![closed];
        }
        let dry: Vec<bool> = ring
            .iter()
            .map(|q| self.crossings(home, *q).is_multiple_of(2) && !self.wet(*q))
            .collect();
        let Some(start) = (0..n).find(|i| !dry[*i]) else {
            return vec![closed];
        };
        let mut lines: Vec<Vec<P>> = Vec::new();
        for k in 0..n {
            let i = (start + k) % n;
            if !dry[i] {
                continue;
            }
            let before = (i + n - 1) % n;
            if !dry[before] {
                lines.push(vec![ring[before]]);
            }
            if let Some(line) = lines.last_mut() {
                line.push(ring[i]);
                if !dry[(i + 1) % n] {
                    line.push(ring[(i + 1) % n]);
                }
            }
        }
        lines
    }

    /// Fills the picture: parts the free ground in sight into fields. Nothing
    /// that stands hangs on it.
    pub fn fields_in_sight(&mut self, within: f64, machines: bool) {
        self.part_fields(p(0.0, 0.0), within.min(3_000.0), 5.0);
        // A plough with an ox turns often, a machine wants a long way.
        self.part_fields(p(0.0, 0.0), within, if machines { 42.0 } else { 14.0 });
    }

    /// Whether anybody builds on this ground, for a picture of the land.
    pub fn is_hill(&self, at: P) -> bool {
        self.site.steep(at) >= STEEP
    }
}

/// When the wall of a year is taken down.
fn taken_down(growth: &Growth, since: u16) -> u16 {
    let down = growth.marks.iter().filter(|m| m.kind == MarkKind::WallDown);
    let years = down.map(|m| m.since).filter(|y| *y > since);
    years.min().unwrap_or(NEVER)
}

/// The founders' houses, turned to the square as the village is drawn today, and
/// then the things among them.
fn homes(site: &Site) -> Vec<Slab> {
    let slab = |at: &P, half: P| Slab {
        at: *at,
        along: P::polar(at.angle() + FRAC_PI_2, 1.0),
        half,
    };
    let homes = site.homes.iter().map(|h| slab(h, p(4.4, 2.8)));
    homes
        .chain(site.taken.iter().map(|t| slab(t, p(6.5, 6.0))))
        .collect()
}

/// A point inside, also where the middle lies outside.
fn some_ground(face: &Face) -> P {
    let middle = face.middle();
    if face.holds(middle) {
        return middle;
    }
    let n = face.at.len();
    let ears =
        (0..n).map(|i| (face.at[i] + face.at[(i + 1) % n] + face.at[(i + 2) % n]) * (1.0 / 3.0));
    let mut inside = ears.filter(|q| face.holds(*q));
    inside.next().unwrap_or(middle)
}

/// The stretch of a way that a quarter can be said to lie at, in fewer points.
fn near_part(line: &[P], from: P, within: f64) -> Vec<P> {
    let near: Vec<P> = line
        .iter()
        .filter(|a| a.to(from) < within)
        .copied()
        .collect();
    if near.len() < 2 {
        return vec![from, from * 1.2];
    }
    let every = (near.len() / 24).max(1);
    let last = near[near.len() - 1];
    near.into_iter().step_by(every).chain([last]).collect()
}

/// Catmull-Rom through points, as the viewer draws the river.
fn smooth(points: &[P], wide: &[f64]) -> (Vec<P>, Vec<f64>) {
    let last = points.len() as isize - 1;
    let at = |i: isize| points[i.clamp(0, last) as usize];
    let (mut out, mut half) = (Vec::new(), Vec::new());
    for i in 0..last {
        let [a, b, c, d] = [i - 1, i, i + 1, i + 2].map(at);
        for k in 0..4 {
            let t = f64::from(k) / 4.0;
            out.push(
                (b * 2.0
                    + (c - a) * t
                    + (a * 2.0 - b * 5.0 + c * 4.0 - d) * (t * t)
                    + (b * 3.0 - a - c * 3.0 + d) * (t * t * t))
                    * 0.5,
            );
            half.push(wide[i as usize] + (wide[i as usize + 1] - wide[i as usize]) * t);
        }
    }
    out.push(at(last));
    half.push(wide[last as usize]);
    (out, half)
}

/// The longest stretch of a face's edge that lies at one of these ways, if a few
/// houses find room along it.
fn longest_run(face: &Face, is: &dyn Fn(u32) -> bool) -> Option<(u32, Vec<P>)> {
    let n = face.at.len();
    let mut best: Option<(f64, u32, Vec<P>)> = None;
    for i in 0..n {
        let way = face.ways[i];
        if !is(way) || face.ways[(i + n - 1) % n] == way {
            continue;
        }
        let run = (0..n).take_while(|k| face.ways[(i + k) % n] == way).count();
        let line: Vec<P> = (0..=run).map(|k| face.at[(i + k) % n]).collect();
        let long = Line::new(line.clone()).len();
        if long > 60.0 && best.as_ref().is_none_or(|b| long > b.0) {
            best = Some((long, way, line));
        }
    }
    best.map(|b| (b.1, b.2))
}

/// A line beside another on its left, a little longer at both ends.
fn beside(line: &[P], off: f64) -> Vec<P> {
    let n = line.len();
    let along = |i: usize| (line[(i + 1).min(n - 1)] - line[i.max(1) - 1]).unit();
    let mut out: Vec<P> = (0..n).map(|i| line[i] + along(i).left() * off).collect();
    out[0] = out[0] - along(0) * 40.0;
    out[n - 1] = out[n - 1] + along(n - 1) * 40.0;
    out
}

fn hull(mut points: Vec<P>) -> Vec<P> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &mut dyn Iterator<Item = &P>| {
        let mut out: Vec<P> = Vec::new();
        for q in points {
            while out.len() > 1
                && (out[out.len() - 1] - out[out.len() - 2]).cross(*q - out[out.len() - 1]) <= 0.0
            {
                out.pop();
            }
            out.push(*q);
        }
        out.pop();
        out
    };
    let mut round = half(&mut points.iter());
    round.extend(half(&mut points.iter().rev()));
    round
}

/// A hull moved outwards, its corners walked round and nothing quite straight.
fn rounded(round: &[P], out: f64, luck: &mut Luck) -> Vec<P> {
    let n = round.len();
    let edges = (0..n).flat_map(|i| {
        let (a, b) = (round[i], round[(i + 1) % n]);
        let away = -(b - a).unit().left() * out;
        let steps = (a.to(b) / 30.0).ceil().max(1.0) as usize;
        (0..steps).map(move |k| a.mix(b, k as f64 / steps as f64) + away)
    });
    let mut line: Vec<P> = edges
        .map(|q| q + P::polar(luck.range(0.0, TAU), 9.0))
        .collect();
    let n = line.len();
    for _ in 0..9 {
        line = (0..n)
            .map(|i| (line[(i + n - 1) % n] + line[i] * 2.0 + line[(i + 1) % n]) * 0.25)
            .collect();
    }
    line
}
